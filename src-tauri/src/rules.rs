//! Approved rules shared by future task commands. Never fabricates execution data.
use chrono::{LocalResult, NaiveDate, NaiveDateTime, TimeZone};
use chrono_tz::Tz;
use rusqlite::{params, Connection};

#[derive(Clone, Copy)]
pub enum AmbiguousTime {
    Reject,
    Earlier,
    Later,
}
pub fn resolve_local(time: NaiveDateTime, zone: Tz, choice: AmbiguousTime) -> Result<i64, String> {
    match zone.from_local_datetime(&time) {
        LocalResult::Single(t) => Ok(t.timestamp()),
        LocalResult::None => Err("Local time does not exist; choose another time".into()),
        LocalResult::Ambiguous(a, b) => match choice {
            AmbiguousTime::Reject => Err("Ambiguous local time; explicit choice required".into()),
            AmbiguousTime::Earlier => Ok(a.timestamp().min(b.timestamp())),
            AmbiguousTime::Later => Ok(a.timestamp().max(b.timestamp())),
        },
    }
}
pub fn free_goal_deadline(day: NaiveDate, zone: Tz, choice: AmbiguousTime) -> Result<i64, String> {
    let next = day.succ_opt().ok_or("Calendar date overflow")?;
    resolve_local(
        next.and_hms_opt(0, 0, 0).ok_or("Invalid midnight")?,
        zone,
        choice,
    )
}
/// Union of half-open intervals: repeated or overlapping measurements count once.
pub fn union_seconds(intervals: &[(i64, i64)]) -> Result<u64, String> {
    if intervals.iter().any(|(a, b)| b < a) {
        return Err("Negative interval".into());
    }
    let mut sorted = intervals.to_vec();
    sorted.sort_unstable();
    let mut union: Vec<(i64, i64)> = Vec::new();
    for (a, b) in sorted {
        if let Some(last) = union.last_mut() {
            if a <= last.1 {
                last.1 = last.1.max(b);
                continue;
            }
        }
        union.push((a, b));
    }
    union.into_iter().try_fold(0u64, |sum, (a, b)| {
        sum.checked_add(b.checked_sub(a).ok_or("Interval overflow")? as u64)
            .ok_or("Duration overflow".into())
    })
}
pub fn overlaps(a: (i64, i64), b: (i64, i64)) -> bool {
    a.0 < a.1 && b.0 < b.1 && a.0 < b.1 && b.0 < a.1
}
pub fn owner_day(start: NaiveDate, end: NaiveDate, wake_day: bool) -> NaiveDate {
    if wake_day {
        end
    } else {
        start
    }
}

#[derive(Clone, Copy)]
pub enum Target {
    Quantity(f64),
    Seconds(u32),
}
/// Current-day snapshot only. Original/new values, reason and timestamp are audited.
pub fn adjust_load(
    db: &mut Connection,
    goal_id: &str,
    target: Target,
    reason: &str,
) -> Result<(), String> {
    let tx = db
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(|error| error.to_string())?;
    let at = tx
        .query_row("SELECT unixepoch()", [], |row| row.get(0))
        .map_err(|error| error.to_string())?;
    adjust_load_in(&tx, goal_id, target, reason, at)?;
    tx.commit().map_err(|error| error.to_string())
}

pub(crate) fn adjust_load_in(
    db: &Connection,
    goal_id: &str,
    target: Target,
    reason: &str,
    at: i64,
) -> Result<(), String> {
    if reason.trim().is_empty() || reason.len() > 4096 {
        return Err("A reason is required".into());
    }
    let (column, value) = match target {
        Target::Quantity(v) if v.is_finite() && v > 0. => ("target_count", v),
        Target::Seconds(v) if v > 0 => ("target_seconds", f64::from(v)),
        _ => return Err("Invalid target".into()),
    };
    (||->rusqlite::Result<()> {
        let (old_count,old_seconds,day):(Option<f64>,Option<i64>,String)=db.query_row("SELECT target_count,target_seconds,day FROM goals WHERE id=?1",[goal_id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?;
        let state:String=db.query_row("SELECT state FROM days WHERE date=?1",[&day],|r|r.get(0))?;
        if state!="open" {return Err(rusqlite::Error::InvalidParameterName("Closed day requires historical correction".into()));}
        let before=serde_json::json!({"target_count":old_count,"target_seconds":old_seconds});
        db.execute(&format!("UPDATE goals SET {column}=?1 WHERE id=?2"),params![value,goal_id])?;
        let after=match target {Target::Quantity(_)=>serde_json::json!({"target_count":value,"target_seconds":old_seconds}),Target::Seconds(v)=>serde_json::json!({"target_count":old_count,"target_seconds":v})};
        db.execute("INSERT INTO audit_log(entity,entity_id,operation,at,reason,before_json,after_json) VALUES('goal',?1,'adjust_load',?2,?3,?4,?5)",params![goal_id,at,reason.trim(),before.to_string(),after.to_string()])?;
        Ok(())
    })().map_err(|e|e.to_string())
}
