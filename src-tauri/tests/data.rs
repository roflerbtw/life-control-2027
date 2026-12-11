use chrono::{TimeZone, Utc};
use life_control_core::{
    data::{self, Export, Kind},
    migrate, open_database,
};
use rusqlite::{params, Connection};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{fs, path::Path};

const DAY: &str = "2026-12-09";

fn timestamp() -> i64 {
    Utc.with_ymd_and_hms(2026, 12, 9, 12, 0, 0)
        .unwrap()
        .timestamp()
}

fn seeded(path: &Path) -> Connection {
    let db = open_database(path).unwrap();
    db.execute("INSERT INTO days(date,timezone) VALUES(?1,'UTC')", [DAY])
        .unwrap();
    db.execute(
        "INSERT INTO tasks(id,day,title,required) VALUES('task',?1,'Задача проверки',1)",
        [DAY],
    )
    .unwrap();
    db.execute(
        "INSERT INTO categories(id,name) VALUES('qa','=CSV function')",
        [],
    )
    .unwrap();
    db.execute(
        "INSERT INTO activity_intervals VALUES(?1,?2,'active','qa.exe','=CSV function','work')",
        params![timestamp() * 1000, timestamp() * 1000 + 1_000],
    )
    .unwrap();
    db
}

fn rows(db: &Connection, table: &str) -> i64 {
    db.query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
        row.get(0)
    })
    .unwrap()
}

#[test]
fn online_wal_backup_and_restore_leave_a_verified_pre_restore_copy() {
    let dir = tempfile::tempdir().unwrap();
    let main = dir.path().join("live.sqlite3");
    let mut db = seeded(&main);
    let tx = db.transaction().unwrap();
    tx.execute(
        "INSERT INTO tasks(id,day,title,required) VALUES('not-committed',?1,'Временная запись',0)",
        [DAY],
    )
    .unwrap();
    let separate = data::sqlite_read_only(&main).unwrap();
    let created = data::create(&separate, dir.path(), Kind::Manual, timestamp(), "0.1.0").unwrap();
    let snapshot = data::prepare(&created.path, dir.path(), None).unwrap();
    assert_eq!(snapshot.preview.tasks, 1);
    assert_eq!(snapshot.preview.activity_intervals, 1);
    tx.commit().unwrap();
    assert_eq!(rows(&db, "tasks"), 2);
    let before = data::apply(
        &mut db,
        Some(&snapshot),
        dir.path(),
        dir.path(),
        timestamp(),
        "0.1.0",
    )
    .unwrap();
    assert_eq!(before.manifest.kind, Kind::BeforeRestore);
    assert_eq!(
        data::prepare(&before.path, dir.path(), None)
            .unwrap()
            .preview
            .tasks,
        2
    );
    assert_eq!(rows(&db, "tasks"), 1);
    assert!(life_control_core::check_integrity(&db).unwrap());
}

fn rebuild(original: &[u8], change: impl FnOnce(&mut Value), payload: Option<&[u8]>) -> Vec<u8> {
    let len = u32::from_le_bytes(original[10..14].try_into().unwrap()) as usize;
    let mut header = serde_json::from_slice::<Value>(&original[14..14 + len]).unwrap();
    let body = payload.unwrap_or(&original[14 + len..]);
    if payload.is_some() {
        header["bytes"] = serde_json::json!(body.len());
        header["sha256"] = serde_json::json!(format!("{:x}", Sha256::digest(body)));
    }
    change(&mut header);
    let new = serde_json::to_vec(&header).unwrap();
    [
        &original[..10],
        &(new.len() as u32).to_le_bytes(),
        new.as_slice(),
        body,
    ]
    .concat()
}

#[test]
fn damaged_incompatible_and_unsafe_copies_are_refused() {
    let directory = tempfile::tempdir().unwrap();
    let dir = directory.path();
    let archive = data::create(
        &seeded(&dir.join("main")),
        dir,
        Kind::Manual,
        timestamp(),
        "0.1.0",
    )
    .unwrap();
    let bytes = fs::read(&archive.path).unwrap();
    let future = rebuild(&bytes, |header| header["schema"] = 999.into(), None);
    let extra = dir.join("bad.lcbackup");
    fs::write(&extra, future).unwrap();
    assert!(data::prepare(&extra, dir, None)
        .err()
        .unwrap()
        .contains("несовместима"));
    let mut corrupt = bytes.clone();
    *corrupt.last_mut().unwrap() ^= 32;
    fs::write(&extra, &corrupt).unwrap();
    assert!(data::prepare(&extra, dir, None)
        .err()
        .unwrap()
        .contains("SHA-256"));
    fs::write(&extra, &bytes[..bytes.len() - 8]).unwrap();
    assert!(data::prepare(&extra, dir, None).is_err());
    fs::write(&extra, b"PK\x03\x04unknown archive").unwrap();
    assert!(data::prepare(&extra, dir, None).is_err());
    fs::write(
        &extra,
        rebuild(
            &bytes,
            |header| header["path"] = "../unexpected".into(),
            None,
        ),
    )
    .unwrap();
    assert!(data::prepare(&extra, dir, None).is_err());
    let altered = dir.join("foreign.sqlite3");
    let db = seeded(&altered);
    db.execute(
        "CREATE TRIGGER foreign_trigger AFTER INSERT ON tasks BEGIN SELECT 1; END",
        [],
    )
    .unwrap();
    drop(db);
    let malicious = rebuild(&bytes, |_| {}, Some(&fs::read(altered).unwrap()));
    fs::write(&extra, malicious).unwrap();
    assert!(data::prepare(&extra, dir, None)
        .err()
        .unwrap()
        .contains("Структура"));
    assert!(data::prepare(&archive.path, dir, Some("incorrect preview")).is_err());
    assert_eq!(
        data::prepare(&archive.path, dir, None)
            .unwrap()
            .preview
            .tasks,
        1
    );
}

#[test]
fn corrupted_profile_can_be_replaced_after_interruption_in_recovery() {
    let directory = tempfile::tempdir().unwrap();
    let dir = directory.path();
    let archive = data::create(
        &seeded(&dir.join("good")),
        dir,
        Kind::Manual,
        timestamp(),
        "0.1.0",
    )
    .unwrap();
    let prepared = data::prepare(&archive.path, dir, None).unwrap();
    let corrupt = dir.join("life-control.sqlite3");
    fs::write(&corrupt, b"corrupt original").unwrap();
    let sidecar = dir.join("life-control.sqlite3-wal");
    fs::write(&sidecar, b"corrupt WAL").unwrap();
    assert!(data::recovery::open_checked(&corrupt).is_err());
    assert!(sidecar.exists());
    data::recovery::stage(&corrupt, &prepared).unwrap();
    // Simulate interruption after the first sidecar was moved.
    fs::rename(&sidecar, dir.join(".recovery-pending/detached-wal")).unwrap();
    let quarantine = data::recovery::resume(&corrupt).unwrap().unwrap();
    assert_eq!(
        fs::read(quarantine.join("original.sqlite3")).unwrap(),
        b"corrupt original"
    );
    assert_eq!(
        fs::read(quarantine.join("original.sqlite3-wal")).unwrap(),
        b"corrupt WAL"
    );
    assert!(data::recovery::resume(&corrupt).unwrap().is_none());
    assert_eq!(rows(&open_database(&corrupt).unwrap(), "tasks"), 1);
}

#[test]
fn low_space_and_reset_confirmation_backup_boundaries() {
    let directory = tempfile::tempdir().unwrap();
    let dir = directory.path();
    assert!(data::ensure_space(200, 201).is_err());
    assert!(data::ensure_space(201, 201).is_ok());
    let mut db = seeded(&dir.join("live"));
    let copy = data::apply(&mut db, None, dir, dir, timestamp(), "0.1.0").unwrap();
    assert_eq!(copy.manifest.kind, Kind::BeforeReset);
    assert_eq!(rows(&db, "tasks"), 0);
    assert_eq!(rows(&db, "activity_intervals"), 0);
    assert_eq!(
        data::prepare(&copy.path, dir, None).unwrap().preview.tasks,
        1
    );
}

#[test]
fn complete_export_and_statistics_keep_separate_sources() {
    let directory = tempfile::tempdir().unwrap();
    let dir = directory.path();
    let db = seeded(&dir.join("live"));
    let personal = dir.join("all.json");
    data::export(&db, &personal, Export::Personal, "UTC", timestamp()).unwrap();
    let payload: Value = serde_json::from_slice(&fs::read(&personal).unwrap()).unwrap();
    let table_count = db
        .query_row(
            "SELECT count(*) FROM sqlite_schema WHERE type='table' AND name NOT GLOB 'sqlite_*'",
            [],
            |r| r.get::<_, usize>(0),
        )
        .unwrap();
    assert_eq!(payload["tables"].as_object().unwrap().len(), table_count);
    assert_eq!(payload["tables"]["tasks"].as_array().unwrap().len(), 1);
    assert_eq!(
        payload["tables"]["activity_intervals"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert!(data::export(&db, &personal, Export::Personal, "UTC", timestamp()).is_err());
    let stats = dir.join("stats.json");
    data::export(
        &db,
        &stats,
        Export::StatisticsJson {
            from: DAY.into(),
            to: DAY.into(),
        },
        "UTC",
        timestamp(),
    )
    .unwrap();
    let report: Value = serde_json::from_slice(&fs::read(stats).unwrap()).unwrap();
    assert_eq!(report["activity"]["current"]["work_ms"], 1000);
    assert_eq!(report["discipline"]["totals"]["done"], 0);
    let csv = dir.join("stats.csv");
    data::export(
        &db,
        &csv,
        Export::StatisticsCsv {
            from: DAY.into(),
            to: DAY.into(),
        },
        "UTC",
        timestamp(),
    )
    .unwrap();
    assert!(fs::read_to_string(csv)
        .unwrap()
        .contains("\"'=CSV function\""));
    let templates = dir.join("templates.json");
    data::export(&db, &templates, Export::Templates, "UTC", timestamp()).unwrap();
    let encoded = fs::read_to_string(templates).unwrap();
    assert!(encoded.contains("\"life-control-template\""));
    assert!(!encoded.contains("activity_intervals"));
}

#[test]
fn sqlite_copy_contains_every_persisted_table() {
    let directory = tempfile::tempdir().unwrap();
    let db = seeded(&directory.path().join("source"));
    let archive = data::create(&db, directory.path(), Kind::Manual, timestamp(), "0.1.0").unwrap();
    let candidate = data::prepare(&archive.path, directory.path(), None).unwrap();
    let mut target = Connection::open_in_memory().unwrap();
    migrate(&mut target).unwrap();
    data::apply(
        &mut target,
        Some(&candidate),
        directory.path(),
        directory.path(),
        timestamp(),
        "0.1.0",
    )
    .unwrap();
    for (name, connection) in [("before", &db), ("after", &target)] {
        data::export(
            connection,
            &directory.path().join(format!("{name}.json")),
            Export::Personal,
            "UTC",
            timestamp(),
        )
        .unwrap();
    }
    assert_eq!(
        fs::read(directory.path().join("before.json")).unwrap(),
        fs::read(directory.path().join("after.json")).unwrap()
    );
}
