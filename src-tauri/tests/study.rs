use chrono::{TimeZone, Utc};
use life_control_core::{
    migrate, open_database,
    planner::{analytics, current_day, marathons, study},
};
use rusqlite::{params, Connection};
use serde::Serialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

const ZONE: &str = "UTC";
const DAY: &str = "2032-03-07";

fn time(day: u32, hour: u32, minute: u32, second: u32) -> i64 {
    Utc.with_ymd_and_hms(2032, 3, day, hour, minute, second)
        .unwrap()
        .timestamp()
}

fn memory() -> Connection {
    let mut db = Connection::open_in_memory().unwrap();
    migrate(&mut db).unwrap();
    db
}

fn json_value(value: impl Serialize) -> Value {
    serde_json::to_value(value).unwrap()
}

fn change(db: &mut Connection, command: Value, sample: study::Sample<'_>) -> Result<Value, String> {
    study::change(db, serde_json::from_value(command).unwrap(), ZONE, &sample).map(json_value)
}

fn sample(wall: i64, tick: i64) -> study::Sample<'static> {
    study::Sample {
        process: "first",
        wall,
        tick,
    }
}

fn save_direction(db: &mut Connection) -> Value {
    change(db,json!({"op":"save_direction","draft":{
        "title":"Основы геологии","description":"Разбор пород","color":"#8663DA","icon":"light",
        "starts_on":DAY,"target_seconds":3600,"topics":"Минералы","notes":"Повторить термины","status":"active"
    }}),sample(time(7,12,0,0),0)).unwrap()["id"].clone()
}

fn save_book(db: &mut Connection, pages: Option<u32>) -> Value {
    change(
        db,
        json!({"op":"save_book","remove_cover":false,"draft":{
            "title":"Условная энциклопедия","author":null,"genre":"Справочник","description":"",
            "pages":pages,"notes":"","status":"planned"
        }}),
        sample(time(7, 12, 0, 0), 0),
    )
    .unwrap()["id"]
        .clone()
}

fn details(seconds: Option<i64>, pages: Option<(u32, u32)>) -> Value {
    json!({"seconds":seconds,"topic":null,"notes":"Проверочная запись","page_from":pages.map(|p|p.0),"page_to":pages.map(|p|p.1)})
}

fn definitions(db: &Connection) -> Value {
    json_value(study::catalog(db).unwrap())
}
fn stats(db: &Connection, from: &str, to: &str) -> Value {
    json_value(
        analytics::report(
            db,
            analytics::Period::Custom {
                from: from.into(),
                to: to.into(),
            },
            ZONE,
            time(8, 20, 0, 0),
        )
        .unwrap(),
    )
}
fn history(db: &Connection, subject: &Value, offset: u64) -> Value {
    json_value(
        study::history(
            db,
            &serde_json::from_value(subject.clone()).unwrap(),
            offset,
        )
        .unwrap(),
    )
}

#[test]
fn clock_checkpoint_recovers_after_restart_and_splits_midnight_without_paused_time() {
    let temp = tempfile::tempdir().unwrap();
    let file = temp.path().join("study.sqlite3");
    let mut db = open_database(&file).unwrap();
    let direction = save_direction(&mut db);
    let subject = json!({"kind":"learning","id":direction});
    let started = time(6, 23, 59, 50);
    let start = json!({"op":"start","subject":subject,"planned_seconds":3600});
    let key = change(&mut db, start.clone(), sample(started, 0)).unwrap()["id"].clone();
    assert!(change(&mut db, start, sample(started + 1, 1))
        .unwrap_err()
        .contains("дважды"));
    study::checkpoint(&mut db, &sample(started + 15, 15)).unwrap();
    let paused = change(
        &mut db,
        json!({"op":"control","id":key,"action":"pause"}),
        sample(started + 20, 20),
    )
    .unwrap();
    assert_eq!(paused["timer"]["seconds"], 20);
    change(
        &mut db,
        json!({"op":"control","id":key,"action":"resume"}),
        sample(started + 600, 600),
    )
    .unwrap();
    study::checkpoint(&mut db, &sample(started + 615, 615)).unwrap();
    drop(db);
    let mut db = open_database(&file).unwrap();
    let recovery = study::Sample {
        process: "reopened",
        wall: started + 3600,
        tick: 0,
    };
    let saved = json_value(study::current_timer(&db, &recovery).unwrap());
    assert_eq!(saved["state"], "recovery");
    assert_eq!(saved["seconds"], 35);
    let finish = json!({"op":"finish","id":key,"details":{"topic":"Кристаллы","notes":"Итог"}});
    change(&mut db, finish.clone(), recovery).unwrap();
    assert!(change(&mut db, finish, recovery).is_err());
    assert!(study::current_timer(&db, &recovery).unwrap().is_none());
    assert_eq!(
        stats(&db, "2032-03-06", "2032-03-06")["study"]["learning"],
        10
    );
    assert_eq!(stats(&db, DAY, DAY)["study"]["learning"], 25);
    let before = history(&db, &subject, 0);
    assert_eq!(before["entries"][0]["planned_seconds"], 3600);
    assert_eq!(before["entries"][0]["seconds"], 35);
    assert_eq!(before["entries"][0]["topic"], "Кристаллы");
    change(&mut db,json!({"op":"correct","id":key,"revision":1,"reason":"Уточнение","details":details(Some(28),None)}),recovery).unwrap();
    assert_eq!(stats(&db, DAY, DAY)["study"]["learning"], 18);
    assert!(change(&mut db,json!({"op":"correct","id":key,"revision":1,"reason":"Повтор","details":details(Some(28),None)}),recovery).is_err());
    assert!(life_control_core::check_integrity(&db).unwrap());
}

#[test]
fn concentration_excludes_rest_and_suspends_on_wall_changes_or_long_gaps() {
    let mut db = memory();
    let direction = save_direction(&mut db);
    let at = time(7, 12, 0, 0);
    let configuration = json!({"op":"start","subject":{"kind":"learning","id":direction},"focus":{"work_seconds":60,"rest_seconds":60}});
    let key = change(&mut db, configuration.clone(), sample(at, 0)).unwrap()["id"].clone();
    for delta in [15, 30, 45, 60] {
        study::checkpoint(&mut db, &sample(at + delta, delta)).unwrap();
    }
    let read = |db: &Connection, s| json_value(study::current_timer(db, &s).unwrap());
    assert_eq!(read(&db, sample(at + 60, 60))["state"], "paused");
    change(
        &mut db,
        json!({"op":"control","id":key,"action":"rest"}),
        sample(at + 61, 61),
    )
    .unwrap();
    for delta in [76, 91, 106, 121] {
        study::checkpoint(&mut db, &sample(at + delta, delta)).unwrap();
    }
    assert_eq!(read(&db, sample(at + 121, 121))["seconds"], 60);
    change(
        &mut db,
        json!({"op":"control","id":key,"action":"work"}),
        sample(at + 122, 122),
    )
    .unwrap();
    study::checkpoint(&mut db, &sample(at + 138, 138)).unwrap();
    study::checkpoint(&mut db, &sample(at + 500, 153)).unwrap();
    assert_eq!(read(&db, sample(at + 510, 163))["state"], "recovery");
    assert_eq!(read(&db, sample(at + 510, 163))["seconds"], 76);
    change(
        &mut db,
        json!({"op":"control","id":key,"action":"resume"}),
        sample(at + 510, 163),
    )
    .unwrap();
    study::checkpoint(&mut db, &sample(at + 570, 223)).unwrap();
    assert_eq!(read(&db, sample(at + 570, 223))["state"], "recovery");
    change(
        &mut db,
        json!({"op":"control","id":key,"action":"cancel"}),
        sample(at + 570, 223),
    )
    .unwrap();
    assert!(stats(&db, DAY, DAY)["study"]["learning"].is_null());
    assert!(study::current_timer(&db, &sample(at + 571, 224))
        .unwrap()
        .is_none());
}

#[test]
fn reading_corrections_and_rereading_preserve_previous_runs_and_unknown_values() {
    let mut db = memory();
    let book = save_book(&mut db, None);
    let subject = json!({"kind":"reading","id":book});
    let now = sample(time(7, 16, 0, 0), 0);
    assert!(definitions(&db)["books"][0]["current_page"].is_null());
    assert!(definitions(&db)["books"][0]["pages"].is_null());
    let write = |db: &mut Connection, start, secs, pages| {
        change(
            db,
            json!({"op":"log","subject":subject,"date":DAY,
        "start":start,"details":details(secs,pages)}),
            now,
        )
    };
    let recorded = write(&mut db, "13:00", Some(240), Some((0, 20))).unwrap()["id"].clone();
    assert_eq!(definitions(&db)["books"][0]["current_page"], 20);
    assert!(write(&mut db, "13:03", Some(120), Some((20, 30)))
        .unwrap_err()
        .contains("двойного"));
    assert!(write(&mut db, "14:00", Some(120), Some((30, 20))).is_err());
    change(
        &mut db,
        json!({"op":"correct","id":recorded,"revision":1,"reason":"Уточнение",
        "details":details(Some(180),Some((0,18)))}),
        now,
    )
    .unwrap();
    assert_eq!(definitions(&db)["books"][0]["current_page"], 18);
    let badge = |db: &mut Connection| {
        json_value(analytics::achievements(db, ZONE, now.wall).unwrap())
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["key"] == "first-reading-pages")
            .unwrap()
            .clone()
    };
    let earned = badge(&mut db);
    assert_eq!(earned["active"], true);
    change(
        &mut db,
        json!({"op":"correct","id":recorded,"revision":2,"reason":"Уточнение страниц",
        "details":details(Some(180),None)}),
        now,
    )
    .unwrap();
    assert!(definitions(&db)["books"][0]["current_page"].is_null());
    assert_eq!(badge(&mut db)["active"], false);
    change(
        &mut db,
        json!({"op":"correct","id":recorded,"revision":3,"reason":"Сверка страниц",
        "details":details(Some(180),Some((0,18)))}),
        now,
    )
    .unwrap();
    let restored = badge(&mut db);
    assert_eq!(restored["active"], true);
    assert_eq!(restored["earned_at"], earned["earned_at"]);
    change(&mut db,json!({"op":"save_book","id":book,"remove_cover":false,"draft":{
        "title":"Условная энциклопедия","pages":100,"current_page":18,"genre":"Справочник","description":"",
        "rating":4,"notes":"","status":"finished","finished_on":DAY
    }}),now).unwrap();
    assert!(write(&mut db, "14:00", Some(120), Some((99, 101))).is_err());
    assert_eq!(stats(&db, DAY, DAY)["study"]["finished_books"], 1);
    change(&mut db, json!({"op":"reread","id":book}), now).unwrap();
    assert!(definitions(&db)["books"][0]["current_page"].is_null());
    write(&mut db, "14:00", None, Some((0, 5))).unwrap();
    assert_eq!(definitions(&db)["books"][0]["current_page"], 5);
    assert_eq!(definitions(&db)["books"][0]["seconds"], 180);
    let view = history(&db, &subject, 0);
    assert_eq!(view["runs"].as_array().unwrap().len(), 2);
    assert_ne!(view["entries"][0]["run"], view["entries"][1]["run"]);
    assert!(view["entries"][0]["seconds"].is_null());
    assert_eq!(stats(&db, DAY, DAY)["study"]["pages"], 23);
    assert_eq!(stats(&db, DAY, DAY)["study"]["reading"], 180);
    assert!(change(&mut db, json!({"op":"delete","subject":subject}), now).is_err());
    change(
        &mut db,
        json!({"op":"archive","subject":subject,"archived":true}),
        now,
    )
    .unwrap();
    assert_eq!(
        history(&db, &subject, 0)["entries"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
}

#[test]
fn one_confirmed_session_drives_the_task_goal_report_and_every_matching_marathon() {
    let mut db = memory();
    let direction = save_direction(&mut db);
    let subject = json!({"kind":"learning","id":direction});
    let now = sample(time(7, 17, 0, 0), 0);
    let plan_start = time(7, 9, 30, 0);
    db.execute_batch("INSERT INTO days(date,timezone) VALUES('2032-03-07','UTC');
        INSERT INTO goal_definitions(id,title,kind,target,required) VALUES('study-goal','Время занятий','duration',10,1);").unwrap();
    db.execute("INSERT INTO tasks(id,day,title,category_name,required,planned_start,planned_end,actual_seconds,source)
        VALUES('study-task',?1,'Занятие','Обучение',1,?2,?3,900,'user')",params![DAY,plan_start,plan_start+3600]).unwrap();
    db.execute_batch("INSERT INTO goals(id,day,task_id,definition_id,kind,target_seconds,load_json)
        VALUES('goal', '2032-03-07','study-task','study-goal','duration',600,'{}');
        INSERT INTO goal_entries(id,goal_id,slot,seconds,at,source) VALUES('previous','goal',0,900,100,'user');").unwrap();
    change(
        &mut db,
        json!({"op":"link","task_id":"study-task","subject":subject}),
        now,
    )
    .unwrap();
    assert_eq!(
        json_value(study::schedule_link(&db, "study-task", false).unwrap())["subject"],
        subject
    );
    let record = change(
        &mut db,
        json!({"op":"log","subject":subject,"date":DAY,"start":"09:30","task_id":"study-task",
        "details":details(Some(720),None)}),
        now,
    )
    .unwrap()["id"]
        .clone();
    let day = json_value(current_day(&mut db, ZONE, now.wall).unwrap());
    assert_eq!(day["tasks"][0]["status"], "pending");
    assert_eq!(day["tasks"][0]["study_seconds"], 720);
    assert_eq!(day["goals"][0]["progress"][0], 720.);
    assert_eq!(
        history(&db, &subject, 0)["entries"][0]["planned_seconds"],
        3600
    );
    life_control_core::planner::change(
        &mut db,
        serde_json::from_value(
            json!({"op":"day","action":{"action":"confirm_study_goal","id":"goal"}}),
        )
        .unwrap(),
        ZONE,
        now.wall,
    )
    .unwrap();
    let mut plans = vec![];
    for title in ["План A", "План B"] {
        let marathon_command = |db: &mut Connection, cmd| {
            marathons::change(db, serde_json::from_value(cmd).unwrap(), ZONE, now.wall).unwrap()
        };
        let plan = marathon_command(
            &mut db,
            json!({"op":"save","draft":{"title":title,"description":"","starts_on":DAY,
            "ends_on":"2032-03-08","target":90,"objectives":[
                {"title":"Обучение","metric":"learning_seconds","target":600,"unit":"с"},
                {"title":"Привычка","metric":"goal_seconds","goal_id":"study-goal","target":600,"unit":"с"}
            ]}}),
        );
        marathon_command(
            &mut db,
            json!({"op":"transition","id":plan,"revision":1,"action":"start"}),
        );
        plans.push(plan);
    }
    let assert_totals = |db: &Connection, seconds: i64| {
        let data = stats(db, DAY, DAY);
        assert_eq!(data["study"]["learning"], seconds);
        assert_eq!(data["categories"][0]["actual"], seconds);
        assert_eq!(data["habits"][0]["amount"].as_f64(), Some(seconds as f64));
        for id in &plans {
            let view = json_value(marathons::view(db, id, ZONE, now.wall).unwrap());
            assert!(view["objectives"]
                .as_array()
                .unwrap()
                .iter()
                .all(|item| item["value"].as_f64() == Some(seconds as f64)));
        }
    };
    assert_totals(&db, 720);
    change(
        &mut db,
        json!({"op":"correct","id":record,"revision":1,"reason":"Убрана пауза",
        "details":details(Some(650),None)}),
        now,
    )
    .unwrap();
    assert_totals(&db, 650);
    let count: i64 = db
        .query_row("SELECT count(*) FROM goal_entries", [], |row| row.get(0))
        .unwrap();
    assert_eq!(count, 1);
}

#[test]
fn library_history_pages_large_sets_and_keeps_db_integrity() {
    let mut db = memory();
    let direction = save_direction(&mut db);
    let book = save_book(&mut db, Some(20000));
    let run: String = db
        .query_row("SELECT id FROM study_readings", [], |r| r.get(0))
        .unwrap();
    let tx = db.transaction().unwrap();
    tx.execute("INSERT INTO days(date,timezone) VALUES(?1,'UTC')", [DAY])
        .unwrap();
    tx.execute(
        "WITH RECURSIVE n(i) AS (VALUES(0) UNION ALL SELECT i+1 FROM n WHERE i<3999)
        INSERT INTO time_sessions(id,day,kind,started_at,ended_at,source,topic,direction_id)
        SELECT 'study-'||i,?1,'learning',i*120,i*120+90,'user','Образец',?2 FROM n",
        params![DAY, direction.as_str().unwrap()],
    )
    .unwrap();
    tx.execute(
        "WITH RECURSIVE n(i) AS (VALUES(0) UNION ALL SELECT i+1 FROM n WHERE i<1999)
        INSERT INTO reading_entries(id,book_id,day,page_from,page_to,seconds,source,run_id)
        SELECT 'study-read-'||i,?2,?1,i,i+1,60,'user',?3 FROM n",
        params![DAY, book.as_str().unwrap(), run],
    )
    .unwrap();
    tx.commit().unwrap();
    let learning = json!({"kind":"learning","id":direction});
    let reading = json!({"kind":"reading","id":book});
    assert_eq!(
        history(&db, &learning, 0)["entries"]
            .as_array()
            .unwrap()
            .len(),
        40
    );
    assert_eq!(history(&db, &reading, 1960)["more"], false);
    let report = stats(&db, DAY, DAY);
    assert_eq!(report["study"]["learning"], 360000);
    assert_eq!(report["study"]["reading"], 120000);
    assert_eq!(report["study"]["lessons"], 4000);
    assert_eq!(report["study"]["pages"], 2000);
    assert!(life_control_core::check_integrity(&db).unwrap());
}

#[test]
fn upgrades_v6_without_losing_existing_pages_or_inventing_book_dates() {
    let temp = tempfile::tempdir().unwrap();
    let file = temp.path().join("v6.sqlite3");
    let mut db = Connection::open(&file).unwrap();
    {
        let tx = db.transaction().unwrap();
        tx.execute_batch("CREATE TABLE migration_checksums(version INTEGER PRIMARY KEY, sha256 TEXT NOT NULL) STRICT;").unwrap();
        for (i, migration) in life_control_core::MIGRATIONS.iter().take(6).enumerate() {
            tx.execute_batch(migration).unwrap();
            tx.execute(
                "INSERT INTO migration_checksums VALUES(?1,?2)",
                params![i + 1, format!("{:x}", Sha256::digest(migration.as_bytes()))],
            )
            .unwrap();
        }
        tx.execute_batch("INSERT INTO days(date,timezone) VALUES('2032-03-07','UTC');
          INSERT INTO books(id,title,current_page,status) VALUES('from-v6','Проверочная книга',11,'finished');
          INSERT INTO time_sessions(id,day,kind,started_at,ended_at,source) VALUES('old','2032-03-07','reading',100,400,'user');
          INSERT INTO session_segments(id,session_id,started_at,ended_at) VALUES('old-segment','old',120,180);
          INSERT INTO reading_entries(id,book_id,session_id,day,page_from,page_to,seconds,source)
          VALUES('old-entry','from-v6','old','2032-03-07',0,11,300,'user');").unwrap();
        tx.commit().unwrap();
    }
    drop(db);
    let mut upgraded = open_database(&file).unwrap();
    let catalog = definitions(&upgraded);
    assert_eq!(catalog["books"][0]["current_page"], 11);
    assert_eq!(catalog["books"][0]["seconds"], 60);
    assert!(catalog["books"][0]["starts_on"].is_null());
    assert!(catalog["books"][0]["finished_on"].is_null());
    let subject = json!({"kind":"reading","id":"from-v6"});
    let preserved = history(&upgraded, &subject, 0);
    assert_eq!(preserved["entries"][0]["seconds"], 60);
    assert_eq!(preserved["entries"][0]["page_to"], 11);
    change(&mut upgraded,json!({"op":"save_book","id":"from-v6","remove_cover":false,"draft":{
        "title":"Обновлённое название","current_page":11,"genre":"","description":"","notes":"","status":"finished"
    }}),sample(time(7,12,0,0),0)).unwrap();
    assert!(definitions(&upgraded)["books"][0]["finished_on"].is_null());
    assert_eq!(stats(&upgraded, DAY, DAY)["study"]["reading"], 60);
    assert_eq!(stats(&upgraded, DAY, DAY)["study"]["pages"], 11);
    assert!(life_control_core::check_integrity(&upgraded).unwrap());
    assert!(temp.path().read_dir().unwrap().flatten().any(|entry| entry
        .path()
        .extension()
        .is_some_and(|part| part == "backup")));
}
