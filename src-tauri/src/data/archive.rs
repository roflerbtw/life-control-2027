use super::{copy, err, file_error, sqlite_read_only};
use crate::{check_integrity, migrate, migrate_to, MIGRATIONS};
use chrono::{DateTime, Utc};
use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{BufReader, Read, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
use tempfile::NamedTempFile;

const MAGIC: &[u8; 10] = b"LCBACKUP\0\x01";
const HEADER_MAX: usize = 4096;
const SQLITE_HEADER: &[u8; 16] = b"SQLite format 3\0";

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Manual,
    Automatic,
    BeforeRestore,
    BeforeReset,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Manual => "manual",
            Self::Automatic => "auto",
            Self::BeforeRestore => "before-restore",
            Self::BeforeReset => "before-reset",
        }
    }
}

#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub format: u16,
    pub schema: usize,
    pub app_version: String,
    pub created: i64,
    pub bytes: u64,
    pub sha256: String,
    pub kind: Kind,
}

#[derive(Clone, Serialize)]
pub struct Archive {
    pub path: PathBuf,
    pub manifest: Manifest,
}

#[derive(Clone, Serialize)]
pub struct Preview {
    pub manifest: Manifest,
    pub days: u64,
    pub tasks: u64,
    pub books: u64,
    pub sessions: u64,
    pub marathons: u64,
    pub activity_intervals: u64,
    pub personal_reminders: u64,
}

pub struct Prepared {
    pub preview: Preview,
    payload: NamedTempFile,
}

impl Prepared {
    pub(super) fn path(&self) -> &Path {
        self.payload.path()
    }
}

pub fn backup_name(kind: Kind) -> Result<String, String> {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_err(err)?;
    let utc = DateTime::<Utc>::from_timestamp(now.as_secs() as i64, 0)
        .ok_or("Недопустимое системное время")?;
    Ok(format!(
        "lifecontrol-{}-{}-{:09}.lcbackup",
        kind.label(),
        utc.format("%Y%m%d-%H%M%S"),
        now.subsec_nanos()
    ))
}

fn temporary(directory: &Path) -> Result<NamedTempFile, String> {
    tempfile::Builder::new()
        .prefix(".lifecontrol-")
        .suffix(".part")
        .tempfile_in(directory)
        .map_err(file_error)
}

fn schema(db: &Connection) -> Result<Vec<(String, String, String)>, String> {
    let mut statement = db.prepare(
        "SELECT type,name,coalesce(sql,'') FROM sqlite_schema WHERE name NOT GLOB 'sqlite_*' ORDER BY type,name"
    ).map_err(err)?;
    let rows = statement
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .map_err(err)?;
    rows.collect::<Result<_, _>>().map_err(err)
}

fn version(db: &Connection) -> Result<usize, String> {
    db.pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(err)
}

fn supported(value: usize) -> Result<(), String> {
    if !(1..=MIGRATIONS.len()).contains(&value) {
        return Err(format!(
            "Версия схемы SQLite {value} несовместима с этой сборкой"
        ));
    }
    Ok(())
}

pub fn inspect_database(db: &Connection) -> Result<usize, String> {
    let actual = version(db)?;
    supported(actual)?;
    let mut reference = Connection::open_in_memory().map_err(err)?;
    migrate_to(&mut reference, actual).map_err(err)?;
    if schema(db)? != schema(&reference)? {
        return Err("Структура SQLite повреждена или отличается от схемы LIFE CONTROL".into());
    }
    for (i, migration) in MIGRATIONS.iter().take(actual).enumerate() {
        let expected = format!("{:x}", Sha256::digest(migration.as_bytes()));
        let saved: Option<String> = db
            .query_row(
                "SELECT sha256 FROM migration_checksums WHERE version=?1",
                [i + 1],
                |row| row.get(0),
            )
            .optional()
            .map_err(err)?;
        if saved.as_deref() != Some(&expected) {
            return Err("Контрольная сумма миграции SQLite не совпала".into());
        }
    }
    if !check_integrity(db).map_err(err)? {
        return Err("SQLite обнаружила повреждение или нарушенную связь записей".into());
    }
    crate::preferences::read(db)?;
    if actual >= 8 {
        crate::integrations::settings(db)?.validate()?;
    }
    if actual >= 9 {
        crate::activity::read_config(db)?.validate()?;
    }
    Ok(actual)
}

fn process_stream(input: &mut impl Read, output: &mut impl Write) -> Result<(u64, String), String> {
    let mut digest = Sha256::new();
    let mut buffer = vec![0u8; 64 * 1024];
    let mut bytes = 0u64;
    loop {
        let count = input.read(&mut buffer).map_err(file_error)?;
        if count == 0 {
            break;
        }
        output.write_all(&buffer[..count]).map_err(file_error)?;
        digest.update(&buffer[..count]);
        bytes += count as u64;
    }
    Ok((bytes, format!("{:x}", digest.finalize())))
}

fn read_header(file: &mut BufReader<File>, bytes: u64) -> Result<Manifest, String> {
    let invalid = "Файл не является резервной копией LIFE CONTROL";
    let mut magic = [0u8; 10];
    file.read_exact(&mut magic).map_err(|_| invalid)?;
    if &magic != MAGIC {
        return Err(invalid.into());
    }
    let mut size = [0u8; 4];
    file.read_exact(&mut size).map_err(|_| invalid)?;
    let size = u32::from_le_bytes(size) as usize;
    if !(1..=HEADER_MAX).contains(&size) {
        return Err("Заголовок копии повреждён".into());
    }
    let mut data = vec![0; size];
    file.read_exact(&mut data).map_err(|_| invalid)?;
    let value: Manifest =
        serde_json::from_slice(&data).map_err(|_| "Некорректный манифест резервной копии")?;
    if value.format != 1 {
        return Err("Версия контейнера резервной копии не поддерживается".into());
    }
    supported(value.schema)?;
    let actual = bytes.checked_sub((MAGIC.len() + 4 + size) as u64);
    if actual != Some(value.bytes)
        || value.bytes < 512
        || value.sha256.len() != 64
        || !value.sha256.bytes().all(|c| c.is_ascii_hexdigit())
        || DateTime::<Utc>::from_timestamp(value.created, 0).is_none()
        || value.app_version.is_empty()
        || value.app_version.len() > 64
        || value.app_version.chars().any(char::is_control)
    {
        return Err("Размер или метаданные резервной копии повреждены".into());
    }
    Ok(value)
}

fn open(path: &Path) -> Result<(BufReader<File>, Manifest), String> {
    if !fs::symlink_metadata(path)
        .map_err(file_error)?
        .file_type()
        .is_file()
    {
        return Err("Выбери обычный файл резервной копии".into());
    }
    let file = File::open(path).map_err(file_error)?;
    let bytes = file.metadata().map_err(file_error)?.len();
    let mut input = BufReader::new(file);
    let manifest = read_header(&mut input, bytes)?;
    Ok((input, manifest))
}

pub fn header(path: &Path) -> Result<Manifest, String> {
    open(path).map(|(_, value)| value)
}

pub fn create(
    source: &Connection,
    directory: &Path,
    kind: Kind,
    created: i64,
    app_version: &str,
) -> Result<Archive, String> {
    let target = directory.join(backup_name(kind)?);
    let snapshot = temporary(directory)?;
    let mut db = Connection::open(snapshot.path()).map_err(err)?;
    copy(source, &mut db)?;
    let schema = inspect_database(&db)?;
    drop(db);
    let mut input = BufReader::new(File::open(snapshot.path()).map_err(file_error)?);
    let (bytes, sha256) = process_stream(&mut input, &mut std::io::sink())?;
    let value = Manifest {
        format: 1,
        schema,
        app_version: app_version.into(),
        created,
        bytes,
        sha256,
        kind,
    };
    let metadata = serde_json::to_vec(&value).map_err(err)?;
    if metadata.len() > HEADER_MAX {
        return Err("Манифест копии слишком большой".into());
    }
    let mut output = temporary(directory)?;
    output.write_all(MAGIC).map_err(file_error)?;
    output
        .write_all(&(metadata.len() as u32).to_le_bytes())
        .map_err(file_error)?;
    output.write_all(&metadata).map_err(file_error)?;
    let (written, digest) = process_stream(
        &mut File::open(snapshot.path()).map_err(file_error)?,
        &mut output,
    )?;
    if (written, digest.as_str()) != (bytes, value.sha256.as_str()) {
        return Err("Содержимое снимка изменилось во время записи".into());
    }
    output.as_file().sync_all().map_err(file_error)?;
    output
        .persist_noclobber(&target)
        .map_err(|error| file_error(error.error))?;
    Ok(Archive {
        path: target,
        manifest: value,
    })
}

fn preview(db: &Connection, manifest: Manifest) -> Result<Preview, String> {
    let count = |table: &str, since| -> Result<u64, String> {
        if manifest.schema < since {
            return Ok(0);
        }
        db.query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
            row.get(0)
        })
        .map_err(err)
    };
    Ok(Preview {
        days: count("days", 1)?,
        tasks: count("tasks", 1)?,
        books: count("books", 1)?,
        sessions: count("time_sessions", 1)?,
        marathons: count("marathons", 1)?,
        activity_intervals: count("activity_intervals", 9)?,
        personal_reminders: count("personal_reminders", 8)?,
        manifest,
    })
}

pub fn prepare(path: &Path, workspace: &Path, expected: Option<&str>) -> Result<Prepared, String> {
    let (mut input, manifest) = open(path)?;
    if expected.is_some_and(|sha| sha != manifest.sha256) {
        return Err("Копия изменилась после предпросмотра. Открой её заново".into());
    }
    let mut signature = [0u8; 16];
    input.read_exact(&mut signature).map_err(file_error)?;
    if signature != *SQLITE_HEADER {
        return Err("В копии отсутствует база SQLite".into());
    }
    let mut payload = temporary(workspace)?;
    let (bytes, sha) = process_stream(&mut signature.as_slice().chain(input), &mut payload)?;
    if bytes != manifest.bytes || sha != manifest.sha256 {
        return Err("SHA-256 не совпадает. Копия повреждена".into());
    }
    payload.as_file().sync_all().map_err(file_error)?;
    let db = sqlite_read_only(payload.path())?;
    if inspect_database(&db)? != manifest.schema {
        return Err("Версия SQLite отличается от манифеста".into());
    }
    let preview = preview(&db, manifest)?;
    drop(db);
    Ok(Prepared { preview, payload })
}

pub(super) fn upgrade(candidate: &Prepared) -> Result<Connection, String> {
    let mut db = Connection::open(candidate.path()).map_err(err)?;
    if candidate.preview.manifest.schema != MIGRATIONS.len() {
        migrate(&mut db).map_err(err)?;
    }
    db.pragma_update(None, "journal_mode", "DELETE")
        .map_err(err)?;
    inspect_database(&db)?;
    Ok(db)
}

fn replace(
    current: &mut Connection,
    candidate: &Connection,
    previous: &Connection,
) -> Result<(), String> {
    copy(candidate, current)?;
    if let Err(failure) = inspect_database(current) {
        copy(previous, current).map_err(|error| {
            format!("{failure}. Не удалось применить откат. Используй сохранённую копию. {error}")
        })?;
        inspect_database(current)?;
        return Err(format!("{failure}. Предыдущие данные восстановлены"));
    }
    Ok(())
}

pub fn apply(
    current: &mut Connection,
    candidate: Option<&Prepared>,
    directory: &Path,
    workspace: &Path,
    now: i64,
    app_version: &str,
) -> Result<Archive, String> {
    let kind = if candidate.is_some() {
        Kind::BeforeRestore
    } else {
        Kind::BeforeReset
    };
    let before = create(current, directory, kind, now, app_version)?;
    let old = prepare(&before.path, workspace, Some(&before.manifest.sha256))?;
    let previous = sqlite_read_only(old.path())?;
    let empty;
    let next = if let Some(value) = candidate {
        upgrade(value)?
    } else {
        empty = temporary(workspace)?;
        let mut fresh = Connection::open(empty.path()).map_err(err)?;
        migrate(&mut fresh).map_err(err)?;
        fresh
    };
    replace(current, &next, &previous)?;
    Ok(before)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn older_schema_is_updated_only_on_the_prepared_copy() {
        let directory = tempfile::tempdir().unwrap();
        let mut source = Connection::open_in_memory().unwrap();
        migrate_to(&mut source, 3).unwrap();
        source
            .execute(
                "INSERT INTO categories(id,name) VALUES('legacy','Контроль v3')",
                [],
            )
            .unwrap();
        let archive = create(
            &source,
            directory.path(),
            Kind::Manual,
            1_796_778_000,
            "0.1.0",
        )
        .unwrap();
        let staged = prepare(&archive.path, directory.path(), None).unwrap();
        assert_eq!(staged.preview.manifest.schema, 3);
        let mut working = Connection::open_in_memory().unwrap();
        migrate(&mut working).unwrap();
        apply(
            &mut working,
            Some(&staged),
            directory.path(),
            directory.path(),
            1_796_778_001,
            "0.1.0",
        )
        .unwrap();
        assert_eq!(version(&source).unwrap(), 3);
        assert_eq!(version(&working).unwrap(), MIGRATIONS.len());
        assert_eq!(
            working
                .query_row("SELECT name FROM categories WHERE id='legacy'", [], |row| {
                    row.get::<_, String>(0)
                })
                .unwrap(),
            "Контроль v3"
        );
        assert_eq!(header(&archive.path).unwrap().schema, 3);
    }

    #[test]
    fn interrupted_write_cannot_publish_partial_copy() {
        struct Interrupted;
        impl Write for Interrupted {
            fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
                Err(std::io::ErrorKind::StorageFull.into())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let directory = tempfile::tempdir().unwrap();
        let final_name = directory.path().join("wanted.lcbackup");
        {
            let mut stage = temporary(directory.path()).unwrap();
            stage.write_all(MAGIC).unwrap();
            let mut interrupted = Interrupted;
            assert!(process_stream(&mut b"payload".as_slice(), &mut interrupted).is_err());
            assert!(stage.path().exists());
            assert!(!final_name.exists());
        }
        assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 0);
    }

    #[test]
    fn invalid_postcheck_restores_previous_database() {
        let mut current = Connection::open_in_memory().unwrap();
        migrate(&mut current).unwrap();
        current
            .execute(
                "INSERT INTO categories(id,name) VALUES('prior','Before')",
                [],
            )
            .unwrap();
        let mut valid = Connection::open_in_memory().unwrap();
        copy(&current, &mut valid).unwrap();
        let mut faulty = Connection::open_in_memory().unwrap();
        copy(&current, &mut faulty).unwrap();
        faulty
            .execute_batch("DELETE FROM categories; CREATE TABLE unexpected(id INTEGER);")
            .unwrap();
        assert!(replace(&mut current, &faulty, &valid)
            .unwrap_err()
            .contains("восстановлены"));
        assert_eq!(
            current
                .query_row(
                    "SELECT count(*) FROM categories WHERE id='prior'",
                    [],
                    |row| row.get::<_, u32>(0)
                )
                .unwrap(),
            1
        );
        assert!(inspect_database(&current).is_ok());
    }
}
