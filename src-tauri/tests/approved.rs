use chrono::NaiveDate;
use life_control_core::{
    migrate,
    rules::{self, AmbiguousTime, Target},
};
use rusqlite::Connection;
#[test]
fn free_deadline_respects_calendar_and_dst() {
    let day = NaiveDate::from_ymd_opt(2030, 3, 31).unwrap();
    let start = rules::resolve_local(
        day.and_hms_opt(0, 0, 0).unwrap(),
        chrono_tz::Europe::Berlin,
        AmbiguousTime::Reject,
    )
    .unwrap();
    let end =
        rules::free_goal_deadline(day, chrono_tz::Europe::Berlin, AmbiguousTime::Reject).unwrap();
    assert_eq!(end - start, 23 * 3600);
}
#[test]
fn ambiguous_time_requires_explicit_choice_and_gap_rejected() {
    let t = NaiveDate::from_ymd_opt(2030, 10, 27)
        .unwrap()
        .and_hms_opt(2, 30, 0)
        .unwrap();
    let zone = chrono_tz::Europe::Berlin;
    assert!(rules::resolve_local(t, zone, AmbiguousTime::Reject).is_err());
    let a = rules::resolve_local(t, zone, AmbiguousTime::Earlier).unwrap();
    let b = rules::resolve_local(t, zone, AmbiguousTime::Later).unwrap();
    assert_eq!(b - a, 3600);
    let gap = NaiveDate::from_ymd_opt(2030, 3, 31)
        .unwrap()
        .and_hms_opt(2, 30, 0)
        .unwrap();
    assert!(rules::resolve_local(gap, zone, AmbiguousTime::Earlier).is_err());
}
#[test]
fn walking_deduplicates_intervals_and_night_ownership() {
    assert_eq!(
        rules::union_seconds(&[(0, 900), (600, 1200), (1200, 1800), (0, 900)]).unwrap(),
        1800
    );
    assert!(rules::union_seconds(&[(2, 1)]).is_err());
    assert!(rules::union_seconds(&[(i64::MIN, i64::MAX)]).is_err());
    let a = NaiveDate::from_ymd_opt(2030, 1, 1).unwrap();
    let b = a.succ_opt().unwrap();
    assert_eq!(rules::owner_day(a, b, false), a);
    assert_eq!(rules::owner_day(a, b, true), b);
    assert!(!rules::overlaps((1, 2), (2, 3)));
    assert!(rules::overlaps((1, 3), (2, 4)));
}
#[test]
fn sleep_unknown_is_not_replaced_by_plan() {
    let mut d = Connection::open_in_memory().unwrap();
    migrate(&mut d).unwrap();
    d.execute_batch("INSERT INTO days(date,timezone) VALUES('2030-01-01','Etc/UTC'); INSERT INTO sleep_entries(id,day,planned_bed,planned_wake) VALUES('sleep','2030-01-01',0,28800)").unwrap();
    assert_eq!(
        d.query_row("SELECT actual_seconds FROM sleep_facts", [], |r| r
            .get::<_, Option<i64>>(0))
            .unwrap(),
        None
    );
    d.execute("UPDATE sleep_entries SET actual_bed=100,source='user'", [])
        .unwrap();
    assert_eq!(
        d.query_row("SELECT actual_seconds FROM sleep_facts", [], |r| r
            .get::<_, Option<i64>>(0))
            .unwrap(),
        None
    );
    d.execute("UPDATE sleep_entries SET actual_wake=28000", [])
        .unwrap();
    assert_eq!(
        d.query_row("SELECT actual_seconds FROM sleep_facts", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        27900
    );
}
#[test]
fn current_load_adjustment_requires_audit_and_reason() {
    let mut d = Connection::open_in_memory().unwrap();
    migrate(&mut d).unwrap();
    d.execute_batch("INSERT INTO days(date,timezone) VALUES('2030-01-01','Etc/UTC'); INSERT INTO goals(id,day,kind,target_count,load_json) VALUES('g','2030-01-01','quantity',10,'{}')").unwrap();
    assert!(rules::adjust_load(&mut d, "g", Target::Quantity(5.), " ").is_err());
    rules::adjust_load(&mut d, "g", Target::Quantity(5.), "Reduced load").unwrap();
    let (before, after, reason, at): (String, String, String, i64) = d
        .query_row(
            "SELECT before_json,after_json,reason,at FROM audit_log",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .unwrap();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&before).unwrap()["target_count"],
        10.
    );
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&after).unwrap()["target_count"],
        5.
    );
    assert_eq!(reason, "Reduced load");
    assert!(at > 0);
    assert!(rules::adjust_load(&mut d, "g", Target::Seconds(0), "Invalid").is_err());
}
