use chrono::{Datelike, Days, NaiveDate, TimeZone, Utc};
use life_control_core::{
    migrate, open_database,
    planner::{self, history},
    MIGRATIONS,
};
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

const UTC: &str = "UTC";
const DATE: &str = "2032-03-01";
fn at(y: i32, m: u32, d: u32, h: u32, minute: u32) -> i64 {
    Utc.with_ymd_and_hms(y, m, d, h, minute, 0)
        .unwrap()
        .timestamp()
}
fn now() -> i64 {
    at(2032, 3, 2, 9, 0)
}
fn database() -> Connection {
    let mut d = Connection::open_in_memory().unwrap();
    migrate(&mut d).unwrap();
    d
}
fn command(db: &mut Connection, value: Value, zone: &str, time: i64) -> Result<(), String> {
    history::change(db, serde_json::from_value(value).unwrap(), zone, time)
}
fn detail(db: &Connection, date: &str) -> Value {
    serde_json::to_value(history::detail(db, date).unwrap()).unwrap()
}
fn count(db: &Connection, query: &str) -> i64 {
    db.query_row(query, [], |r| r.get(0)).unwrap()
}
fn prepare(db: &mut Connection, date: &str, zone: &str, time: i64) {
    command(
        db,
        json!({"op":"prepare","date":date,"from_template":false}),
        zone,
        time,
    )
    .unwrap();
}
fn add_task(db: &mut Connection, date: &str, title: &str, required: bool) -> Value {
    command(
        db,
        json!({"op":"add_task","date":date,"task":{"id":"","title":title,"required":required}}),
        UTC,
        now(),
    )
    .unwrap();
    detail(db, date)["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["title"] == title)
        .unwrap()
        .clone()
}
fn correct(db: &mut Connection, date: &str, task: &Value, facts: Value) -> Result<(), String> {
    command(
        db,
        json!({"op":"correct_task","date":date,"id":task["id"],"revision":task["revision"],"facts":facts}),
        UTC,
        now(),
    )
}
fn close(db: &mut Connection, date: &str, outcomes: Value) -> Result<(), String> {
    let d = detail(db, date);
    command(
        db,
        json!({"op":"close","date":date,"revision":d["revision"],"notes":"Ручная заметка","target":90,"outcomes":outcomes}),
        UTC,
        now(),
    )
}

#[test]
fn completed_day_is_idempotent_and_restarts_with_frozen_rule() {
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join("history.sqlite3");
    let mut db = open_database(&file).unwrap();
    prepare(&mut db, DATE, UTC, now());
    let task = add_task(&mut db, DATE, "Проверка", true);
    correct(
        &mut db,
        DATE,
        &task,
        json!({"status":"done","reason":"Уточнение","comment":"",
        "actual_end":"2032-03-01T10:43:17","event_at":"2032-03-01T10:43:17"}),
    )
    .unwrap();
    close(&mut db, DATE, json!([])).unwrap();
    close(&mut db, DATE, json!([])).unwrap();
    assert_eq!(count(&db, "SELECT count(*) FROM day_results"), 1);
    planner::change(&mut db,serde_json::from_value(json!({"op":"save_rules","rules":{"on_time":85,"late":55,"missed":3,"grace_minutes":5}})).unwrap(),UTC,now()).unwrap();
    drop(db);
    let db = open_database(&file).unwrap();
    let data = detail(&db, DATE);
    assert_eq!(data["state"], "closed");
    assert_eq!(data["result"]["score"], json!(100.));
    assert_eq!(data["rules"]["grace_minutes"], 30);
    assert_eq!(data["notes"], "Ручная заметка");
    assert!(data["tasks"][0]["actual_start"].is_null());
    assert!(data["tasks"][0]["actual_seconds"].is_null());
    assert_eq!(data["tasks"][0]["actual_end"], at(2032, 3, 1, 10, 43) + 17);
    assert_eq!(data["tasks"][0]["event_at"], at(2032, 3, 1, 10, 43) + 17);
    assert_eq!(data["tasks"][0]["marked_at"], now());
    assert_eq!(count(&db, "SELECT count(*) FROM days"), 1);
}

#[test]
fn closing_scores_explicit_miss_and_unfinished_separately_and_excludes_optional() {
    let mut db = database();
    planner::change(&mut db,serde_json::from_value(json!({"op":"save_rules","rules":{"on_time":100,"late":80,"missed":20,"grace_minutes":30}})).unwrap(),UTC,now()).unwrap();
    prepare(&mut db, DATE, UTC, now());
    let done = add_task(&mut db, DATE, "Готово", true);
    correct(
        &mut db,
        DATE,
        &done,
        json!({"status":"done","reason":"Заполнение","comment":""}),
    )
    .unwrap();
    let missed = add_task(&mut db, DATE, "Пропуск", true);
    let excused = add_task(&mut db, DATE, "Отмена", true);
    let _ = add_task(&mut db, DATE, "Без отметки", true);
    let optional = add_task(&mut db, DATE, "Необязательная", false);
    correct(
        &mut db,
        DATE,
        &optional,
        json!({"status":"late","reason":"Отметка","comment":""}),
    )
    .unwrap();
    assert!(close(
        &mut db,
        DATE,
        json!([{"id":missed["id"],"revision":missed["revision"],"status":"missed","reason":""}])
    )
    .is_err());
    close(&mut db,DATE,json!([
        {"id":missed["id"],"revision":missed["revision"],"status":"missed","reason":"Причина пропуска"},
        {"id":excused["id"],"revision":excused["revision"],"status":"excused","reason":"Уважительная причина"},
    ])).unwrap();
    let result = detail(&db, DATE)["result"].clone();
    assert_eq!(result["score"], json!(40.));
    assert_eq!(result["accountable"], 3);
    assert_eq!(result["excused"], 1);
    let blank = "2032-02-29";
    prepare(&mut db, blank, UTC, now());
    let _ = add_task(&mut db, blank, "Необязательная задача", false);
    close(&mut db, blank, json!([])).unwrap();
    assert!(detail(&db, blank)["result"]["score"].is_null());
}

#[test]
fn failed_write_rolls_back_completion_and_corrections() {
    let mut db = database();
    prepare(&mut db, DATE, UTC, now());
    let task = add_task(&mut db, DATE, "Запись", true);
    let audit_before = count(&db, "SELECT count(*) FROM audit_log");
    db.execute_batch("CREATE TRIGGER test_stop BEFORE INSERT ON day_results BEGIN SELECT RAISE(ABORT,'write failure'); END;").unwrap();
    assert!(close(
        &mut db,
        DATE,
        json!([{"id":task["id"],"revision":task["revision"],"status":"missed","reason":"Проверка"}])
    )
    .is_err());
    let after = detail(&db, DATE);
    assert_eq!(after["state"], "open");
    assert_eq!(after["tasks"][0]["status"], "pending");
    assert_eq!(count(&db, "SELECT count(*) FROM audit_log"), audit_before);
    db.execute_batch("DROP TRIGGER test_stop").unwrap();
    close(&mut db, DATE, json!([])).unwrap();
    db.execute_batch("CREATE TRIGGER test_stop BEFORE INSERT ON day_results BEGIN SELECT RAISE(ABORT,'write failure'); END;").unwrap();
    assert!(correct(
        &mut db,
        DATE,
        &task,
        json!({"status":"done","reason":"Заполнено","comment":"Комментарий"})
    )
    .is_err());
    assert_eq!(detail(&db, DATE)["tasks"][0]["status"], "pending");
    db.execute_batch("DROP TRIGGER test_stop").unwrap();
    correct(
        &mut db,
        DATE,
        &task,
        json!({"status":"done","reason":"Заполнено","comment":"Комментарий"}),
    )
    .unwrap();
    assert_eq!(detail(&db, DATE)["result"]["revision"], 2);
    let audits = serde_json::to_value(history::audit_page(&db, DATE, None).unwrap()).unwrap();
    assert_eq!(audits[0]["reason"], "Заполнено");
    assert_eq!(audits[0]["before"]["task"]["status"], "pending");
    assert_eq!(audits[0]["after"]["task"]["status"], "done");
    assert_eq!(audits[0]["recorded_at"], now());
    assert_eq!(count(&db, "SELECT count(*) FROM day_results"), 2);
    assert!(correct(
        &mut db,
        DATE,
        &task,
        json!({"status":"missed","reason":"Старая версия","outcome_reason":"Пропуск","comment":""})
    )
    .is_err());
}

#[test]
fn composite_goal_remains_partial_until_all_parts_and_history_keeps_snapshot() {
    let mut db = database();
    let time = at(2032, 3, 1, 10, 0);
    let op = json!({"op":"save_goal","goal":{"id":"","title":"Составная цель","kind":"composite","required":true,"config":{"parts":[{"title":"А","target":2},{"title":"Б","target":3}]}}});
    let def = planner::change(&mut db, serde_json::from_value(op).unwrap(), UTC, time)
        .unwrap()
        .unwrap();
    let _ = planner::current_day(&mut db, UTC, time).unwrap();
    let task = detail(&db, DATE)["tasks"][0].clone();
    assert!(correct(
        &mut db,
        DATE,
        &task,
        json!({"status":"done","reason":"Проверка","comment":"","goal_values":[2,1]})
    )
    .is_err());
    correct(
        &mut db,
        DATE,
        &task,
        json!({"status":"pending","reason":"Частичный прогресс","comment":"","goal_values":[2,1]}),
    )
    .unwrap();
    close(&mut db, DATE, json!([])).unwrap();
    let model = detail(&db, DATE);
    assert_eq!(model["result"]["score"], json!(0.));
    assert_eq!(model["result"]["accountable"], 1);
    assert_eq!(model["goals"][0]["progress"], json!([2., 1.]));
    let new = json!({"op":"save_goal","goal":{"id":def,"title":"Новое определение","kind":"check","required":true}});
    planner::change(&mut db, serde_json::from_value(new).unwrap(), UTC, now()).unwrap();
    correct(&mut db,DATE,&model["tasks"][0],json!({"status":"done","reason":"Вторая часть подтверждена","comment":"","goal_values":[2,3]})).unwrap();
    let saved = detail(&db, DATE);
    assert_eq!(saved["goals"][0]["title"], "Составная цель");
    assert_eq!(saved["result"]["score"], json!(100.));
}

#[test]
fn rollover_handles_leap_year_new_year_zone_change_and_multi_day_absence() {
    let mut db = database();
    let start = at(2032, 2, 29, 23, 54);
    let plan = json!({"op":"save_schedule","name":"Регулярный","weekdays":[1,2,3,4,5,6,7]});
    let id = planner::change(&mut db, serde_json::from_value(plan).unwrap(), UTC, start)
        .unwrap()
        .unwrap();
    for (title, wake) in [("Ночная задача", false), ("Сон", true)] {
        let task = json!({"op":"save_task","schedule":id,"task":{"id":"","title":title,"required":true,
            "start":"23:30","end":"00:30","end_day_offset":1,"wake_day":wake,"parallel":true}});
        planner::change(&mut db, serde_json::from_value(task).unwrap(), UTC, start).unwrap();
    }
    command(&mut db, json!({"op":"rollover"}), UTC, start).unwrap();
    let after_midnight = at(2032, 3, 1, 0, 12);
    command(&mut db, json!({"op":"rollover"}), UTC, after_midnight).unwrap();
    command(
        &mut db,
        json!({"op":"rollover"}),
        "Europe/Moscow",
        after_midnight,
    )
    .unwrap();
    assert_eq!(count(&db, "SELECT count(*) FROM days"), 2);
    let feb = detail(&db, "2032-02-29");
    assert!(feb["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .any(|t| t["title"] == "Ночная задача" && t["planned_start"] == at(2032, 2, 29, 23, 30)));
    let mar = detail(&db, DATE);
    let sleep = mar["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["title"] == "Сон")
        .unwrap();
    assert_eq!(sleep["sleep"]["planned_bed"], at(2032, 2, 29, 23, 30));
    assert_eq!(sleep["sleep"]["planned_wake"], at(2032, 3, 1, 0, 30));
    assert!(sleep["sleep"]["actual_bed"].is_null());
    correct(
        &mut db,
        DATE,
        sleep,
        json!({"status":"pending","reason":"Подтверждён только подъём","comment":"",
        "sleep_wake":"2032-03-01T00:31"}),
    )
    .unwrap();
    let resumed = at(2033, 1, 1, 8, 0);
    command(&mut db, json!({"op":"rollover"}), UTC, resumed).unwrap();
    assert_eq!(count(&db, "SELECT count(*) FROM days"), 3);
    assert!(detail(&db, "2032-12-31").is_null());
    assert_eq!(detail(&db, "2033-01-01")["tasks"][0]["status"], "pending");
    assert_eq!(detail(&db, "2032-02-29")["state"], "open");
}

#[test]
fn dst_fold_and_gap_use_saved_timezone_and_unknown_sleep_stays_unknown() {
    let mut db = database();
    let time = at(2030, 11, 5, 12, 0);
    prepare(&mut db, "2030-10-27", "Europe/Berlin", time);
    let draft = json!({"id":"","title":"Сон","required":true,"start":"22:30","end":"07:00","wake_day":true,"end_day_offset":1});
    command(
        &mut db,
        json!({"op":"add_task","date":"2030-10-27","task":draft}),
        UTC,
        time,
    )
    .unwrap();
    let before = detail(&db, "2030-10-27");
    let task = &before["tasks"][0];
    let mut action = json!({"op":"correct_task","date":"2030-10-27","id":task["id"],"revision":task["revision"],
        "facts":{"status":"pending","reason":"Пробуждение","comment":"","sleep_wake":"2030-10-27T02:30"}});
    assert!(command(&mut db, action.clone(), "Europe/Moscow", time).is_err());
    action["facts"]["fold"] = json!("later");
    command(&mut db, action, "Europe/Moscow", time).unwrap();
    let saved = detail(&db, "2030-10-27");
    assert_eq!(saved["timezone"], "Europe/Berlin");
    assert_eq!(
        saved["tasks"][0]["sleep"]["actual_wake"],
        at(2030, 10, 27, 1, 30)
    );
    assert!(saved["tasks"][0]["sleep"]["actual_bed"].is_null());
    prepare(&mut db, "2030-03-31", "Europe/Berlin", time);
    command(
        &mut db,
        json!({"op":"add_task","date":"2030-03-31","task":draft}),
        UTC,
        time,
    )
    .unwrap();
    let spring = detail(&db, "2030-03-31");
    assert!(command(&mut db,json!({"op":"correct_task","date":"2030-03-31","id":spring["tasks"][0]["id"],
        "revision":spring["tasks"][0]["revision"],"facts":{"status":"pending","reason":"Уточнение","comment":"",
        "sleep_wake":"2030-03-31T02:30","fold":"later"}}),UTC,time).is_err());
}

#[test]
fn calendar_reads_only_requested_month_and_pages_audit_in_large_history() {
    let mut db = database();
    let tx = db.transaction().unwrap();
    let start = NaiveDate::from_ymd_opt(2024, 1, 1).unwrap();
    for n in 0..1825 {
        let date = start.checked_add_days(Days::new(n)).unwrap();
        tx.execute(
            "INSERT INTO days(date,timezone) VALUES(?1,'UTC')",
            [date.to_string()],
        )
        .unwrap();
    }
    tx.commit().unwrap();
    let february = serde_json::to_value(history::month(&db, 2024, 2).unwrap()).unwrap();
    assert_eq!(february.as_array().unwrap().len(), 29);
    assert_eq!(february[0]["date"], "2024-02-01");
    assert!(detail(&db, "2023-12-31").is_null());
    assert!(history::month(&db, 2024, 13).is_err());
    for i in 0..30 {
        let date = start.with_day(3).unwrap();
        db.execute("INSERT INTO audit_log(entity,entity_id,operation,at,reason,history_day) VALUES('day',?1,'note',?2,'Проверка',?1)",
            params![date.to_string(),i]).unwrap();
    }
    let first =
        serde_json::to_value(history::audit_page(&db, "2024-01-03", None).unwrap()).unwrap();
    assert_eq!(first.as_array().unwrap().len(), 25);
    let rest = history::audit_page(&db, "2024-01-03", first[24]["id"].as_i64()).unwrap();
    assert_eq!(rest.len(), 5);
}

#[test]
fn migration_four_preserves_existing_day_results_without_inventing_targets() {
    let mut db = Connection::open_in_memory().unwrap();
    db.execute_batch("CREATE TABLE migration_checksums(version INTEGER PRIMARY KEY, sha256 TEXT NOT NULL) STRICT;").unwrap();
    for (i, sql) in MIGRATIONS[..4].iter().enumerate() {
        db.execute_batch(sql).unwrap();
        db.execute(
            "INSERT INTO migration_checksums VALUES(?1,?2)",
            params![i + 1, format!("{:x}", Sha256::digest(sql.as_bytes()))],
        )
        .unwrap();
    }
    db.execute_batch("INSERT INTO days(date,timezone,state,closed_at) VALUES('2025-01-01','UTC','closed','2025-01-01');
        INSERT INTO day_results(day,revision,at,accountable,on_time,late,excused,score,missed_count)
          VALUES('2025-01-01',1,1,1,1,0,0,100,0);").unwrap();
    migrate(&mut db).unwrap();
    let result = detail(&db, "2025-01-01");
    assert_eq!(result["result"]["score"], json!(100.));
    assert!(result["result"]["target"].is_null());
}

#[test]
fn p4_default_target_is_ninety_and_existing_choices_remain() {
    let mut db = database();
    prepare(&mut db, DATE, UTC, now());
    assert_eq!(detail(&db, DATE)["default_target"], json!(90.));
    close(&mut db, DATE, json!([])).unwrap();
    let next = "2032-03-02";
    prepare(&mut db, next, UTC, now());
    let revision = detail(&db, next)["revision"].clone();
    command(
        &mut db,
        json!({"op":"close","date":next,"revision":revision,"notes":"","target":77,
        "outcomes":[],"remember_target":true}),
        UTC,
        now(),
    )
    .unwrap();
    assert_eq!(detail(&db, DATE)["default_target"], json!(77.));
    assert_eq!(detail(&db, DATE)["result"]["target"], json!(90.));
    assert_eq!(detail(&db, next)["result"]["target"], json!(77.));
}
