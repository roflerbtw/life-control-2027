//! Portable backup container, validation, and local data exports.
mod archive;
mod export;
pub mod recovery;

pub use archive::{
    apply, backup_name, create, header, inspect_database, prepare, Archive, Kind, Manifest,
    Prepared, Preview,
};
pub use export::{export, Export};

use rusqlite::{
    backup::{Backup, StepResult},
    Connection, OpenFlags,
};
use std::{
    io,
    path::Path,
    thread,
    time::{Duration, Instant},
};

pub(super) fn err(error: impl std::fmt::Display) -> String {
    error.to_string()
}

pub fn sqlite_read_only(path: &Path) -> Result<Connection, String> {
    let db = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )
    .map_err(err)?;
    db.pragma_update(None, "trusted_schema", false)
        .map_err(err)?;
    db.pragma_update(None, "cell_size_check", true)
        .map_err(err)?;
    db.busy_timeout(Duration::from_secs(3)).map_err(err)?;
    Ok(db)
}

fn copy(source: &Connection, destination: &mut Connection) -> Result<(), String> {
    let transfer = Backup::new(source, destination).map_err(err)?;
    let interval = Duration::from_millis(12);
    let started = Instant::now();
    loop {
        match transfer.step(128).map_err(err)? {
            StepResult::Done => return Ok(()),
            StepResult::More | StepResult::Busy | StepResult::Locked => {
                if started.elapsed() > Duration::from_secs(120) {
                    return Err(
                        "SQLite долго занята. Повтори операцию после завершения других действий"
                            .into(),
                    );
                }
                thread::sleep(interval);
            }
            _ => return Err("SQLite не завершила копирование".into()),
        }
    }
}

pub fn ensure_space(available: u64, required: u64) -> Result<(), String> {
    if available < required {
        return Err("Недостаточно места для операции и временной копии".into());
    }
    Ok(())
}

fn file_error(error: io::Error) -> String {
    if error.kind() == io::ErrorKind::StorageFull {
        "Недостаточно места на диске".into()
    } else {
        error.to_string()
    }
}
