use chrono::{Datelike, Days, NaiveDate, TimeZone, Utc};
use life_control_core::{
    migrate, open_database,
    planner::{analytics, history, marathons},
    template,
};
use rusqlite::{params, Connection};
use serde_json::{json, Value};

const UTC: &str = "UTC";
fn at(y: i32, m: u32, d: u32) -> i64 {
    Utc.with_ymd_and_hms(y, m, d, 15, 0, 0).unwrap().timestamp()
}
fn now() -> i64 {
    at(2032, 3, 7)
}
fn database() -> Connection {
    let mut d = Connection::open_in_memory().unwrap();
    migrate(&mut d).unwrap();
    d
}
fn string_value<T: serde::Serialize>(value: T) -> Value {
    serde_json::to_value(value).unwrap()
}
fn result(db: &Connection, period: Value, time: i64) -> Value {
    string_value(analytics::report(db, serde_json::from_value(period).unwrap(), UTC, time).unwrap())
}
fn marathon(db: &Connection, id: &str, time: i64) -> Value {
    string_value(marathons::view(db, id, UTC, time).unwrap())
}
fn change(db: &mut Connection, cmd: Value, time: i64) -> Result<String, String> {
    marathons::change(db, serde_json::from_value(cmd).unwrap(), UTC, time)
}
fn history_action(db: &mut Connection, cmd: Value, time: i64) {
    history::change(db, serde_json::from_value(cmd).unwrap(), UTC, time).unwrap();
}
fn closed(db: &Connection, date: &str, required: u32, done: u32, target: Option<f64>) {
    db.execute(
        "INSERT INTO days(date,timezone,state,closed_at) VALUES(?1,'UTC','closed',?1)",
        [date],
    )
    .unwrap();
    for index in 0..required {
        let status = if index < done { "done" } else { "missed" };
        db.execute(
            "INSERT INTO tasks(id,day,title,required,status,reason,marked_at)
          VALUES(?1,?2,?3,1,?4,?5,?6)",
            params![
                format!("{date}-{index}"),
                date,
                format!("Задача {index}"),
                status,
                (status == "missed").then_some("Проверочная причина"),
                (status == "done").then_some(10)
            ],
        )
        .unwrap();
    }
    let score = (required > 0).then(|| f64::from(done) * 100. / f64::from(required));
    db.execute("INSERT INTO day_results(day,revision,at,accountable,on_time,late,excused,score,missed_count,target_score)
      VALUES(?1,1,100,?2,?3,0,0,?4,?5,?6)",params![date,required,done,score,required-done,target]).unwrap();
}
fn draft(title: &str, start: &str, end: &str, objectives: Value) -> Value {
    json!({"title":title,"description":"Описание тестового плана","starts_on":start,"ends_on":end,"target":90,"objectives":objectives})
}
fn save(db: &mut Connection, value: Value, time: i64) -> String {
    change(db, json!({"op":"save","draft":value}), time).unwrap()
}
fn transition(
    db: &mut Connection,
    id: &str,
    action: &str,
    reason: Option<&str>,
    time: i64,
) -> Result<String, String> {
    let value = marathon(db, id, time);
    change(
        db,
        json!({"op":"transition","id":id,"revision":value["revision"],"action":action,"reason":reason}),
        time,
    )
}

#[test]
fn averages_only_final_daily_scores_and_distinguishes_empty_zero_open_and_excluded() {
    let mut db = database();
    assert!(result(&db, json!({"kind":"all"}), now())["totals"]["average"].is_null());
    closed(&db, "2032-03-01", 1, 1, Some(90.));
    closed(&db, "2032-03-02", 5, 0, Some(90.));
    closed(&db, "2032-03-03", 0, 0, None);
    db.execute(
        "INSERT INTO days(date,timezone) VALUES('2032-03-04','UTC')",
        [],
    )
    .unwrap();
    db.execute("INSERT INTO tasks(id,day,title,required,status,reason) VALUES('excluded','2032-03-01','Отмена',1,'excused','Причина')",[]).unwrap();
    let scope = json!({"kind":"custom","from":"2032-03-01","to":"2032-03-05"});
    let before = result(&db, scope.clone(), now());
    assert_eq!(before["totals"]["average"], json!(50.));
    assert_eq!(before["totals"]["closed"], 3);
    assert_eq!(before["totals"]["zero"], 1);
    assert_eq!(before["totals"]["open"], 1);
    assert_eq!(before["totals"]["missing"], 1);
    assert_eq!(before["totals"]["unscored"], 1);
    assert_eq!(before["totals"]["excused"], 1);
    assert_eq!(before["totals"]["successful"], 1);
    assert_eq!(before["reasons"][0]["count"], 5);
    assert_eq!(before["heatmap"][1]["score"], json!(0.));
    assert!(before["heatmap"][2]["score"].is_null());
    assert_eq!(before["heatmap"][4]["state"], "missing");
    history_action(
        &mut db,
        json!({"op":"correct_task","date":"2032-03-02","id":"2032-03-02-0","revision":1,
        "facts":{"status":"done","reason":"Уточнение","comment":""}}),
        now(),
    );
    let after = result(&db, scope, now());
    assert_eq!(after["totals"]["average"], json!(60.));
    assert_eq!(after["totals"]["zero"], 0);
    assert_eq!(after["totals"]["missed"], 4);
    assert_eq!(after["previous"][0]["to"], "2032-02-29");
}

#[test]
fn periods_compare_calendar_equivalents_and_leap_dates() {
    let db = database();
    let leap = at(2032, 2, 29);
    let month = result(&db, json!({"kind":"month"}), leap);
    assert_eq!(month["range"]["from"], "2032-02-01");
    assert_eq!(month["previous"][0]["to"], "2032-01-29");
    let year = result(&db, json!({"kind":"year"}), leap);
    assert_eq!(year["previous"][0]["to"], "2031-02-28");
    let week = result(&db, json!({"kind":"week"}), leap);
    let start =
        NaiveDate::parse_from_str(week["range"]["from"].as_str().unwrap(), "%Y-%m-%d").unwrap();
    assert_eq!(start.weekday().number_from_monday(), 1);
    assert_eq!(
        week["previous"][0]["from"],
        (start - Days::new(7)).to_string()
    );
    let today = result(&db, json!({"kind":"today"}), leap);
    assert_eq!(today["range"]["to"], "2032-02-29");
    assert_eq!(today["previous"][0]["from"], "2032-02-28");
    let future = analytics::report(
        &db,
        analytics::Period::Custom {
            from: "2032-03-02".into(),
            to: "2032-03-04".into(),
        },
        UTC,
        leap,
    );
    assert!(future.is_err());
}

#[test]
fn planned_time_is_not_actual_and_reading_session_is_not_counted_twice() {
    let db = database();
    db.execute_batch("INSERT INTO days(date,timezone) VALUES('2032-03-01','UTC');
      INSERT INTO tasks(id,day,title,category_name,required,planned_start,planned_end) VALUES('plan','2032-03-01','План','Работа',1,100,3700);
      INSERT INTO time_sessions(id,day,kind,started_at,ended_at,source) VALUES('r','2032-03-01','reading',100,700,'user');
      INSERT INTO session_segments(id,session_id,started_at,ended_at) VALUES('a','r',100,400),('b','r',200,500),('c','r',600,700);
      INSERT INTO books(id,title) VALUES('book','Книга');
      INSERT INTO reading_entries(id,book_id,day,session_id,seconds,source) VALUES('linked','book','2032-03-01','r',500,'user'),('manual','book','2032-03-01',NULL,60,'user');
      INSERT INTO sleep_entries(id,day,planned_bed,planned_wake,actual_wake,source) VALUES('s','2032-03-01',100,700,721,'user');").unwrap();
    let view = result(
        &db,
        json!({"kind":"custom","from":"2032-03-01","to":"2032-03-01"}),
        now(),
    );
    let items = view["categories"].as_array().unwrap();
    let work = items.iter().find(|row| row["name"] == "Работа").unwrap();
    assert_eq!(work["planned"], 3600);
    assert!(work["actual"].is_null());
    assert_eq!(
        items.iter().find(|r| r["name"] == "Чтение").unwrap()["actual"],
        560
    );
    assert_eq!(view["sleep"]["wake_known"], 1);
    assert_eq!(view["sleep"]["bed_known"], 0);
    assert!(view["sleep"]["actual_seconds"].is_null());
}

#[test]
fn marathon_lifecycle_keeps_calendar_and_progress_separate_with_inclusive_overlap() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("analytics.sqlite3");
    let mut db = open_database(&file).unwrap();
    let plan = save(
        &mut db,
        draft(
            "Основной",
            "2032-03-01",
            "2032-03-07",
            json!([{"title":"Страницы","metric":"manual","unit":"стр.","target":20}]),
        ),
        at(2032, 3, 3),
    );
    let overlap = save(
        &mut db,
        draft("Другой", "2032-03-07", "2032-03-12", json!([])),
        at(2032, 3, 3),
    );
    transition(&mut db, &plan, "start", None, at(2032, 3, 3)).unwrap();
    transition(&mut db, &overlap, "start", None, at(2032, 3, 3)).unwrap();
    assert_eq!(marathon(&db, &overlap, at(2032, 3, 3))["state"], "active");
    for day in [1, 2, 4, 5] {
        closed(&db, &format!("2032-03-0{day}"), 1, 1, Some(90.));
    }
    let fifth = at(2032, 3, 5);
    let state = marathon(&db, &plan, fifth);
    assert_eq!(state["total_days"], 7);
    assert_eq!(state["calendar_day"], 5);
    assert_eq!(state["stats"]["successful"], 4);
    assert_eq!(state["current_streak"], 2);
    assert_eq!(state["best_streak"], 2);
    assert!(state["objectives"][0]["value"].is_null());
    let id = state["objectives"][0]["id"].clone();
    let record = |rev: Value, value| json!({"op":"record","id":plan,"revision":rev,"objective":id,"date":"2032-03-05","amount":value,"reason":"Ручной факт"});
    change(&mut db, record(state["revision"].clone(), 5), fifth).unwrap();
    let updated = marathon(&db, &plan, fifth);
    change(&mut db, record(updated["revision"].clone(), 7), fifth).unwrap();
    assert_eq!(
        marathon(&db, &plan, fifth)["objectives"][0]["value"],
        json!(7.)
    );
    assert!(transition(&mut db, &plan, "finish", None, fifth).is_err());
    transition(&mut db, &plan, "finish", None, now()).unwrap();
    transition(
        &mut db,
        &overlap,
        "end_early",
        Some("Подтверждённое завершение"),
        now(),
    )
    .unwrap();
    drop(db);
    let db = open_database(&file).unwrap();
    assert_eq!(marathon(&db, &plan, now())["state"], "completed");
    assert_eq!(marathon(&db, &plan, now())["counted_until"], "2032-03-07");
    assert_eq!(marathon(&db, &overlap, now())["state"], "ended_early");
}

#[test]
fn overlapping_marathons_share_facts_without_multiplying_general_totals() {
    let mut db = database();
    let objectives = json!([
        {"title":"Занятия","metric":"learning_seconds","target":600,"unit":"с"},
        {"title":"Повторения","metric":"goal_count","goal_id":"reps","target":10,"unit":"раз"}
    ]);
    db.execute(
        "INSERT INTO goal_definitions(id,title,kind,unit,target,required)
        VALUES('reps','Тестовая цель','quantity','раз',10,0)",
        [],
    )
    .unwrap();
    let mut first = draft("Первый", "2032-03-01", "2032-03-07", objectives.clone());
    first["target"] = json!(75);
    let first = save(&mut db, first, at(2032, 3, 1));
    let second = save(
        &mut db,
        draft("Второй", "2032-03-02", "2032-03-08", objectives),
        at(2032, 3, 1),
    );
    for id in [&first, &second] {
        transition(&mut db, id, "start", None, at(2032, 3, 1)).unwrap();
    }
    let current = marathon(&db, &second, at(2032, 3, 1));
    let mut edit = draft(
        "Второй",
        "2032-03-02",
        "2032-03-09",
        json!([
            current["objectives"][0].clone(),
            current["objectives"][1].clone()
        ]),
    );
    for objective in edit["objectives"].as_array_mut().unwrap() {
        objective.as_object_mut().unwrap().remove("value");
    }
    change(&mut db,json!({"op":"save","id":second,"revision":current["revision"],"draft":edit,"reason":"Уточнение дат"}),at(2032,3,1)).unwrap();
    closed(&db, "2032-03-03", 5, 4, Some(90.));
    db.execute_batch("INSERT INTO goals(id,day,definition_id,kind,target_count,load_json)
        VALUES('fact','2032-03-03','reps','quantity',10,'{}');
        INSERT INTO goal_entries(id,goal_id,slot,amount,at,source) VALUES('reps-entry','fact',0,8,100,'user');
        INSERT INTO time_sessions(id,day,kind,task_id,started_at,ended_at,source)
        VALUES('session','2032-03-03','learning','2032-03-03-0',100,700,'user');").unwrap();
    let assert_facts = |db: &Connection, tasks: u64, reps: f64, seconds: i64| {
        let report = result(db, json!({"kind":"all"}), now());
        assert_eq!(report["totals"]["done"], tasks);
        assert_eq!(report["habits"][0]["amount"], json!(reps));
        let categories = report["categories"].as_array().unwrap();
        assert_eq!(
            categories
                .iter()
                .find(|row| row["name"] == "Обучение")
                .unwrap()["actual"],
            seconds
        );
        for id in [&first, &second] {
            let view = marathon(db, id, now());
            assert_eq!(view["stats"]["done"], tasks);
            assert_eq!(
                view["objectives"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|row| row["metric"] == "learning_seconds")
                    .unwrap()["value"]
                    .as_f64(),
                Some(seconds as f64)
            );
            assert_eq!(
                view["objectives"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|row| row["metric"] == "goal_count")
                    .unwrap()["value"]
                    .as_f64(),
                Some(reps)
            );
        }
    };
    assert_facts(&db, 4, 8., 600);
    assert_eq!(marathon(&db, &first, now())["stats"]["successful"], 1);
    assert_eq!(marathon(&db, &second, now())["stats"]["successful"], 0);
    history_action(
        &mut db,
        json!({"op":"correct_task","date":"2032-03-03","id":"2032-03-03-4","revision":1,
        "facts":{"status":"done","reason":"Уточнение","comment":""}}),
        now(),
    );
    db.execute_batch(
        "UPDATE goal_entries SET amount=10 WHERE id='reps-entry';
        UPDATE time_sessions SET ended_at=900 WHERE id='session';",
    )
    .unwrap();
    assert_facts(&db, 5, 10., 800);
    assert_eq!(marathon(&db, &second, now())["stats"]["successful"], 1);
}

#[test]
fn active_edits_require_reason_and_archive_keeps_plan_and_audit() {
    let mut db = database();
    let id = save(
        &mut db,
        draft("Черновик", "2032-03-01", "2032-03-09", json!([])),
        now(),
    );
    let before = marathon(&db, &id, now());
    change(
        &mut db,
        json!({"op":"save","id":id,"revision":before["revision"],
        "draft":draft("Редакция","2032-03-01","2032-03-09",json!([]))}),
        now(),
    )
    .unwrap();
    transition(&mut db, &id, "start", None, now()).unwrap();
    let active = marathon(&db, &id, now());
    let mut update = json!({"op":"save","id":id,"revision":active["revision"],
        "draft":draft("Новая редакция","2032-03-01","2032-03-09",json!([]))});
    assert!(change(&mut db, update.clone(), now()).is_err());
    update["reason"] = json!("Уточнение названия");
    change(&mut db, update, now()).unwrap();
    assert_eq!(
        marathon(&db, &id, now())["log"][0]["reason"],
        "Уточнение названия"
    );
    transition(&mut db, &id, "cancel", Some("Отмена плана"), now()).unwrap();
    let archive = marathon(&db, &id, now());
    assert!(change(
        &mut db,
        json!({"op":"save","id":id,"revision":archive["revision"],
        "draft":draft("Попытка правки","2032-03-02","2032-03-09",json!([]))}),
        now()
    )
    .is_err());
    assert_eq!(archive["title"], "Новая редакция");
    assert_eq!(archive["state"], "cancelled");
}

#[test]
fn achievements_are_revoked_and_restored_without_duplicate_awards() {
    let mut db = database();
    for day in 1..=3 {
        closed(&db, &format!("2032-03-0{day}"), 1, 1, Some(90.));
    }
    let badges =
        |db: &mut Connection, time| string_value(analytics::achievements(db, UTC, time).unwrap());
    let earned = badges(&mut db, now());
    assert_eq!(earned[2]["key"], "streak-3");
    assert_eq!(earned[2]["active"], true);
    history_action(
        &mut db,
        json!({"op":"correct_task","date":"2032-03-02","id":"2032-03-02-0","revision":1,
        "facts":{"status":"missed","reason":"Коррекция","comment":"","outcome_reason":"Проверка"}}),
        now() + 10,
    );
    assert_eq!(badges(&mut db, now() + 10)[2]["active"], false);
    history_action(
        &mut db,
        json!({"op":"correct_task","date":"2032-03-02","id":"2032-03-02-0","revision":2,
        "facts":{"status":"done","reason":"Уточнение","comment":""}}),
        now() + 20,
    );
    let restored = badges(&mut db, now() + 20);
    assert_eq!(restored[2]["active"], true);
    assert_eq!(restored[2]["earned_at"], earned[2]["earned_at"]);
    assert_eq!(
        db.query_row(
            "SELECT count(*) FROM achievements WHERE kind='streak-3'",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        1
    );
}

#[test]
fn portable_marathon_goals_roundtrip_without_history() {
    let mut db = database();
    let package = json!({"format":"life-control-template","version":3,"name":"Обмен","rules":{"on_time":100,"late":80,"missed":0,"grace_minutes":30},
       "schedules":[],"goals":[{"id":"steps","title":"Проверочная цель","kind":"duration","target":60,"required":false}],
       "marathons":[{"title":"Проверочный марафон","starts_on":"2032-03-01","ends_on":"2032-03-07","target":90,
         "description":"Описание","objectives":[{"title":"Часы","metric":"goal_seconds","goal_id":"steps","target":1200,"unit":"с"}]}]});
    let mut invalid = package.clone();
    invalid["marathons"][0]["objectives"][0]["goal_id"] = json!("missing");
    assert!(template::import(&mut db, &invalid.to_string(), "invalid").is_err());
    template::import(&mut db, &package.to_string(), "testing").unwrap();
    let exported = life_control_core::planner::export(&db, None).unwrap();
    let portable = template::parse(&exported).unwrap();
    assert_eq!(portable.version, 3);
    assert_eq!(
        portable.marathons[0].objectives[0].goal_id.as_deref(),
        Some(portable.goals[0].id.as_str())
    );
    assert_eq!(
        db.query_row("SELECT count(*) FROM days", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        0
    );
    let plans = string_value(marathons::plans(&db).unwrap());
    let view = marathon(&db, plans[0]["id"].as_str().unwrap(), now());
    assert_eq!(view["state"], "draft");
    assert!(view["objectives"][0]["value"].is_null());
}

#[test]
fn a_decade_of_history_returns_bounded_chart_points() {
    let mut db = database();
    let tx = db.transaction().unwrap();
    let start = NaiveDate::from_ymd_opt(2020, 1, 1).unwrap();
    for index in 0..3650 {
        closed(
            &tx,
            &(start + Days::new(index)).to_string(),
            1,
            1,
            Some(90.),
        );
    }
    tx.commit().unwrap();
    let view = result(&db, json!({"kind":"all"}), now());
    assert_eq!(view["totals"]["closed"], 3650);
    assert_eq!(view["totals"]["average"], json!(100.));
    assert!(view["trend"].as_array().unwrap().len() <= 96);
    assert!(view["heatmap"].as_array().unwrap().len() <= 31);
}
