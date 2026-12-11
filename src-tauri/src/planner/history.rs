//! Historical reads and explicit, audited writes. Windows supplies the clock.
use super::day::{self, Clock, DayGoal, DayTask, DAY_TASKS};
use super::{json_column, json_text, rows, rule, sql};
use crate::{discipline, template};
use chrono::{Datelike, NaiveDate};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashSet;

#[derive(Serialize)]
pub struct CalendarDay {
    date: String,
    state: String,
    score: Option<f64>,
    target: Option<f64>,
}

pub fn month(db: &Connection, year: i32, month: u32) -> Result<Vec<CalendarDay>, String> {
    if !(1..=9999).contains(&year) {
        return Err("Недопустимый год".into());
    }
    let first = NaiveDate::from_ymd_opt(year, month, 1).ok_or("Недопустимый месяц")?;
    let last = first
        .with_day(31)
        .or_else(|| first.with_day(30))
        .or_else(|| first.with_day(29))
        .or_else(|| first.with_day(28))
        .ok_or("Недопустимый месяц")?;
    rows(db,
        "SELECT d.date,d.state,r.score,r.target_score FROM days d LEFT JOIN day_results r
          ON r.day=d.date AND r.revision=(SELECT max(x.revision) FROM day_results x WHERE x.day=d.date)
         WHERE d.date>=?1 AND d.date<=?2 ORDER BY d.date",
        params![first.to_string(),last.to_string()],
        |r| Ok(CalendarDay{date:r.get(0)?,state:r.get(1)?,score:r.get(2)?,target:r.get(3)?}),
    )
}

#[derive(Serialize)]
pub struct ResultView {
    revision: u32,
    recorded_at: i64,
    score: Option<f64>,
    target: Option<f64>,
    accountable: u32,
    on_time: u32,
    late: u32,
    missed: Option<u32>,
    excused: u32,
}

fn latest(db: &Connection, date: &str) -> Result<Option<ResultView>, String> {
    sql(db
        .query_row(
            "SELECT revision,at,score,target_score,accountable,on_time,late,missed_count,excused
         FROM day_results WHERE day=?1 ORDER BY revision DESC LIMIT 1",
            [date],
            |r| {
                Ok(ResultView {
                    revision: r.get(0)?,
                    recorded_at: r.get(1)?,
                    score: r.get(2)?,
                    target: r.get(3)?,
                    accountable: r.get(4)?,
                    on_time: r.get(5)?,
                    late: r.get(6)?,
                    missed: r.get(7)?,
                    excused: r.get(8)?,
                })
            },
        )
        .optional())
}

#[derive(Serialize)]
struct DayHeader {
    date: String,
    timezone: String,
    state: String,
    notes: String,
    revision: u64,
    template_name: Option<String>,
    #[serde(skip)]
    rule_id: String,
}

fn header(db: &Connection, date: &str) -> Result<Option<DayHeader>, String> {
    sql(db
        .query_row(
            "SELECT d.date,d.timezone,d.state,d.notes,d.revision,v.name,d.rule_id
           FROM days d LEFT JOIN template_versions v ON v.id=d.template_id WHERE d.date=?1",
            [date],
            |r| {
                Ok(DayHeader {
                    date: r.get(0)?,
                    timezone: r.get(1)?,
                    state: r.get(2)?,
                    notes: r.get(3)?,
                    revision: r.get(4)?,
                    template_name: r.get(5)?,
                    rule_id: r.get(6)?,
                })
            },
        )
        .optional())
}

#[derive(Serialize)]
pub struct MoveEntry {
    task_id: String,
    moved_at: i64,
    old_start: Option<i64>,
    old_end: Option<i64>,
    new_start: i64,
    new_end: i64,
    reason: String,
}

#[derive(Serialize)]
pub struct Detail {
    #[serde(flatten)]
    day: DayHeader,
    tasks: Vec<DayTask>,
    goals: Vec<DayGoal>,
    rules: template::Rules,
    moves: Vec<MoveEntry>,
    result: Option<ResultView>,
    default_target: f64,
}

pub(super) fn default_target(db: &Connection) -> Result<f64, String> {
    let saved: Option<f64> = sql(db.query_row(
        "SELECT json_extract(value_json,'$') FROM settings WHERE key='discipline.success_target'",
        [], |row| row.get(0),
    ).optional())?;
    Ok(saved.unwrap_or(90.))
}

pub fn detail(db: &Connection, date: &str) -> Result<Option<Detail>, String> {
    template::date(date)?;
    let Some(day) = header(db, date)? else {
        return Ok(None);
    };
    let tasks = rows(
        db,
        &format!(
            "{DAY_TASKS} WHERE t.day=?1
        ORDER BY t.planned_start IS NULL,t.planned_start,t.position,t.id"
        ),
        [date],
        day::day_task_row,
    )?;
    let moves = rows(db,
        "SELECT m.task_id,m.moved_at,m.old_start,m.old_end,m.new_start,m.new_end,m.reason
         FROM tasks t JOIN task_moves m ON m.task_id=t.id WHERE t.day=?1 ORDER BY m.moved_at,m.rowid",
        [date], |r| Ok(MoveEntry{task_id:r.get(0)?,moved_at:r.get(1)?,old_start:r.get(2)?,old_end:r.get(3)?,
            new_start:r.get(4)?,new_end:r.get(5)?,reason:r.get(6)?}))?;
    Ok(Some(Detail {
        default_target: default_target(db)?,
        rules: rule(db, &day.rule_id)?,
        day,
        tasks,
        goals: day::goals(db, date)?,
        moves,
        result: latest(db, date)?,
    }))
}

#[derive(Serialize)]
pub struct AuditEntry {
    id: i64,
    entity: String,
    entity_id: String,
    operation: String,
    recorded_at: i64,
    reason: String,
    before: Option<Value>,
    after: Option<Value>,
}

pub fn audit_page(
    db: &Connection,
    date: &str,
    before: Option<i64>,
) -> Result<Vec<AuditEntry>, String> {
    template::date(date)?;
    rows(db,
        "WITH ids AS (
           SELECT id FROM audit_log WHERE history_day=?1 AND id<?2
           UNION ALL
           SELECT a.id FROM tasks t JOIN audit_log a ON a.entity_id=t.id
              AND a.entity IN ('task','sleep') WHERE t.day=?1 AND a.history_day IS NULL AND a.id<?2
           UNION ALL
           SELECT a.id FROM goals g JOIN audit_log a ON a.entity_id=g.id AND a.entity='goal'
              WHERE g.day=?1 AND a.history_day IS NULL AND a.id<?2
         ) SELECT a.id,a.entity,a.entity_id,a.operation,a.at,a.reason,a.before_json,a.after_json
         FROM (SELECT id FROM ids ORDER BY id DESC LIMIT 25) selected JOIN audit_log a USING(id) ORDER BY a.id DESC",
        params![date,before.unwrap_or(i64::MAX)],
        |r| Ok(AuditEntry{id:r.get(0)?,entity:r.get(1)?,entity_id:r.get(2)?,operation:r.get(3)?,
            recorded_at:r.get(4)?,reason:r.get(5)?,
            before:r.get::<_,Option<String>>(6)?.map(|_|json_column(r,6)).transpose()?,
            after:r.get::<_,Option<String>>(7)?.map(|_|json_column(r,7)).transpose()?}),
    )
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Command {
    Prepare {
        date: String,
        from_template: bool,
    },
    AddTask {
        date: String,
        task: Box<template::Task>,
    },
    Close {
        date: String,
        revision: u64,
        notes: String,
        target: f64,
        outcomes: Vec<Outcome>,
        #[serde(default)]
        remember_target: bool,
    },
    CorrectTask {
        date: String,
        id: String,
        revision: u64,
        facts: Box<Facts>,
    },
    CorrectNotes {
        date: String,
        revision: u64,
        notes: String,
        reason: String,
    },
    Rollover,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Outcome {
    id: String,
    revision: u64,
    status: String,
    reason: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Facts {
    status: String,
    outcome_reason: Option<String>,
    reason: String,
    comment: String,
    actual_start: Option<String>,
    actual_end: Option<String>,
    event_at: Option<String>,
    sleep_bed: Option<String>,
    sleep_wake: Option<String>,
    fold: Option<String>,
    goal_values: Option<Vec<f64>>,
}

pub fn change(
    db: &mut Connection,
    command: Command,
    timezone: &str,
    now: i64,
) -> Result<(), String> {
    let current = Clock::new(timezone, now)?;
    let tx = sql(db.transaction_with_behavior(TransactionBehavior::Immediate))?;
    let update_achievements = matches!(
        &command,
        Command::Close { .. } | Command::CorrectTask { .. }
    );
    match command {
        Command::Rollover => day::materialize(&tx, &current, false)?,
        Command::Prepare {
            date,
            from_template,
        } => {
            let clock = select_clock(&current, &date, timezone)?;
            if header(&tx, &date)?.is_none() {
                if from_template {
                    day::materialize(&tx, &clock, true)?;
                } else {
                    day::insert_day(&tx, &clock, None)?;
                }
                log(
                    &tx,
                    &date,
                    now,
                    ("day", &date),
                    "prepare",
                    "Пользователь открыл запись дня",
                    (&Value::Null, &json!({"from_template":from_template})),
                )?;
            }
        }
        Command::AddTask { date, task } => {
            let h = header(&tx, &date)?.ok_or("Сначала создай запись дня")?;
            let clock = select_clock(&current, &date, &h.timezone)?;
            if h.state != "open" {
                return Err("План завершённого дня сохранён".into());
            }
            let id = day::day_task_change(&tx, &clock, None, *task)?;
            log(
                &tx,
                &date,
                now,
                ("task", &id),
                "add_history_task",
                "Добавление задачи пользователем",
                (&Value::Null, &json!(day::task(&tx, &id)?)),
            )?;
        }
        Command::Close {
            date,
            revision,
            notes,
            target,
            outcomes,
            remember_target,
        } => {
            let mut h = header(&tx, &date)?.ok_or("Сначала создай запись дня")?;
            select_clock(&current, &date, &h.timezone)?;
            if h.state == "open" {
                check_revision(h.revision, revision)?;
                validate_text(&notes)?;
                if !(0. ..=100.).contains(&target) {
                    return Err("Цель должна быть от 0 до 100%".into());
                }
                apply_outcomes(&tx, &date, now, outcomes)?;
                let old = json!(h);
                sql(tx.execute("UPDATE days SET state='closed',closed_at=strftime('%Y-%m-%dT%H:%M:%fZ',?2,'unixepoch'),
                    notes=?3,revision=revision+1 WHERE date=?1",params![date,now,notes.trim()]))?;
                h.notes = notes.trim().to_owned();
                h.state = "closed".into();
                h.revision += 1;
                let result = append_result(&tx, &h, now, Some(target))?;
                if remember_target {
                    sql(tx.execute("INSERT INTO settings(key,value_json) VALUES('discipline.success_target',json(?1))
                        ON CONFLICT(key) DO UPDATE SET value_json=excluded.value_json",
                        [json_text(&target)?]))?;
                }
                log(
                    &tx,
                    &date,
                    now,
                    ("day", &date),
                    "close",
                    "День завершён пользователем",
                    (&old, &json!({"day":h,"result":result})),
                )?;
            }
        }
        Command::CorrectTask {
            date,
            id,
            revision,
            facts,
        } => {
            let h = header(&tx, &date)?.ok_or("Запись дня отсутствует")?;
            let clock = select_clock(&current, &date, &h.timezone)?;
            correct_task(&tx, &h, &clock, &id, revision, *facts)?;
            sql(tx.execute("UPDATE days SET revision=revision+1 WHERE date=?1", [&date]))?;
            refresh_closed_result(&tx, &h, now)?;
        }
        Command::CorrectNotes {
            date,
            revision,
            notes,
            reason,
        } => {
            let h = header(&tx, &date)?.ok_or("Запись дня отсутствует")?;
            select_clock(&current, &date, &h.timezone)?;
            check_revision(h.revision, revision)?;
            template::label(reason.trim())?;
            validate_text(&notes)?;
            if h.notes != notes.trim() {
                sql(tx.execute(
                    "UPDATE days SET notes=?2,revision=revision+1 WHERE date=?1",
                    params![date, notes.trim()],
                ))?;
                refresh_closed_result(&tx, &h, now)?;
                log(
                    &tx,
                    &date,
                    now,
                    ("day", &date),
                    "correct_notes",
                    reason.trim(),
                    (&json!(h.notes), &json!(notes.trim())),
                )?;
            }
        }
    }
    if update_achievements {
        super::analytics::reconcile_achievements(&tx, current.day, now)?;
    }
    sql(tx.commit())
}

fn select_clock(current: &Clock, date: &str, timezone: &str) -> Result<Clock, String> {
    let mut clock = Clock::new(timezone, current.now)?;
    clock.day = template::date(date)?;
    if clock.day > current.day {
        return Err("Будущий день ещё недоступен".into());
    }
    Ok(clock)
}

fn validate_text(value: &str) -> Result<(), String> {
    if value.len() > 4096 || value.contains('\0') {
        return Err("Текст должен занимать не больше 4096 байт".into());
    }
    Ok(())
}

fn check_revision(current: u64, requested: u64) -> Result<(), String> {
    if current != requested {
        return Err("Запись изменилась. Открой её заново.".into());
    }
    Ok(())
}

fn log(
    db: &Connection,
    date: &str,
    at: i64,
    entity: (&str, &str),
    operation: &str,
    reason: &str,
    snapshots: (&Value, &Value),
) -> Result<(), String> {
    sql(db.execute("INSERT INTO audit_log(entity,entity_id,operation,at,reason,before_json,after_json,history_day)
      VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
      params![entity.0,entity.1,operation,at,reason,json_text(snapshots.0)?,json_text(snapshots.1)?,date]))?;
    Ok(())
}

fn apply_outcomes(
    db: &Connection,
    date: &str,
    at: i64,
    outcomes: Vec<Outcome>,
) -> Result<(), String> {
    let mut seen = HashSet::new();
    for outcome in outcomes {
        if !seen.insert(outcome.id.clone()) {
            return Err("Одна задача указана дважды".into());
        }
        if !matches!(outcome.status.as_str(), "missed" | "excused") {
            return Err("Проверь выбранный исход задачи".into());
        }
        let (revision, required, status): (u64, bool, String) = sql(db.query_row(
            "SELECT revision,required,status FROM tasks WHERE day=?1 AND id=?2",
            params![date, outcome.id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        ))?;
        check_revision(revision, outcome.revision)?;
        if !matches!(status.as_str(), "pending" | "active" | "rescheduled") {
            return Err("Исход уже был указан. Открой завершение дня заново.".into());
        }
        let reason = outcome.reason.trim();
        if required || outcome.status == "excused" {
            template::label(reason)?;
        } else {
            validate_text(reason)?;
        }
        let before = json!(day::task(db, &outcome.id)?);
        sql(db.execute(
            "UPDATE tasks SET status=?2,reason=NULLIF(?3,''),revision=revision+1 WHERE id=?1",
            params![outcome.id, outcome.status, reason],
        ))?;
        log(
            db,
            date,
            at,
            ("task", &outcome.id),
            "close_outcome",
            if reason.is_empty() {
                "Пропуск по отметке пользователя"
            } else {
                reason
            },
            (&before, &json!(day::task(db, &outcome.id)?)),
        )?;
    }
    Ok(())
}

fn append_result(
    db: &Connection,
    h: &DayHeader,
    at: i64,
    target: Option<f64>,
) -> Result<ResultView, String> {
    let (accountable,on_time,late,missed,excused):(u32,u32,u32,u32,u32)=sql(db.query_row(
        "SELECT coalesce(sum(required AND status<>'excused'),0),coalesce(sum(required AND status='done'),0),
           coalesce(sum(required AND status='late'),0),coalesce(sum(required AND status='missed'),0),
           coalesce(sum(status='excused'),0) FROM tasks WHERE day=?1", [&h.date],
        |r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?))))?;
    let weights = rule(db, &h.rule_id)?;
    let score = discipline(
        on_time,
        late,
        missed,
        accountable,
        [weights.on_time, weights.late, weights.missed],
    );
    let revision: u32 = sql(db.query_row(
        "SELECT coalesce(max(revision),0)+1 FROM day_results WHERE day=?1",
        [&h.date],
        |r| r.get(0),
    ))?;
    sql(db.execute("INSERT INTO day_results(day,revision,at,accountable,on_time,late,excused,score,rule_id,missed_count,target_score)
      VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)",
      params![h.date,revision,at,accountable,on_time,late,excused,score,h.rule_id,missed,target]))?;
    Ok(ResultView {
        revision,
        recorded_at: at,
        score,
        target,
        accountable,
        on_time,
        late,
        missed: Some(missed),
        excused,
    })
}

fn refresh_closed_result(db: &Connection, h: &DayHeader, at: i64) -> Result<(), String> {
    if h.state == "closed" {
        let target = latest(db, &h.date)?.and_then(|result| result.target);
        append_result(db, h, at, target)?;
    }
    Ok(())
}

fn checked_stamp(
    clock: &Clock,
    value: Option<&str>,
    fold: Option<&str>,
) -> Result<Option<i64>, String> {
    value
        .map(|value| {
            let instant = chrono::NaiveDateTime::parse_from_str(value, "%Y-%m-%dT%H:%M:%S")
                .or_else(|_| chrono::NaiveDateTime::parse_from_str(value, "%Y-%m-%dT%H:%M"))
                .map_err(|_| "Укажи существующие дату и время")?;
            let distance = instant.date().signed_duration_since(clock.day).num_days();
            if !(-1..=1).contains(&distance) {
                return Err(
                    "Фактическое время должно относиться к выбранному дню или соседней дате".into(),
                );
            }
            let stamp = crate::rules::resolve_local(instant, clock.zone, day::fold(fold)?)?;
            if stamp > clock.now {
                return Err("Фактическое время не может быть в будущем".into());
            }
            Ok(stamp)
        })
        .transpose()
}

struct TaskHeader {
    revision: u64,
    required: bool,
    deadline: Option<i64>,
    grace: i64,
    goal: Option<String>,
}

fn correct_task(
    db: &Connection,
    h: &DayHeader,
    clock: &Clock,
    id: &str,
    revision: u64,
    facts: Facts,
) -> Result<(), String> {
    template::label(facts.reason.trim())?;
    validate_text(&facts.comment)?;
    let meta = sql(db.query_row(
        "SELECT t.revision,t.required,t.deadline,coalesce(t.grace_minutes,0),g.id
         FROM tasks t LEFT JOIN goals g ON g.task_id=t.id WHERE t.day=?1 AND t.id=?2",
        params![h.date, id],
        |r| {
            Ok(TaskHeader {
                revision: r.get(0)?,
                required: r.get(1)?,
                deadline: r.get(2)?,
                grace: r.get(3)?,
                goal: r.get(4)?,
            })
        },
    ))?;
    check_revision(meta.revision, revision)?;
    let before = day::task(db, id)?;
    let stamp = |value: Option<&str>| checked_stamp(clock, value, facts.fold.as_deref());
    let start = stamp(facts.actual_start.as_deref())?;
    let end = stamp(facts.actual_end.as_deref())?;
    let event = stamp(facts.event_at.as_deref())?;
    let bed = stamp(facts.sleep_bed.as_deref())?;
    let wake = stamp(facts.sleep_wake.as_deref())?;
    if start.zip(end).is_some_and(|(a, b)| b < a) || bed.zip(wake).is_some_and(|(a, b)| b < a) {
        return Err("Фактическое окончание должно быть после начала".into());
    }
    let status = match facts.status.as_str() {
        "complete" => {
            let at = event.or(end).ok_or("Укажи фактическое время выполнения")?;
            if at
                <= meta
                    .deadline
                    .unwrap_or(i64::MAX)
                    .saturating_add(60 * meta.grace)
            {
                "done"
            } else {
                "late"
            }
        }
        status
        @ ("pending" | "active" | "done" | "late" | "rescheduled" | "missed" | "excused") => status,
        _ => return Err("Проверь статус".into()),
    };
    let complete = matches!(status, "done" | "late");
    if !complete && event.is_some() {
        return Err("Время выполнения указывается для выполненной задачи".into());
    }
    let outcome_reason = facts
        .outcome_reason
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if status == "excused" || (status == "missed" && meta.required) {
        template::label(outcome_reason.ok_or("Укажи причину пропуска или отмены")?)?;
    }
    if let Some(reason) = outcome_reason {
        validate_text(reason)?;
    }
    let goal_change = match (meta.goal.as_deref(), facts.goal_values) {
        (Some(goal), Some(values)) => {
            let (old, reached) = day::save_goal_values(db, goal, clock.now, &values)?;
            if complete && !reached {
                return Err("Введённый прогресс не достигает цели".into());
            }
            Some((old, values))
        }
        (Some(_), None) if complete => return Err("Для завершения цели укажи прогресс".into()),
        (None, Some(_)) => return Err("У задачи нет цели".into()),
        _ => None,
    };
    let (paired_end, independent_end) = if start.is_some() {
        (end, None)
    } else {
        (None, end)
    };
    sql(db.execute(
        "UPDATE tasks SET status=?2,reason=?3,comment=?4,actual_start=?5,actual_end=?6,actual_end_only=?7,
         actual_seconds=?8,event_at=?9,marked_at=?10,source='user',revision=revision+1 WHERE id=?1",
        params![id,status,outcome_reason,facts.comment.trim(),start,paired_end,independent_end,
            start.zip(end).map(|(a,b)|b-a), event.or(end.filter(|_|complete)),complete.then_some(clock.now)]))?;
    let sleep_changed = sql(db.execute(
        "UPDATE sleep_entries SET actual_bed=?2,actual_wake=?3,
      source='user' WHERE id=?1 AND (actual_bed IS NOT ?2 OR actual_wake IS NOT ?3)",
        params![id, bed, wake],
    ))?;
    if sleep_changed == 0 && (bed.is_some() || wake.is_some()) {
        let has_sleep: bool = sql(db.query_row(
            "SELECT EXISTS(SELECT 1 FROM sleep_entries WHERE id=?1)",
            [id],
            |r| r.get(0),
        ))?;
        if !has_sleep {
            return Err("У задачи нет плана сна".into());
        }
    }
    let after = day::task(db, id)?;
    let previous_goal = goal_change.as_ref().map(|(old, _)| old);
    let next_goal = goal_change.as_ref().map(|(_, new)| new);
    log(
        db,
        &h.date,
        clock.now,
        ("task", id),
        "correct_task",
        facts.reason.trim(),
        (
            &json!({"task":before,"goal_progress":previous_goal}),
            &json!({"task":after,"goal_progress":next_goal}),
        ),
    )
}
