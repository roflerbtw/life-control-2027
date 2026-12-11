use chrono::{TimeZone, Utc};
use life_control_core::{
    activity::{self, AppRule, Config, GameAlerts, Recorder, Sample},
    integrations::{self, Kind, PersonalReminder, Settings},
};
use rusqlite::{params, Connection};
use std::collections::BTreeSet;

const DAY: &str = "2032-03-07";

fn database() -> Connection {
    let mut db = Connection::open_in_memory().unwrap();
    life_control_core::migrate(&mut db).unwrap();
    db
}

fn tracking() -> Config {
    Config {
        enabled: true,
        idle_seconds: 15,
        auto_game: true,
        apps: vec![
            AppRule {
                executable: "Work.EXE".into(),
                category: "Работа".into(),
            },
            AppRule {
                executable: "Game.EXE".into(),
                category: "Игры".into(),
            },
        ],
        exclusions: vec!["INCOGNITO.EXE".into()],
        ..Config::default()
    }
    .validate()
    .unwrap()
}

fn epoch() -> i64 {
    Utc.with_ymd_and_hms(2032, 3, 7, 0, 0, 0)
        .unwrap()
        .timestamp_millis()
}

fn observe(
    recorder: &mut Recorder,
    config: &Config,
    tick: u64,
    idle: i64,
    foreground: Option<&str>,
) {
    recorder.observe(
        config,
        Sample {
            at_ms: epoch() + tick as i64,
            tick_ms: tick,
            idle_ms: idle,
            foreground: foreground.is_some(),
            executable: foreground.map(str::to_string),
        },
    );
}

#[test]
fn opt_in_is_off_and_only_basename_rules_are_saved() {
    let mut db = database();
    let default = activity::read_config(&db).unwrap();
    assert!(!default.enabled && !default.auto_game);
    let mut recorder = Recorder::default();
    observe(&mut recorder, &default, 0, 0, Some("work.exe"));
    observe(&mut recorder, &default, 1000, 0, Some("work.exe"));
    recorder.flush(&mut db).unwrap();
    assert_eq!(
        activity::report(&db, "UTC", DAY, DAY, None)
            .unwrap()
            .current
            .active_ms,
        0
    );
    let mut config = tracking();
    assert_eq!(config.games().collect::<Vec<_>>(), ["game.exe"]);
    config.exclusions.push("game.exe".into());
    assert!(config.games().next().is_none());
    activity::write_config(&db, &config).unwrap();
    assert!(activity::read_config(&db).unwrap().enabled);
    config.apps[0].executable = r"C:\folder\work.exe".into();
    assert!(config.validate().is_err());
}

#[test]
fn fast_switches_count_exclusive_time_and_idle_borders() {
    let mut db = database();
    let config = tracking();
    let mut recorder = Recorder::default();
    observe(&mut recorder, &config, 0, 0, Some("work.exe"));
    observe(&mut recorder, &config, 500, 300, Some("game.exe"));
    observe(&mut recorder, &config, 1000, 400, Some("work.exe"));
    observe(&mut recorder, &config, 2000, 400, Some("untracked.exe"));
    observe(&mut recorder, &config, 3000, 14_500, Some("untracked.exe"));
    observe(&mut recorder, &config, 4000, 15_500, Some("untracked.exe"));
    observe(&mut recorder, &config, 5000, 250, Some("game.exe"));
    observe(&mut recorder, &config, 6000, 1200, Some("game.exe"));
    observe(&mut recorder, &config, 7000, 1300, Some("incognito.exe"));
    observe(&mut recorder, &config, 8000, 1400, Some("incognito.exe"));
    recorder.flush(&mut db).unwrap();
    recorder.flush(&mut db).unwrap();
    let result = activity::report(&db, "UTC", DAY, DAY, None).unwrap();
    assert_eq!(result.current.active_ms, 4750);
    assert_eq!(result.current.idle_ms, 1250);
    assert_eq!(result.current.work_ms, 1500);
    assert_eq!(result.current.game_ms, 1750);
    let names = db.prepare("SELECT DISTINCT executable FROM activity_intervals WHERE executable IS NOT NULL ORDER BY executable").unwrap()
        .query_map([], |row| row.get::<_, String>(0)).unwrap().collect::<Result<Vec<_>, _>>().unwrap();
    assert_eq!(names, ["game.exe", "work.exe"]);
}

#[test]
fn gaps_and_rewinds_do_not_invent_or_duplicate_time() {
    let mut db = database();
    let config = tracking();
    let mut recorder = Recorder::default();
    for tick in [0, 1000, 90_000, 91_000] {
        observe(&mut recorder, &config, tick, 0, Some("work.exe"));
    }
    recorder.flush(&mut db).unwrap();
    recorder.reset();
    for tick in [89_500, 90_500, 91_500] {
        observe(&mut recorder, &config, tick, 0, Some("game.exe"));
    }
    recorder.flush(&mut db).unwrap();
    let result = activity::report(&db, "UTC", DAY, DAY, None).unwrap();
    assert_eq!(result.current.active_ms, 2500);
    assert_eq!(result.current.work_ms, 2000);
    assert_eq!(result.current.game_ms, 500);
}

#[test]
fn reporting_clips_calendar_days_and_pages_history() {
    let db = database();
    // DST starts in New York on 09.03.2025. Local midnight is 05:00 UTC.
    let midnight = Utc
        .with_ymd_and_hms(2025, 3, 9, 5, 0, 0)
        .unwrap()
        .timestamp_millis();
    db.execute(
        "INSERT INTO activity_intervals VALUES(?1,?2,'active','work.exe','Работа','work')",
        params![midnight - 10_000, midnight + 10_000],
    )
    .unwrap();
    for i in 1..=49 {
        let start = midnight + 10_000 + i * 2000;
        db.execute(
            "INSERT INTO activity_intervals VALUES(?1,?2,'idle',NULL,NULL,NULL)",
            params![start, start + 1000],
        )
        .unwrap();
    }
    let report =
        activity::report(&db, "America/New_York", "2025-03-09", "2025-03-09", None).unwrap();
    assert_eq!(report.current.active_ms, 10_000);
    assert_eq!(report.current.idle_ms, 49_000);
    assert_eq!(report.previous.active_ms, 10_000);
    let json = serde_json::to_value(report).unwrap();
    assert_eq!(json["segments"].as_array().unwrap().len(), 40);
    let next = json["next_before"].as_i64().unwrap();
    let second = serde_json::to_value(
        activity::report(
            &db,
            "America/New_York",
            "2025-03-09",
            "2025-03-09",
            Some(next),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(second["segments"].as_array().unwrap().len(), 10);
    assert!(second["next_before"].is_null());
    let year = serde_json::to_value(
        activity::report(&db, "UTC", "2025-01-01", "2025-12-31", None).unwrap(),
    )
    .unwrap();
    assert!(year["days"].as_array().unwrap().len() <= 90);
    assert_eq!(year["current"]["active_ms"], 20_000);
    assert!(activity::report(&db, "UTC", "2025-12-31", "2025-01-01", None).is_err());
}

#[test]
fn deletion_keeps_schedule_and_config() {
    let mut db = database();
    let cfg = tracking();
    activity::write_config(&db, &cfg).unwrap();
    db.execute("INSERT INTO days(date,timezone) VALUES(?1,'UTC')", [DAY])
        .unwrap();
    db.execute(
        "INSERT INTO tasks(id,day,title,required) VALUES('sample',?1,'Проверка',1)",
        [DAY],
    )
    .unwrap();
    let mut recorder = Recorder::default();
    observe(&mut recorder, &cfg, 0, 0, Some("work.exe"));
    observe(&mut recorder, &cfg, 1000, 0, Some("work.exe"));
    recorder.flush(&mut db).unwrap();
    activity::delete_history(&db).unwrap();
    assert_eq!(
        activity::report(&db, "UTC", DAY, DAY, None)
            .unwrap()
            .current
            .active_ms,
        0
    );
    assert_eq!(
        db.query_row("SELECT status FROM tasks", [], |row| row
            .get::<_, String>(0))
            .unwrap(),
        "pending"
    );
    assert!(activity::read_config(&db).unwrap().enabled);
}

#[test]
fn automatic_game_allows_only_selected_silent_notifications() {
    let mut db = database();
    integrations::write_settings(
        &db,
        &Settings {
            notifications: true,
            ..Settings::default()
        },
    )
    .unwrap();
    let at = epoch() / 1000 + 12 * 3600;
    for (name, important) in [("Обычное", false), ("Важное", true)] {
        integrations::save_personal(
            &db,
            PersonalReminder {
                id: None,
                title: name.into(),
                date: DAY.into(),
                minute: 720,
                weekdays: 0,
                important,
                enabled: true,
            },
        )
        .unwrap();
    }
    let game = GameAlerts {
        important: false,
        kinds: BTreeSet::from([Kind::Custom]),
    };
    let actual = integrations::claim_due_with_game(&mut db, "UTC", at, Some(&game)).unwrap();
    assert_eq!(actual.len(), 2);
    assert!(actual.iter().all(|item| !item.sound));
    assert!(
        integrations::claim_due_with_game(&mut db, "UTC", at, Some(&game))
            .unwrap()
            .is_empty()
    );
}
