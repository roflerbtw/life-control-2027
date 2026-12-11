//! A recoverable replacement used only while the ordinary SQLite connection is closed.
use super::{
    archive::{inspect_database, upgrade, Prepared},
    err, file_error, sqlite_read_only,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    ffi::OsString,
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

const PENDING: &str = ".recovery-pending";
const IMAGE: &str = "replacement.sqlite3";

pub fn open_checked(path: &Path) -> Result<rusqlite::Connection, String> {
    match File::open(path) {
        Ok(mut file) => {
            if file.metadata().map_err(file_error)?.len() != 0 {
                let mut header = [0; 16];
                if file.read_exact(&mut header).is_err() || &header != b"SQLite format 3\0" {
                    return Err("Повреждён заголовок рабочей SQLite".into());
                }
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(file_error(error)),
    }
    crate::open_database(path).map_err(err)
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Pending {
    id: u128,
    image_sha256: String,
}

fn root(path: &Path) -> Result<&Path, String> {
    path.parent()
        .ok_or_else(|| "Папка базы данных недоступна".into())
}

fn sidecar(path: &Path, suffix: &str) -> PathBuf {
    let mut name = OsString::from(path.as_os_str());
    name.push(suffix);
    PathBuf::from(name)
}

fn digest(path: &Path) -> Result<String, String> {
    let mut file = File::open(path).map_err(file_error)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer).map_err(file_error)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

fn copy(source: &Path, target: &Path) -> Result<(), String> {
    fs::copy(source, target).map_err(file_error)?;
    File::options()
        .write(true)
        .open(target)
        .and_then(|file| file.sync_all())
        .map_err(file_error)
}

pub fn stage(path: &Path, candidate: &Prepared) -> Result<(), String> {
    let parent = root(path)?;
    let pending = parent.join(PENDING);
    if pending.exists() {
        return Err("Уже есть подготовленное восстановление".into());
    }
    let temporary = tempfile::Builder::new()
        .prefix(".p9-recovery-")
        .tempdir_in(parent)
        .map_err(file_error)?;
    let db = upgrade(candidate)?;
    drop(db);
    let image = temporary.path().join(IMAGE);
    copy(candidate.path(), &image)?;
    for (suffix, name) in [
        ("", "original.sqlite3"),
        ("-wal", "original.sqlite3-wal"),
        ("-shm", "original.sqlite3-shm"),
        ("-journal", "original.sqlite3-journal"),
    ] {
        let original = sidecar(path, suffix);
        if original.exists() {
            copy(&original, &temporary.path().join(name))?;
        }
    }
    let marker = Pending {
        id: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(err)?
            .as_nanos(),
        image_sha256: digest(&image)?,
    };
    let mut metadata = File::create(temporary.path().join("pending.json")).map_err(file_error)?;
    metadata
        .write_all(&serde_json::to_vec(&marker).map_err(err)?)
        .map_err(file_error)?;
    metadata.sync_all().map_err(file_error)?;
    drop(metadata);
    fs::rename(temporary.path(), pending).map_err(file_error)?;
    Ok(())
}

pub fn resume(path: &Path) -> Result<Option<PathBuf>, String> {
    let parent = root(path)?;
    let pending = parent.join(PENDING);
    match fs::symlink_metadata(&pending) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Ok(stat) if stat.file_type().is_dir() => {}
        _ => return Err("Повреждена папка подготовленного восстановления".into()),
    }
    let metadata = File::open(pending.join("pending.json")).map_err(file_error)?;
    if metadata.metadata().map_err(file_error)?.len() > 1024 {
        return Err("Журнал восстановления повреждён".into());
    }
    let pending_info: Pending = serde_json::from_reader(metadata).map_err(err)?;
    let image = pending.join(IMAGE);
    if !fs::symlink_metadata(&image)
        .map_err(file_error)?
        .file_type()
        .is_file()
        || digest(&image)? != pending_info.image_sha256
    {
        return Err("Подготовленная база не прошла проверку SHA-256".into());
    }
    inspect_database(&sqlite_read_only(&image)?)?;
    if digest(path).ok().as_deref() != Some(&pending_info.image_sha256) {
        let mut install = tempfile::Builder::new()
            .prefix(".p9-install-")
            .tempfile_in(parent)
            .map_err(file_error)?;
        std::io::copy(
            &mut File::open(image).map_err(file_error)?,
            install.as_file_mut(),
        )
        .map_err(file_error)?;
        install.as_file().sync_all().map_err(file_error)?;
        for suffix in ["-wal", "-shm", "-journal"] {
            let from = sidecar(path, suffix);
            if from.exists() {
                fs::rename(&from, pending.join(format!("detached{suffix}"))).map_err(file_error)?;
            }
        }
        install
            .persist(path)
            .map_err(|error| file_error(error.error))?;
    }
    let quarantine = parent.join(format!("recovered-{}", pending_info.id));
    fs::rename(pending, &quarantine).map_err(file_error)?;
    Ok(Some(quarantine))
}
