//! Local persistence core. No UI, network, telemetry or monitoring.
pub mod activity;
pub mod data;
pub mod guide;
pub mod integrations;
pub mod planner;
pub mod preferences;
pub mod rules;
pub mod template;
use rusqlite::{Connection, OptionalExtension, Result};
use sha2::{Digest, Sha256};
use std::path::Path;

/// Record local startup timestamps when the process opts in to diagnostics.
#[doc(hidden)]
#[macro_export]
macro_rules! startup_mark {
    ($stage:literal) => {{
        #[cfg(feature = "desktop")]
        $crate::write_startup_mark($stage);
    }};
}

#[cfg(feature = "desktop")]
#[doc(hidden)]
pub fn write_startup_mark(stage: &'static str) {
    use std::{io::Write, sync::OnceLock, time::SystemTime};
    static ENABLED: OnceLock<bool> = OnceLock::new();
    if !*ENABLED.get_or_init(|| std::env::var("LIFE_CONTROL_STARTUP_TIMING").as_deref() == Ok("1"))
    {
        return;
    }
    if let Ok(now) = SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
        let _ = writeln!(
            std::io::stderr().lock(),
            "life-control-startup {} {stage}",
            now.as_micros()
        );
    }
}

pub const MIGRATIONS: [&str; 9] = [
    include_str!("../migrations/001_initial.sql"),
    include_str!("../migrations/002_universal.sql"),
    include_str!("../migrations/003_approved_rules.sql"),
    include_str!("../migrations/004_planner.sql"),
    include_str!("../migrations/005_history.sql"),
    include_str!("../migrations/006_analytics.sql"),
    include_str!("../migrations/007_study.sql"),
    include_str!("../migrations/008_integrations.sql"),
    include_str!("../migrations/009_activity.sql"),
];

pub fn open_database(path: &Path) -> Result<Connection> {
    startup_mark!("sqlite_open_begin");
    let mut db = Connection::open(path)?;
    startup_mark!("sqlite_open_end");
    db.busy_timeout(std::time::Duration::from_secs(5))?;
    db.pragma_update(None, "foreign_keys", "ON")?;
    db.pragma_update(None, "journal_mode", "WAL")?;
    db.pragma_update(None, "synchronous", "FULL")?;
    startup_mark!("sqlite_connection_settings_ready");
    let version: i64 = db.pragma_query_value(None, "user_version", |r| r.get(0))?;
    if version > 0 && version < (MIGRATIONS.len() as i64) {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?
            .as_nanos();
        let backup = path.with_extension(format!("pre-migration-{stamp}.backup"));
        startup_mark!("sqlite_migration_backup_begin");
        backup_database(&db, &backup)?;
        startup_mark!("sqlite_migration_backup_end");
    }
    migrate(&mut db)?;
    Ok(db)
}
/// Startup only: exclusive connection ownership, no active statements.
/// FK OFF permits table rebuilds; validate before commit, restore on every return.
pub fn migrate(db: &mut Connection) -> Result<()> {
    migrate_to(db, MIGRATIONS.len())
}

fn migrate_to(db: &mut Connection, target: usize) -> Result<()> {
    startup_mark!("sqlite_migration_begin");
    db.pragma_update(None, "foreign_keys", "OFF")?;
    let result = (|| {
        let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let version: usize = tx.pragma_query_value(None, "user_version", |r| r.get(0))?;
        if version > target {
            return Err(rusqlite::Error::InvalidParameterName(
                "Unsupported database version".into(),
            ));
        }
        tx.execute_batch("CREATE TABLE IF NOT EXISTS migration_checksums(version INTEGER PRIMARY KEY, sha256 TEXT NOT NULL) STRICT;")?;
        for (i, sql) in MIGRATIONS.iter().take(target).enumerate() {
            let number = (i + 1) as i64;
            let digest = format!("{:x}", Sha256::digest(sql.as_bytes()));
            if i < version {
                let saved: Option<String> = tx
                    .query_row(
                        "SELECT sha256 FROM migration_checksums WHERE version=?1",
                        [number],
                        |r| r.get(0),
                    )
                    .optional()?;
                if saved.is_none() && version > 1 {
                    return Err(rusqlite::Error::InvalidParameterName(
                        "Missing migration checksum".into(),
                    ));
                }
                if saved.as_ref().is_some_and(|s| *s != digest) {
                    return Err(rusqlite::Error::InvalidParameterName(
                        "Migration checksum mismatch".into(),
                    ));
                }
            } else {
                tx.execute_batch(sql)?;
            }
            tx.execute(
                "INSERT OR IGNORE INTO migration_checksums VALUES(?1,?2)",
                rusqlite::params![number, digest],
            )?;
        }
        startup_mark!("sqlite_integrity_begin");
        if !check_integrity(&tx)? {
            return Err(rusqlite::Error::InvalidQuery);
        }
        startup_mark!("sqlite_integrity_end");
        tx.commit()
    })();
    let enforcement = db.pragma_update(None, "foreign_keys", "ON");
    let result = result.and(enforcement);
    if result.is_ok() {
        startup_mark!("sqlite_migration_end");
    }
    result
}
pub fn check_integrity(db: &Connection) -> Result<bool> {
    let result: String = db.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
    let mut statement = db.prepare("PRAGMA foreign_key_check")?;
    let clean = statement.query([])?.next()?.is_none();
    Ok(result == "ok" && clean)
}
/// Explicit misses receive the configured miss weight; pending tasks receive zero.
pub fn discipline(
    on_time: u32,
    late: u32,
    missed: u32,
    accountable: u32,
    weights: [f64; 3],
) -> Option<f64> {
    if accountable == 0
        || u64::from(on_time) + u64::from(late) + u64::from(missed) > u64::from(accountable)
        || weights
            .iter()
            .any(|w| !w.is_finite() || !(0.0..=100.0).contains(w))
        || weights[0] < weights[1]
        || weights[1] < weights[2]
    {
        return None;
    }
    Some(
        (f64::from(on_time) * weights[0]
            + f64::from(late) * weights[1]
            + f64::from(missed) * weights[2])
            / f64::from(accountable),
    )
}
/// Online backup includes WAL. Refuses overwrite; failed files remain diagnostic only.
pub fn backup_database(db: &Connection, path: &Path) -> Result<()> {
    let reservation = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
    drop(reservation);
    db.backup("main", path, None::<fn(rusqlite::backup::Progress)>)?;
    let copy = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    if !check_integrity(&copy)? {
        return Err(rusqlite::Error::InvalidQuery);
    }
    Ok(())
}
