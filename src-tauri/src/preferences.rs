use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PerformanceMode {
    #[default]
    Auto,
    Premium,
    Lite,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Preferences {
    pub theme: String,
    pub reduced_motion: bool,
    // Older IPC callers may still save only the theme and motion preference.
    #[serde(default)]
    pub performance_mode: Option<PerformanceMode>,
}
pub fn read(db: &Connection) -> Result<Preferences, String> {
    let read = |key: &str| -> Result<Option<String>, String> {
        db.query_row("SELECT value_json FROM settings WHERE key=?1", [key], |r| {
            r.get(0)
        })
        .optional()
        .map_err(|e| e.to_string())
    };
    let theme = read("appearance.theme")?
        .map(|v| serde_json::from_str::<String>(&v))
        .transpose()
        .map_err(|e| e.to_string())?
        .unwrap_or("dark".into());
    let reduced_motion = read("appearance.reduced_motion")?
        .map(|v| serde_json::from_str::<bool>(&v))
        .transpose()
        .map_err(|e| e.to_string())?
        .unwrap_or(false);
    let performance_mode = read("appearance.performance_mode")?
        .map(|value| serde_json::from_str::<PerformanceMode>(&value))
        .transpose()
        .map_err(|error| error.to_string())?
        .unwrap_or_default();
    if !["dark", "light"].contains(&theme.as_str()) {
        return Err("Invalid stored theme".into());
    }
    Ok(Preferences {
        theme,
        reduced_motion,
        performance_mode: Some(performance_mode),
    })
}
pub fn save(db: &mut Connection, p: &Preferences) -> Result<(), String> {
    if !["dark", "light"].contains(&p.theme.as_str()) {
        return Err("Unsupported theme".into());
    }
    (|| -> rusqlite::Result<()> {
        let tx = db.transaction()?;
        {
            let mut upsert = tx.prepare(
                "INSERT INTO settings VALUES(?1,?2)
                 ON CONFLICT(key) DO UPDATE SET value_json=excluded.value_json
                 WHERE settings.value_json <> excluded.value_json",
            )?;
            upsert.execute(params![
                "appearance.theme",
                serde_json::json!(p.theme).to_string()
            ])?;
            upsert.execute(params![
                "appearance.reduced_motion",
                p.reduced_motion.to_string()
            ])?;
            if let Some(mode) = p.performance_mode {
                upsert.execute(params![
                    "appearance.performance_mode",
                    serde_json::json!(mode).to_string()
                ])?;
            }
        }
        tx.commit()
    })()
    .map_err(|error| error.to_string())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preference_persists_and_rejects_invalid_without_mutation() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("prefs.sqlite3");
        let mut d = crate::open_database(&path).unwrap();
        assert_eq!(
            read(&d).unwrap().performance_mode,
            Some(PerformanceMode::Auto)
        );
        save(
            &mut d,
            &Preferences {
                theme: "light".into(),
                reduced_motion: true,
                performance_mode: Some(PerformanceMode::Lite),
            },
        )
        .unwrap();
        let legacy = serde_json::from_str(r#"{"theme":"light","reduced_motion":true}"#).unwrap();
        save(&mut d, &legacy).unwrap();
        assert!(save(
            &mut d,
            &Preferences {
                theme: "invalid".into(),
                reduced_motion: false,
                performance_mode: Some(PerformanceMode::Premium),
            }
        )
        .is_err());
        drop(d);
        let d = crate::open_database(&path).unwrap();
        let p = read(&d).unwrap();
        assert_eq!(p.theme, "light");
        assert!(p.reduced_motion);
        assert_eq!(p.performance_mode, Some(PerformanceMode::Lite));
        assert_eq!(
            d.query_row("SELECT count(*) FROM tasks", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            0
        );
    }
}
