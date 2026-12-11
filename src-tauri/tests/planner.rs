use chrono::{TimeZone, Utc};
use life_control_core::{migrate, open_database, planner, template, MIGRATIONS};
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

const ZONE: &str = "Europe/Moscow";
fn at(day: u32, hour: u32, minute: u32) -> i64 {
    Utc.with_ymd_and_hms(2030, 1, day, hour, minute, 0)
        .unwrap()
        .timestamp()
}
fn command(db: &mut Connection, value: Value, time: i64) -> Result<Option<String>, String> {
    planner::change(db, serde_json::from_value(value).unwrap(), ZONE, time)
}
fn act(db: &mut Connection, action: Value, time: i64) -> Result<Option<String>, String> {
    command(db, json!({"op":"day","action":action}), time)
}
fn day(db: &mut Connection, time: i64) -> Value {
    serde_json::to_value(planner::current_day(db, ZONE, time).unwrap()).unwrap()
}
fn draft(title: &str, start: Option<&str>, end: Option<&str>) -> Value {
    json!({"id":"","title":title,"required":true,"start":start,"end":end,
        "weekdays":[1,2,3,4,5,6,7],"subtasks":["Проверка"],"reminders":[5]})
}
fn new_schedule(db: &mut Connection, name: &str, weekdays: Vec<u8>) -> String {
    command(
        db,
        json!({"op":"save_schedule","name":name,"weekdays":weekdays}),
        at(7, 5, 0),
    )
    .unwrap()
    .unwrap()
}
fn count(db: &Connection, statement: &str) -> i64 {
    db.query_row(statement, [], |row| row.get(0)).unwrap()
}
fn test_db() -> Connection {
    let mut db = Connection::open_in_memory().unwrap();
    migrate(&mut db).unwrap();
    db
}

#[test]
fn guide_preview_does_not_materialize_an_assigned_day() {
    let mut db = test_db();
    let schedule = new_schedule(&mut db, "Учебный пример", vec![1, 2, 3, 4, 5, 6, 7]);
    let task = draft("Запланированная задача", Some("09:00"), Some("09:20"));
    command(
        &mut db,
        json!({"op":"save_task","schedule":schedule,"task":task}),
        at(7, 5, 0),
    )
    .unwrap();
    let before = count(&db, "SELECT count(*) FROM days");
    let preview =
        serde_json::to_value(planner::preview_day(&db, ZONE, at(7, 6, 0)).unwrap()).unwrap();
    assert_eq!(preview["tasks"], json!([]));
    assert_eq!(count(&db, "SELECT count(*) FROM days"), before);
    let regular = day(&mut db, at(7, 6, 0));
    assert_eq!(regular["tasks"][0]["title"], "Запланированная задача");
    assert_eq!(count(&db, "SELECT count(*) FROM days"), before + 1);
}

#[test]
fn minute_recurrence_overlap_and_snapshot_survive_restart() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("planner.sqlite3");
    let mut db = open_database(&path).unwrap();
    let monday = new_schedule(&mut db, "Будни", vec![1, 2, 3, 4, 5]);
    let saturday = new_schedule(&mut db, "Суббота", vec![6]);
    let _sunday = new_schedule(&mut db, "Воскресенье", vec![7]);
    let mut first = draft("Точный интервал", Some("09:17"), Some("10:43"));
    first["weekdays"] = json!([1]);
    let id = command(
        &mut db,
        json!({"op":"save_task","schedule":monday,"task":first}),
        at(7, 5, 0),
    )
    .unwrap()
    .unwrap();
    let mut other = draft("Одновременно", Some("10:01"), Some("10:21"));
    assert!(command(
        &mut db,
        json!({"op":"save_task","schedule":monday,"task":other}),
        at(7, 5, 0)
    )
    .unwrap_err()
    .contains("Пересечение"));
    other["parallel"] = json!(true);
    command(
        &mut db,
        json!({"op":"save_task","schedule":monday,"task":other}),
        at(7, 5, 0),
    )
    .unwrap();
    command(
        &mut db,
        json!({"op":"save_task","schedule":saturday,"task":draft("Гибкая",None,None)}),
        at(7, 5, 0),
    )
    .unwrap();
    let initial = day(&mut db, at(7, 6, 16));
    assert_eq!(initial["tasks"].as_array().unwrap().len(), 2);
    assert_eq!(initial["tasks"][0]["planned_start"], at(7, 6, 17));
    assert_eq!(initial["tasks"][0]["planned_end"], at(7, 7, 43));
    assert_eq!(initial["tasks"][0]["subtasks"][0]["completed"], false);
    assert_eq!(initial["tasks"][0]["reminders"], json!([5]));
    let task = &initial["tasks"][0];
    act(
        &mut db,
        json!({"action":"status","id":task["id"],"revision":task["revision"],"status":"complete"}),
        at(7, 8, 13),
    )
    .unwrap();
    command(&mut db, json!({"op":"save_task","schedule":monday,"task":{ "id":id,"title":"Новое название","required":true,"start":"08:01","end":"08:49","weekdays":[1] }}), at(7,8,13)).unwrap();
    command(
        &mut db,
        json!({"op":"save_rules","rules":{"on_time":90,"late":50,"missed":3,"grace_minutes":10}}),
        at(7, 8, 13),
    )
    .unwrap();
    drop(db);
    let mut db = open_database(&path).unwrap();
    let saved = day(&mut db, at(7, 8, 14));
    assert_eq!(saved["tasks"][0]["title"], "Точный интервал");
    assert_eq!(saved["tasks"][0]["status"], "done");
    assert_eq!(saved["tasks"][0]["marked_at"], at(7, 8, 13));
    assert!(saved["tasks"][0]["actual_start"].is_null());
    assert!(saved["tasks"][0]["actual_end"].is_null());
    assert_eq!(saved["rules"]["on_time"], json!(100.0));
    assert_eq!(saved["score"], json!(50.0));
    assert_eq!(count(&db, "SELECT count(*) FROM days"), 1);
    assert_eq!(day(&mut db, at(8, 5, 0))["rules"]["on_time"], json!(90.0));
    assert_eq!(
        day(&mut db, at(8, 5, 0))["tasks"].as_array().unwrap().len(),
        1
    );
    assert_eq!(day(&mut db, at(12, 5, 0))["tasks"][0]["title"], "Гибкая");
}

#[test]
fn move_night_and_corrections_preserve_facts_and_require_reasons() {
    let mut db = test_db();
    let mut night = draft("Ночная задача", Some("23:40"), Some("00:20"));
    night["end_day_offset"] = json!(1);
    let start = at(7, 20, 40);
    let added = act(&mut db, json!({"action":"save_task","task":night}), start)
        .unwrap()
        .unwrap();
    let initial = day(&mut db, start);
    let rev = initial["tasks"][0]["revision"].clone();
    assert!(act(
        &mut db,
        json!({"action":"status","id":added,"revision":rev,"status":"missed"}),
        start
    )
    .is_err());
    assert!(act(
        &mut db,
        json!({"action":"status","id":added,"revision":rev,"status":"excused"}),
        start
    )
    .is_err());
    for (from, to) in [("23:45", "00:25"), ("23:48", "00:30")] {
        let current = day(&mut db, start);
        act(
            &mut db,
            json!({"action":"move","id":added,"revision":current["tasks"][0]["revision"],
            "start":from,"end":to,"overnight":true,"parallel":false,"reason":"Уточнение плана"}),
            start,
        )
        .unwrap();
    }
    let current = day(&mut db, at(7, 21, 5));
    assert_eq!(current["tasks"][0]["status"], "rescheduled");
    assert_eq!(current["tasks"][0]["day"], "2030-01-07");
    assert_eq!(count(&db, "SELECT count(*) FROM task_moves"), 2);
    act(&mut db,json!({"action":"status","id":added,"revision":current["tasks"][0]["revision"],"status":"active"}),at(7,21,5)).unwrap();
    let active = day(&mut db, at(7, 21, 10));
    act(&mut db,json!({"action":"status","id":added,"revision":active["tasks"][0]["revision"],"status":"complete"}),at(7,21,10)).unwrap();
    assert_eq!(count(&db, "SELECT actual_seconds FROM tasks"), 300);
    assert_eq!(count(&db, "SELECT count(*) FROM days"), 1);
    // A separate point event is late after the inclusive end of the grace window.
    let mut point = draft("Встреча", Some("10:03"), Some("10:03"));
    point["point_event"] = json!(true);
    point["grace_minutes"] = json!(0);
    let id = act(
        &mut db,
        json!({"action":"save_task","task":point}),
        at(8, 7, 0),
    )
    .unwrap()
    .unwrap();
    let planned = day(&mut db, at(8, 7, 0));
    assert_eq!(planned["tasks"][0]["status"], "pending");
    act(&mut db,json!({"action":"status","id":id,"revision":planned["tasks"][0]["revision"],"status":"complete"}),at(8,7,4)).unwrap();
    let late = day(&mut db, at(8, 7, 4));
    assert_eq!(late["tasks"][0]["status"], "late");
    assert_eq!(late["score"], json!(80.0));
    act(&mut db,json!({"action":"status","id":id,"revision":late["tasks"][0]["revision"],"status":"excused","reason":"Уважительная причина"}),at(8,7,5)).unwrap();
    let excused = day(&mut db, at(8, 7, 5));
    assert_eq!(excused["tasks"][0]["status"], "excused");
    assert!(excused["score"].is_null());
    assert_eq!(
        count(
            &db,
            "SELECT count(*) FROM audit_log WHERE operation='correct_status'"
        ),
        1
    );
}

#[test]
fn four_goal_types_and_composite_count_once() {
    let mut db = test_db();
    let now = at(7, 8, 0);
    let definitions = [
        ("A", "check", Value::Null, json!({})),
        ("B", "quantity", json!(5), json!({})),
        ("C", "duration", json!(60), json!({})),
        (
            "D",
            "composite",
            Value::Null,
            json!({"parts":[{"title":"Первая","target":2},{"title":"Вторая","target":3}]}),
        ),
    ];
    for (title, kind, target, config) in definitions {
        command(&mut db,json!({"op":"save_goal","goal":{"id":"","title":title,"kind":kind,"required":true,"target":target,"config":config}}),now).unwrap();
    }
    let model = day(&mut db, now);
    let goals = model["goals"].as_array().unwrap();
    assert_eq!(goals.len(), 4);
    assert_eq!(model["required"], 4);
    for (goal, values) in goals
        .iter()
        .zip([json!([1]), json!([5]), json!([60]), json!([2, 1])])
    {
        act(
            &mut db,
            json!({"action":"progress","id":goal["id"],"values":values}),
            now,
        )
        .unwrap();
    }
    assert_eq!(day(&mut db, now)["score"], json!(75.0));
    act(
        &mut db,
        json!({"action":"progress","id":goals[3]["id"],"values":[2,3]}),
        now,
    )
    .unwrap();
    assert_eq!(day(&mut db, now)["score"], json!(100.0));
    assert!(act(
        &mut db,
        json!({"action":"adjust","id":goals[1]["id"],"target":7,"reason":""}),
        now
    )
    .is_err());
    act(
        &mut db,
        json!({"action":"adjust","id":goals[1]["id"],"target":4,"reason":"Уточнение нагрузки"}),
        now,
    )
    .unwrap();
    assert_eq!(day(&mut db, now)["goals"][1]["target_count"], json!(4.0));
    assert_eq!(
        count(
            &db,
            "SELECT count(*) FROM audit_log WHERE operation='adjust_load'"
        ),
        1
    );
    command(
        &mut db,
        json!({"op":"save_goal","goal":{"id":"","title":"E","kind":"check","required":false}}),
        now,
    )
    .unwrap();
    assert_eq!(day(&mut db, now)["goals"].as_array().unwrap().len(), 5);
}

#[test]
fn portable_export_keeps_definitions_but_no_execution_history() {
    let mut db = test_db();
    let now = at(7, 8, 0);
    let schedule = new_schedule(&mut db, "День", vec![1, 7]);
    let mut input = draft("Разовая", None, None);
    input["once_on"] = json!("2030-01-07");
    input["color"] = json!("#ba7acd");
    input["comment"] = json!("Комментарий");
    input["duration_minutes"] = json!(25);
    command(
        &mut db,
        json!({"op":"save_task","schedule":schedule,"task":input}),
        now,
    )
    .unwrap();
    let view = day(&mut db, now);
    let task = &view["tasks"][0];
    act(
        &mut db,
        json!({"action":"status","id":task["id"],"revision":task["revision"],"status":"complete"}),
        now,
    )
    .unwrap();
    let export = planner::export(&db, None).unwrap();
    let original = template::parse(&export).unwrap();
    let mut clean = test_db();
    template::import(&mut clean, &export, "roundtrip").unwrap();
    assert_eq!(count(&clean, "SELECT count(*) FROM days"), 0);
    assert_eq!(count(&clean, "SELECT count(*) FROM tasks"), 0);
    let roundtrip = template::parse(&planner::export(&clean, None).unwrap()).unwrap();
    let mut expected = serde_json::to_value(&original.schedules[0].tasks[0]).unwrap();
    let mut actual = serde_json::to_value(&roundtrip.schedules[0].tasks[0]).unwrap();
    expected["id"] = Value::Null;
    actual["id"] = Value::Null;
    assert_eq!(actual, expected);
    assert_eq!(roundtrip.schedules[0].weekdays, [1, 7]);
    assert!(template::import(
        &mut clean,
        &export.replace("\"version\": 2", "\"version\": 99"),
        "bad"
    )
    .is_err());
    assert!(template::import(
        &mut clean,
        &export.replacen("\"version\": 2", "\"extra\": 0, \"version\": 2", 1),
        "bad"
    )
    .is_err());
    assert_eq!(count(&clean, "SELECT count(*) FROM planner_schedules"), 1);
}

#[test]
fn migration_three_adopts_legacy_definitions_and_keeps_facts() {
    let mut db = Connection::open_in_memory().unwrap();
    db.execute_batch("CREATE TABLE migration_checksums(version INTEGER PRIMARY KEY, sha256 TEXT NOT NULL) STRICT;").unwrap();
    for (i, sql) in MIGRATIONS[..3].iter().enumerate() {
        db.execute_batch(sql).unwrap();
        db.execute(
            "INSERT INTO migration_checksums VALUES(?1,?2)",
            params![i + 1, format!("{:x}", Sha256::digest(sql.as_bytes()))],
        )
        .unwrap();
    }
    db.execute_batch("INSERT INTO template_versions VALUES('legacy','legacy',1,'2030-01-01','Шаблон','standard-v1');
      INSERT INTO template_tasks(id,template_id,title,required,start_min,end_min,weekdays) VALUES('t','legacy','Сохранить',1,540,600,1);
      INSERT INTO days(date,timezone,rule_id) VALUES('2030-01-01','UTC','standard-v1');
      INSERT INTO tasks(id,day,title,template_task_id,required,status,marked_at) VALUES('done','2030-01-01','Факт','t',1,'done',1000000);").unwrap();
    migrate(&mut db).unwrap();
    assert_eq!(
        count(&db, "SELECT marked_at FROM tasks WHERE id='done'"),
        1000000
    );
    assert_eq!(
        planner::schedule_tasks(&db, "legacy").unwrap()[0].title,
        "Сохранить"
    );
    assert_eq!(count(&db, "SELECT weekday FROM planner_weekdays"), 1);
    assert!(life_control_core::check_integrity(&db).unwrap());
}

#[test]
fn clone_schedule_reassign_category_reorder_and_delete_without_erasing_day() {
    let mut db = test_db();
    let now = at(7, 8, 0);
    let source = new_schedule(&mut db, "Исходный", vec![1]);
    let category = command(&mut db, json!({"op":"save_category","category":{"id":"","name":"Заметки","color":"#9A64DA","icon":"book"}}), now).unwrap().unwrap();
    let replacement = command(&mut db, json!({"op":"save_category","category":{"id":"","name":"Записи","color":"#445566","icon":"star"}}), now).unwrap().unwrap();
    let mut first = draft("Первая", None, None);
    first["category"] = json!(category);
    let first = command(
        &mut db,
        json!({"op":"save_task","schedule":source,"task":first}),
        now,
    )
    .unwrap()
    .unwrap();
    let second = command(
        &mut db,
        json!({"op":"save_task","schedule":source,"task":draft("Вторая",None,None)}),
        now,
    )
    .unwrap()
    .unwrap();
    command(
        &mut db,
        json!({"op":"reorder_task","schedule":source,"id":second,"before":first}),
        now,
    )
    .unwrap();
    assert_eq!(planner::schedule_tasks(&db, &source).unwrap()[0].id, second);
    let copy = command(
        &mut db,
        json!({"op":"copy_schedule","id":source,"name":"Копия"}),
        now,
    )
    .unwrap()
    .unwrap();
    let copied = planner::schedule_tasks(&db, &copy).unwrap();
    assert_eq!(copied[0].title, "Вторая");
    assert_ne!(copied[0].id, second);
    command(
        &mut db,
        json!({"op":"save_schedule","id":copy,"name":"Вторник","weekdays":[2]}),
        now,
    )
    .unwrap();
    let before = day(&mut db, now);
    command(
        &mut db,
        json!({"op":"delete_category","id":category,"replacement":replacement}),
        now,
    )
    .unwrap();
    assert_eq!(
        planner::schedule_tasks(&db, &copy).unwrap()[1]
            .category
            .as_deref(),
        Some(replacement.as_str())
    );
    assert_eq!(day(&mut db, now)["tasks"], before["tasks"]);
    command(
        &mut db,
        json!({"op":"delete_task","id":first,"schedule":source}),
        now,
    )
    .unwrap();
    command(&mut db, json!({"op":"delete_schedule","id":source}), now).unwrap();
    assert!(planner::schedule_tasks(&db, &source).is_err());
    assert_eq!(day(&mut db, now)["tasks"].as_array().unwrap().len(), 2);
    assert_eq!(
        day(&mut db, at(8, 8, 0))["tasks"].as_array().unwrap().len(),
        2
    );
}

#[test]
fn actual_activity_union_and_flexible_move_are_transactional() {
    let mut db = test_db();
    let now = at(7, 9, 30);
    command(&mut db,json!({"op":"save_goal","goal":{"id":"","title":"Активность","kind":"duration","target":3600,"required":true}}),now).unwrap();
    let before = day(&mut db, now);
    let id = &before["goals"][0]["id"];
    act(&mut db,json!({"action":"progress","id":id,"values":[],"intervals":[[at(7,8,5),at(7,8,35)],[at(7,8,20),at(7,8,45)],[at(7,8,50),at(7,9,10)]]}),now).unwrap();
    let scored = day(&mut db, now);
    assert_eq!(scored["goals"][0]["progress"], json!([3600.]));
    assert_eq!(scored["score"], json!(100.));
    act(
        &mut db,
        json!({"action":"adjust","id":id,"target":3900,"reason":"Уточнение"}),
        now,
    )
    .unwrap();
    assert_eq!(day(&mut db, now)["goals"][0]["status"], "pending");
    let task = act(
        &mut db,
        json!({"action":"save_task","task":draft("Без времени",None,None)}),
        now,
    )
    .unwrap()
    .unwrap();
    let before = day(&mut db, now);
    let revision = &before["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == task)
        .unwrap()["revision"];
    act(&mut db,json!({"action":"move","id":task,"revision":revision,"start":"14:12","end":"14:50","overnight":false,"parallel":false,"reason":"План на день"}),now).unwrap();
    assert_eq!(
        count(
            &db,
            "SELECT count(*) FROM task_moves WHERE old_start IS NULL AND old_end IS NULL"
        ),
        1
    );
}

#[test]
fn p3_composite_adjustment_and_task_copy_preserve_independent_snapshots() {
    let mut db = test_db();
    let now = at(7, 8, 0);
    let monday = new_schedule(&mut db, "Понедельник", vec![1]);
    let tuesday = new_schedule(&mut db, "Вторник", vec![2]);
    let proposed = draft("Точный интервал", Some("09:17"), Some("10:43"));
    let original = command(
        &mut db,
        json!({"op":"save_task","schedule":monday,"task":proposed}),
        now,
    )
    .unwrap()
    .unwrap();
    let duplicate = command(
        &mut db,
        json!({"op":"save_task","schedule":tuesday,"task":proposed}),
        now,
    )
    .unwrap()
    .unwrap();
    assert_ne!(original, duplicate);
    let copied = planner::schedule_tasks(&db, &tuesday).unwrap();
    assert_eq!(copied[0].start.as_deref(), Some("09:17"));
    assert_eq!(copied[0].end.as_deref(), Some("10:43"));
    command(&mut db,json!({"op":"save_goal","goal":{"id":"","title":"Составная цель","kind":"composite","required":true,"config":{"parts":[{"title":"Первая","target":3},{"title":"Вторая","target":4}]}}}),now).unwrap();
    let model = day(&mut db, now);
    let id = model["goals"][0]["id"].clone();
    act(
        &mut db,
        json!({"action":"progress","id":id,"values":[2,4]}),
        now,
    )
    .unwrap();
    assert_eq!(day(&mut db, now)["goals"][0]["status"], "pending");
    assert!(act(
        &mut db,
        json!({"action":"adjust_parts","id":id,"targets":[2,4],"reason":""}),
        now
    )
    .is_err());
    act(
        &mut db,
        json!({"action":"adjust_parts","id":id,"targets":[2,4],"reason":"Уточнение"}),
        now,
    )
    .unwrap();
    let revised = day(&mut db, now);
    assert_eq!(revised["goals"][0]["status"], "done");
    assert_eq!(revised["goals"][0]["parts"][0]["target"], json!(2.));
    assert_eq!(
        count(
            &db,
            "SELECT count(*) FROM audit_log WHERE operation='adjust_load' AND reason='Уточнение'"
        ),
        1
    );
    assert_eq!(
        day(&mut db, at(8, 8, 0))["goals"][0]["parts"][0]["target"],
        json!(3.)
    );
}
