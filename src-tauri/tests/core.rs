use life_control_core::{
    backup_database, check_integrity, discipline, migrate, open_database, template, MIGRATIONS,
};
use rusqlite::Connection;
const FIXTURE: &str = include_str!("../../tests/fixtures/universal-template.json");
fn db() -> Connection {
    let mut d = Connection::open_in_memory().unwrap();
    migrate(&mut d).unwrap();
    d
}
fn count(db: &Connection, table: &str) -> i64 {
    db.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
        .unwrap()
}
#[test]
fn repeatable_empty_migration() {
    let mut d = db();
    migrate(&mut d).unwrap();
    assert!(check_integrity(&d).unwrap());
    for t in [
        "days",
        "tasks",
        "books",
        "marathons",
        "template_versions",
        "goal_definitions",
    ] {
        assert_eq!(count(&d, t), 0);
    }
    assert_eq!(count(&d, "migration_checksums"), MIGRATIONS.len() as i64);
}
#[test]
fn future_version_and_checksum_refused() {
    let mut d = db();
    d.pragma_update(None, "user_version", 99).unwrap();
    assert!(migrate(&mut d).is_err());
    assert_eq!(
        d.pragma_query_value(None, "foreign_keys", |r| r.get::<_, i64>(0))
            .unwrap(),
        1
    );
    d.pragma_update(None, "user_version", 2).unwrap();
    d.execute(
        "UPDATE migration_checksums SET sha256='bad' WHERE version=1",
        [],
    )
    .unwrap();
    assert!(migrate(&mut d).is_err());
}
#[test]
fn legacy_migration_failure_is_atomic() {
    let mut d = Connection::open_in_memory().unwrap();
    d.execute_batch(MIGRATIONS[0]).unwrap();
    d.execute_batch("CREATE TABLE categories(block INTEGER)")
        .unwrap();
    assert!(migrate(&mut d).is_err());
    assert_eq!(
        d.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
            .unwrap(),
        1
    );
    assert_eq!(
        d.query_row(
            "SELECT count(*) FROM sqlite_master WHERE name='discipline_rules'",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        0
    );
}
#[test]
fn legacy_history_preserved_and_pre_migration_backup() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("legacy.sqlite3");
    let d = Connection::open(&path).unwrap();
    d.execute_batch(MIGRATIONS[0]).unwrap();
    d.execute_batch("INSERT INTO template_versions VALUES('v1','weekday',1,'2030-01-01');
      INSERT INTO template_tasks VALUES('p','v1','Example','custom',1,540,600,0,0);
      INSERT INTO days VALUES('2030-01-07','v1','Etc/UTC','closed','Original',1000,1);
      INSERT INTO tasks VALUES('t','2030-01-07','p','Example','custom',1,100,200,200,0,NULL,NULL,NULL,200,NULL,'done',NULL,'Original',1);
      INSERT INTO day_results VALUES('2030-01-07',1,1000,1,1,0,0,100);
      INSERT INTO physical_goals VALUES('g','2030-01-07','t','custom',2,NULL,'{}');
      INSERT INTO physical_entries VALUES('e','g',0,2,NULL,1000,'user');
      INSERT INTO audit_log(entity,entity_id,operation,at,reason) VALUES('task','t','edit',1000,'Test');").unwrap();
    drop(d);
    let d = open_database(&path).unwrap();
    assert!(check_integrity(&d).unwrap());
    assert_eq!(count(&d, "tasks"), 1);
    assert_eq!(count(&d, "goals"), 1);
    assert_eq!(count(&d, "goal_entries"), 1);
    assert_eq!(count(&d, "audit_log"), 1);
    assert_eq!(
        d.query_row("SELECT missed_count FROM day_results", [], |r| r
            .get::<_, Option<i64>>(0))
            .unwrap(),
        None
    );
    assert_eq!(
        d.query_row("SELECT score FROM day_results", [], |r| r.get::<_, f64>(0))
            .unwrap(),
        100.
    );
    assert_eq!(
        d.query_row("SELECT weekdays FROM template_tasks", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        31
    );
    assert_eq!(
        d.query_row("SELECT notes FROM days", [], |r| r.get::<_, String>(0))
            .unwrap(),
        "Original"
    );
    let copies: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "backup"))
        .collect();
    assert_eq!(copies.len(), 1);
    let copy = Connection::open(&copies[0]).unwrap();
    assert_eq!(
        copy.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
            .unwrap(),
        1
    );
}
#[test]
fn invalid_legacy_fk_rolls_back() {
    let mut d = Connection::open_in_memory().unwrap();
    d.pragma_update(None, "foreign_keys", "OFF").unwrap();
    d.execute_batch(MIGRATIONS[0]).unwrap();
    d.execute_batch(
        "INSERT INTO days(date,template_id,timezone) VALUES('2030-01-01','absent','Etc/UTC')",
    )
    .unwrap();
    assert!(migrate(&mut d).is_err());
    assert_eq!(
        d.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
            .unwrap(),
        1
    );
}
#[test]
fn formula_standard_custom_pending_and_invalid() {
    assert_eq!(discipline(1, 1, 0, 2, [100., 80., 0.]), Some(90.));
    assert_eq!(discipline(0, 0, 0, 0, [100., 80., 0.]), None);
    assert_eq!(discipline(0, 0, 0, 2, [100., 80., 20.]), Some(0.));
    assert_eq!(discipline(1, 1, 1, 3, [100., 60., 10.]), Some(170. / 3.));
    assert_eq!(discipline(2, 1, 0, 2, [100., 80., 0.]), None);
    assert_eq!(discipline(1, 0, 0, 1, [f64::NAN, 80., 0.]), None);
}
#[test]
fn import_roundtrip_all_generic_types_no_history() {
    let t = template::parse(FIXTURE).unwrap();
    let output = template::export(&t).unwrap();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&output).unwrap(),
        serde_json::to_value(&t).unwrap()
    );
    let mut d = db();
    template::import(&mut d, &output, "example").unwrap();
    for table in [
        "days",
        "tasks",
        "day_results",
        "time_sessions",
        "achievements",
    ] {
        assert_eq!(count(&d, table), 0);
    }
    assert_eq!(count(&d, "template_tasks"), 3);
    assert_eq!(count(&d, "goal_definitions"), 4);
    assert_eq!(count(&d, "subtasks"), 2);
    assert_eq!(count(&d, "reminders"), 2);
    assert_eq!(count(&d, "learning_directions"), 1);
    assert_eq!(count(&d, "books"), 1);
    assert_eq!(count(&d, "marathons"), 1);
    assert!(check_integrity(&d).unwrap());
}
#[test]
fn import_collision_is_atomic() {
    let mut d = db();
    template::import(&mut d, FIXTURE, "sample").unwrap();
    assert!(template::import(&mut d, FIXTURE, "sample").is_err());
    assert_eq!(count(&d, "template_versions"), 2);
    assert_eq!(count(&d, "audit_log"), 1);
    // Fail after inserting the new rule: category collision must roll back it too.
    d.execute(
        "INSERT INTO categories(id,name) VALUES('other-custom','Occupied')",
        [],
    )
    .unwrap();
    assert!(template::import(&mut d, FIXTURE, "other").is_err());
    assert_eq!(count(&d, "discipline_rules"), 2);
}
#[test]
fn malformed_templates_rejected() {
    for (from, to) in [
        ("\"version\":1", "\"version\":99"),
        ("09:00", "25:00"),
        ("2030-01-07", "2030-02-30"),
        ("\"weekdays\":[1]", "\"weekdays\":[0]"),
        ("#9580ab", "invalid"),
        ("\"category\":\"custom\"", "\"category\":\"missing\""),
        ("\"kind\":\"check\"", "\"kind\":\"unknown\""),
        ("\"target\":3", "\"target\":-1"),
        ("\"late\":80", "\"late\":101"),
        ("\"format\":", "\"extra\":true,\"format\":"),
    ] {
        assert!(
            template::parse(&FIXTURE.replacen(from, to, 1)).is_err(),
            "{from} -> {to}"
        );
    }
    assert!(template::parse(&"x".repeat(4 * 1024 * 1024 + 1)).is_err());
}
#[test]
fn rule_changes_do_not_rewrite_old_scores() {
    let d = db();
    d.execute_batch(
        "INSERT INTO days(date,timezone) VALUES('2030-01-07','Etc/UTC');
      INSERT INTO day_results(day,revision,at,accountable,on_time,late,excused,score,rule_id,missed_count)
        VALUES('2030-01-07',1,1000,2,1,1,0,90,'standard-v1',0);
      INSERT INTO discipline_rules VALUES('custom',1,100,50,0,10,'2030-01-08');
      INSERT INTO days(date,timezone,rule_id) VALUES('2030-01-08','Etc/UTC','custom');
      INSERT INTO day_results(day,revision,at,accountable,on_time,late,excused,score,rule_id,missed_count)
        VALUES('2030-01-08',1,2000,2,1,1,0,75,'custom',0);",
    )
    .unwrap();
    assert!(d
        .execute("UPDATE discipline_rules SET late=10", [])
        .is_err());
    assert!(d
        .execute(
            "UPDATE days SET rule_id='custom' WHERE date='2030-01-07'",
            []
        )
        .is_err());
    assert!(d.execute("UPDATE day_results SET score=75", []).is_err());
    assert_eq!(
        d.query_row(
            "SELECT score FROM day_results WHERE day='2030-01-07'",
            [],
            |r| r.get::<_, f64>(0)
        )
        .unwrap(),
        90.
    );
}
#[test]
fn backup_wal_reopen_and_no_overwrite() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("test.sqlite3");
    let copy = dir.path().join("copy.backup");
    let mut d = open_database(&path).unwrap();
    template::import(&mut d, FIXTURE, "copy").unwrap();
    backup_database(&d, &copy).unwrap();
    assert!(backup_database(&d, &copy).is_err());
    drop(d);
    let copy = Connection::open(copy).unwrap();
    assert!(check_integrity(&copy).unwrap());
    assert_eq!(count(&copy, "template_tasks"), 3);
    let d = open_database(&path).unwrap();
    assert_eq!(count(&d, "template_tasks"), 3);
}
#[test]
fn runtime_sqlite_version() {
    let d = db();
    let version: String = d
        .query_row("SELECT sqlite_version()", [], |r| r.get(0))
        .unwrap();
    println!("bundled SQLite {version}");
}

#[test]
fn missing_checksum_not_silently_adopted_for_v2() {
    let mut d = db();
    d.execute("DELETE FROM migration_checksums WHERE version=2", [])
        .unwrap();
    assert!(migrate(&mut d).is_err());
    assert_eq!(
        count(&d, "migration_checksums"),
        MIGRATIONS.len() as i64 - 1
    );
}
