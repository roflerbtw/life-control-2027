use chrono::{TimeZone, Utc};
use life_control_core::{
    integrations::{self, Action, Kind, PersonalReminder, Settings},
    migrate,
};
use rusqlite::{params, Connection};

fn at(day: u32, hour: u32, minute: u32) -> i64 {
    Utc.with_ymd_and_hms(2032, 3, day, hour, minute, 0)
        .unwrap()
        .timestamp()
}

fn db() -> Connection {
    let mut db = Connection::open_in_memory().unwrap();
    migrate(&mut db).unwrap();
    db
}

fn personal(db: &Connection, title: &str, minute: u16, important: bool) {
    integrations::save_personal(
        db,
        PersonalReminder {
            id: None,
            title: title.into(),
            date: "2032-03-07".into(),
            minute,
            weekdays: 0,
            important,
            enabled: true,
        },
    )
    .unwrap();
}

#[test]
fn quiet_intervals_cross_midnight_and_important_notifications_are_silent() {
    let mut db = db();
    let settings = Settings {
        notifications: true,
        quiet_hours: Some((22 * 60, 7 * 60)),
        ..Settings::default()
    };
    assert!(settings.quiet_at(22 * 60));
    assert!(settings.quiet_at(6 * 60 + 59));
    assert!(!settings.quiet_at(7 * 60));
    integrations::write_settings(&db, &settings).unwrap();
    personal(&db, "Важное", 23 * 60, true);
    personal(&db, "Обычное", 23 * 60, false);
    let sent = integrations::claim_due(&mut db, "UTC", at(7, 23, 0)).unwrap();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].title, "Важное");
    assert!(!sent[0].sound);
    assert!(integrations::claim_due(&mut db, "UTC", at(7, 23, 0) + 10)
        .unwrap()
        .is_empty());
}

#[test]
fn duplicate_polls_and_snooze_actions_cannot_replay_a_delivery() {
    let mut db = db();
    integrations::write_settings(
        &db,
        &Settings {
            notifications: true,
            snooze_minutes: 7,
            ..Settings::default()
        },
    )
    .unwrap();
    personal(&db, "Тест", 10 * 60, false);
    let now = at(7, 10, 0);
    let delivery = integrations::claim_due(&mut db, "UTC", now)
        .unwrap()
        .remove(0);
    assert_eq!(delivery.kind, Kind::Custom);
    assert!(delivery.sound);
    integrations::finish_delivery(&db, &delivery.token, true).unwrap();
    assert!(integrations::claim_due(&mut db, "UTC", now + 20)
        .unwrap()
        .is_empty());
    assert!(
        integrations::interact(&mut db, &delivery.token, Action::Done, now + 25)
            .unwrap()
            .is_none()
    );
    assert!(
        integrations::interact(&mut db, &delivery.token, Action::Snooze, now + 25)
            .unwrap()
            .is_some()
    );
    assert!(
        integrations::interact(&mut db, &delivery.token, Action::Snooze, now + 26)
            .unwrap()
            .is_none()
    );
    assert!(integrations::claim_due(&mut db, "UTC", now + 7 * 60)
        .unwrap()
        .is_empty());
    let followup = integrations::claim_due(&mut db, "UTC", now + 7 * 60 + 25).unwrap();
    assert_eq!(followup.len(), 1);
    assert_ne!(followup[0].token, delivery.token);
}

#[test]
fn wake_skips_stale_events_and_game_does_not_accumulate_a_backlog() {
    let mut db = db();
    for n in 0..10 {
        personal(&db, &format!("Запись {n}"), 9 * 60, false);
    }
    personal(&db, "Следующая", 11 * 60, false);
    let mut settings = Settings {
        notifications: true,
        game: true,
        ..Settings::default()
    };
    integrations::write_settings(&db, &settings).unwrap();
    assert!(integrations::claim_due(&mut db, "UTC", at(7, 10, 30))
        .unwrap()
        .is_empty());
    assert!(integrations::claim_due(&mut db, "UTC", at(7, 11, 0))
        .unwrap()
        .is_empty());
    settings.game = false;
    integrations::write_settings(&db, &settings).unwrap();
    assert!(integrations::claim_due(&mut db, "UTC", at(7, 11, 0) + 10)
        .unwrap()
        .is_empty());
    for n in 0..10 {
        personal(&db, &format!("Одновременно {n}"), 12 * 60, n == 9);
    }
    let batch = integrations::claim_due(&mut db, "UTC", at(7, 12, 0)).unwrap();
    assert_eq!(batch.len(), 3);
    assert_eq!(batch[0].title, "Одновременно 9");
    assert!(integrations::claim_due(&mut db, "UTC", at(7, 12, 0) + 30)
        .unwrap()
        .is_empty());
}

#[test]
fn task_actions_require_a_valid_notification_and_leave_its_status_untouched() {
    let mut db = db();
    let default = integrations::settings(&db).unwrap();
    assert!(!default.notifications && !default.autostart);
    let start = at(7, 10, 5);
    db.execute(
        "INSERT INTO days(date,timezone) VALUES('2032-03-07','UTC')",
        [],
    )
    .unwrap();
    db.execute("INSERT INTO tasks(id,day,title,required,planned_start,planned_end) VALUES('task','2032-03-07','Задача',1,?1,?2)",params![start,start+600]).unwrap();
    integrations::write_settings(
        &db,
        &Settings {
            notifications: true,
            ..default
        },
    )
    .unwrap();
    assert_eq!(
        integrations::claim_due(&mut db, "UTC", start - 300).unwrap()[0].kind,
        Kind::Approach
    );
    let start_item = integrations::claim_due(&mut db, "UTC", start)
        .unwrap()
        .remove(0);
    assert_eq!(start_item.kind, Kind::Start);
    assert!(
        integrations::interact(&mut db, "unrecognised", Action::Done, start)
            .unwrap()
            .is_none()
    );
    let opened = integrations::interact(&mut db, &start_item.token, Action::Done, start)
        .unwrap()
        .unwrap();
    assert_eq!(opened.1.as_deref(), Some("task"));
    let status: String = db
        .query_row("SELECT status FROM tasks WHERE id='task'", [], |r| r.get(0))
        .unwrap();
    assert_eq!(status, "pending");
    assert_eq!(
        integrations::claim_due(&mut db, "UTC", start + 600).unwrap()[0].kind,
        Kind::End
    );
    assert_eq!(
        integrations::claim_due(&mut db, "UTC", start + 660).unwrap()[0].kind,
        Kind::Overdue
    );
    assert!(life_control_core::check_integrity(&db).unwrap());
}

#[test]
fn long_reminder_repeats_work_and_completed_tasks_cancel_snoozes() {
    let mut db = db();
    let start = at(7, 8, 0);
    db.execute(
        "INSERT INTO days(date,timezone) VALUES('2032-03-07','UTC')",
        [],
    )
    .unwrap();
    db.execute("INSERT INTO tasks(id,day,title,required,planned_start,planned_end) VALUES('task','2032-03-07','Задача',1,?1,?2)",params![start,start+60]).unwrap();
    integrations::write_settings(
        &db,
        &Settings {
            notifications: true,
            repeat_minutes: 240,
            snooze_minutes: 5,
            ..Settings::default()
        },
    )
    .unwrap();
    let first = integrations::claim_due(&mut db, "UTC", start + 120)
        .unwrap()
        .remove(0);
    assert_eq!(first.kind, Kind::Overdue);
    let later = start + 120 + 240 * 60;
    let repeated = integrations::claim_due(&mut db, "UTC", later)
        .unwrap()
        .remove(0);
    assert_eq!(repeated.kind, Kind::Overdue);
    assert!(
        integrations::interact(&mut db, &repeated.token, Action::Snooze, later)
            .unwrap()
            .is_some()
    );
    db.execute(
        "UPDATE tasks SET status='done',marked_at=?1,source='user' WHERE id='task'",
        [later + 1],
    )
    .unwrap();
    assert!(integrations::claim_due(&mut db, "UTC", later + 300)
        .unwrap()
        .is_empty());
}
