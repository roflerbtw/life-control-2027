use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

const KEY: &str = "guide.progress.v1";
const STEPS: u8 = 8;

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    #[default]
    New,
    Active,
    Complete,
    Skipped,
}

#[derive(Clone, Copy, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Progress {
    status: Status,
    step: u8,
    seen: u8,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Section {
    Day,
    Builder,
    History,
    Statistics,
    Marathons,
    Learning,
    Goals,
    Settings,
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    Start,
    Step { index: u8 },
    Complete,
    Skip,
    Seen { section: Section },
}

pub fn read(db: &Connection) -> Result<Progress, String> {
    let value = db
        .query_row(
            "SELECT value_json FROM settings WHERE key=?1",
            [KEY],
            |row| row.get::<_, String>(0),
        )
        .optional()
        .map_err(|error| error.to_string())?;
    Ok(value
        .and_then(|value| serde_json::from_str::<Progress>(&value).ok())
        .filter(|value| value.step < STEPS)
        .unwrap_or_default())
}

pub fn change(db: &Connection, action: Action) -> Result<Progress, String> {
    let mut progress = read(db)?;
    match action {
        Action::Start => {
            progress.status = Status::Active;
            progress.step = 0;
        }
        Action::Step { index } if progress.status == Status::Active && index < STEPS => {
            progress.step = index;
        }
        Action::Step { .. } => return Err("Этот шаг обучения недоступен".into()),
        Action::Complete if progress.status == Status::Active && progress.step == STEPS - 1 => {
            progress.status = Status::Complete;
        }
        Action::Complete => return Err("Сначала откройте последний шаг обучения".into()),
        Action::Skip => progress.status = Status::Skipped,
        Action::Seen { section } => progress.seen |= 1 << section as u8,
    }
    let json = serde_json::to_string(&progress).map_err(|error| error.to_string())?;
    db.execute(
        "INSERT INTO settings (key,value_json) VALUES (?1,?2) ON CONFLICT(key) DO UPDATE SET value_json=excluded.value_json WHERE value_json<>excluded.value_json",
        (KEY, json),
    ).map_err(|error| error.to_string())?;
    Ok(progress)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tour_survives_reopen_and_never_creates_domain_records() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("guide.sqlite3");
        let db = crate::open_database(&path).unwrap();
        assert!(read(&db).unwrap().status == Status::New);
        change(&db, Action::Start).unwrap();
        change(&db, Action::Step { index: 4 }).unwrap();
        change(
            &db,
            Action::Seen {
                section: Section::Learning,
            },
        )
        .unwrap();
        assert!(change(&db, Action::Step { index: 8 }).is_err());
        assert!(change(&db, Action::Complete).is_err());
        drop(db);
        let db = crate::open_database(&path).unwrap();
        assert_eq!(read(&db).unwrap().step, 4);
        change(&db, Action::Skip).unwrap();
        assert!(read(&db).unwrap().status == Status::Skipped);
        change(&db, Action::Start).unwrap();
        assert_eq!(read(&db).unwrap().seen, 1 << Section::Learning as u8);
        change(&db, Action::Step { index: 7 }).unwrap();
        assert!(change(&db, Action::Complete).unwrap().status == Status::Complete);
        for table in ["days", "time_sessions", "activity_intervals"] {
            let count: i64 = db
                .query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
                    row.get(0)
                })
                .unwrap();
            assert_eq!(count, 0, "{table}");
        }
    }
}
