use super::{personal, settings, Kind};
use crate::{
    planner::{
        day::{materialize, Clock},
        json_column, new_id, rows, sql,
    },
    rules::AmbiguousTime,
};
use chrono::{DateTime, Datelike, Timelike, Utc};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};

const FRESH_SECONDS: i64 = 80;

struct Event<'a> {
    key: String,
    kind: Kind,
    title: &'a str,
    body: &'a str,
    due: i64,
    important: bool,
    task: Option<&'a str>,
}

fn enqueue(db: &Connection, event: Event<'_>) -> Result<(), String> {
    let kind = serde_json::to_string(&event.kind).map_err(|error| error.to_string())?;
    sql(db.execute("INSERT OR IGNORE INTO reminder_events(event_key,token,kind,title,body,task_id,due_at,important,state)
        VALUES(?1,'event-'||lower(hex(randomblob(16))),?2,?3,?4,?5,?6,?7,'queued')",
        params![event.key,kind,event.title,event.body,event.task,event.due,event.important]))?;
    Ok(())
}

pub fn enqueue_focus(db: &Connection, timer: &str, at: i64, rest: bool) -> Result<(), String> {
    enqueue(
        db,
        Event {
            key: format!("focus:{timer}:{at}:{rest}"),
            kind: Kind::Focus,
            title: "Концентрация",
            body: if rest {
                "Отдых завершён. Можно вернуться к занятию."
            } else {
                "Рабочий интервал завершён. Можно сделать перерыв."
            },
            due: at,
            important: false,
            task: None,
        },
    )
}

pub fn enqueue_test(db: &Connection, at: i64) -> Result<(), String> {
    enqueue(
        db,
        Event {
            key: new_id(db, "test")?,
            kind: Kind::Custom,
            title: "LIFE CONTROL 2027",
            body: "Системные напоминания включены.",
            due: at,
            important: true,
            task: None,
        },
    )
}

#[derive(Debug)]
struct Task {
    id: String,
    title: String,
    start: Option<i64>,
    end: Option<i64>,
    deadline: Option<i64>,
    required: bool,
    goal: bool,
    study: bool,
    offsets: Vec<i32>,
    today: bool,
}

fn daily_events(db: &Connection, clock: &Clock, settings: &super::Settings) -> Result<(), String> {
    materialize(db, clock, false)?;
    let date = clock.day.to_string();
    let previous = clock.day.pred_opt().unwrap_or(clock.day).to_string();
    let from = clock.now - FRESH_SECONDS;
    let due = |stamp: i64| stamp > from && stamp <= clock.now;
    let add = |task: &Task, kind, tag: &str, body: &str, at: i64, important| {
        if due(at) && settings.kinds.contains(&kind) {
            enqueue(
                db,
                Event {
                    key: format!("{}:{tag}:{at}", task.id),
                    kind,
                    title: &task.title,
                    body,
                    due: at,
                    important,
                    task: Some(&task.id),
                },
            )?;
        }
        Ok::<(), String>(())
    };
    for task in rows(db,"SELECT t.id,t.title,t.planned_start,t.planned_end,t.deadline,t.required,
        EXISTS(SELECT 1 FROM goals WHERE task_id=t.id),
        EXISTS(SELECT 1 FROM study_task_links l WHERE (l.task_id=t.id OR l.template_id=t.study_template_head)
           AND (l.direction_id IS NOT NULL OR l.book_id IS NOT NULL)),
        (SELECT json_group_array(offset_minutes) FROM reminders WHERE task_id=t.id),t.day=?1
        FROM tasks t JOIN days d ON d.date=t.day AND d.state='open' WHERE t.day IN (?1,?2)
        AND t.status IN ('pending','active','rescheduled')",
        params![date,previous],|r|Ok(Task{id:r.get(0)?,title:r.get(1)?,start:r.get(2)?,end:r.get(3)?,deadline:r.get(4)?,
            required:r.get(5)?,goal:r.get(6)?,study:r.get(7)?,offsets:json_column(r,8)?,today:r.get(9)?}))? {
        if let Some(start)=task.start{
            let lead=if task.offsets.is_empty(){vec![i32::from(settings.lead_minutes)]}else{task.offsets.clone()};
            for offset in lead.into_iter().filter(|n|*n!=0){
                add(&task,Kind::Approach,"lead","Приближается запланированная задача.",start-i64::from(offset)*60,false)?;
            }
            if task.study && settings.kinds.contains(&Kind::Study) {
                add(&task,Kind::Study,"start","Запланировано обучение или чтение.",start,false)?;
            } else {
                add(&task,Kind::Start,"start","Начинается запланированная задача.",start,false)?;
            }
            if let Some(end)=task.end.filter(|end|*end>start){
                add(&task,Kind::End,"end","Закончилось выделенное в плане время.",end,false)?;
            }
        }else if task.goal && task.today{
            if let Ok(at)=clock.local(clock.day,settings.goals_at,AmbiguousTime::Earlier) {
                add(&task,Kind::Goal,"goal","Осталась привычка или свободная цель на сегодня.",at,false)?;
            }
        }
        if task.required {
            let deadline=task.deadline.or(task.end).or_else(||
                (task.today && !task.goal).then(||clock.local(clock.day,settings.end_day_at,AmbiguousTime::Earlier).ok()).flatten());
            if let Some(deadline)=deadline{
                // Give the scheduled end and the overdue reminder distinct times.
                let first=deadline+60;
                let repeat=i64::from(settings.repeat_minutes)*60;
                let elapsed=clock.now-first;
                let same_day=DateTime::<Utc>::from_timestamp(first,0)
                    .is_some_and(|date|date.with_timezone(&clock.zone).date_naive()==clock.day);
                let at=if repeat>0 && elapsed>=0 && same_day {first+elapsed.div_euclid(repeat)*repeat}else{first};
                add(&task,Kind::Overdue,"overdue","Обязательная задача остаётся незавершённой.",at,true)?;
            }
        }
    }
    if settings.kinds.contains(&Kind::EndDay) {
        if let Ok(at) = clock.local(clock.day, settings.end_day_at, AmbiguousTime::Earlier) {
            if due(at)
                && sql(db.query_row(
                    "SELECT EXISTS(SELECT 1 FROM days WHERE date=?1 AND state='open')",
                    [&date],
                    |r| r.get::<_, bool>(0),
                ))?
            {
                enqueue(
                    db,
                    Event {
                        key: format!("end-day:{date}"),
                        kind: Kind::EndDay,
                        title: "Завершение дня",
                        body: "Проверь задачи и сохрани итог дня.",
                        due: at,
                        important: false,
                        task: None,
                    },
                )?;
            }
        }
    }
    if settings.kinds.contains(&Kind::Custom) {
        for item in personal(db)?
            .into_iter()
            .filter(|item| item.enabled && item.date <= date)
        {
            let repeat = item.weekdays & (1 << clock.day.weekday().num_days_from_monday()) != 0;
            if item.weekdays == 0 && item.date != date || item.weekdays != 0 && !repeat {
                continue;
            }
            if let Ok(at) = clock.local(clock.day, item.minute, AmbiguousTime::Earlier) {
                if due(at) {
                    if let Some(id) = item.id {
                        enqueue(
                            db,
                            Event {
                                key: format!("custom:{id}:{date}:{at}"),
                                kind: Kind::Custom,
                                title: &item.title,
                                body: "Личное напоминание.",
                                due: at,
                                important: item.important,
                                task: None,
                            },
                        )?;
                    }
                }
            }
        }
    }
    Ok(())
}

#[derive(Debug, Serialize)]
pub struct Delivery {
    pub token: String,
    pub kind: Kind,
    pub title: String,
    pub body: String,
    pub task_id: Option<String>,
    pub sound: bool,
}

/// Claim before contacting the OS. An interrupted or failed delivery is not replayed.
pub fn claim_due(db: &mut Connection, zone: &str, now: i64) -> Result<Vec<Delivery>, String> {
    claim_due_with_game(db, zone, now, None)
}

pub fn claim_due_with_game(
    db: &mut Connection,
    zone: &str,
    now: i64,
    auto_game: Option<&crate::activity::GameAlerts>,
) -> Result<Vec<Delivery>, String> {
    let clock = Clock::new(zone, now)?;
    let local = DateTime::<Utc>::from_timestamp(now, 0)
        .ok_or("Недопустимое время")?
        .with_timezone(&clock.zone);
    let minute = (local.hour() * 60 + local.minute()) as u16;
    let tx = sql(db.transaction_with_behavior(TransactionBehavior::Immediate))?;
    let prefs = settings(&tx)?;
    if prefs.notifications {
        daily_events(&tx, &clock, &prefs)?;
    }
    sql(tx.execute(
        "UPDATE reminder_events SET state='expired' WHERE state='queued' AND due_at<=?1",
        [now - FRESH_SECONDS],
    ))?;
    // Drop bursts at the source. Keep a small number of the most urgent due reminders.
    let pending=rows(&tx,"SELECT e.token,e.kind,e.title,e.body,e.task_id,e.important,e.event_key,
        coalesce(t.status IN ('pending','active','rescheduled') AND d.state='open',0)
        FROM reminder_events e LEFT JOIN tasks t ON e.task_id=t.id LEFT JOIN days d ON t.day=d.date
        WHERE e.state='queued' AND e.due_at<=?1 ORDER BY e.important DESC,e.due_at DESC,e.event_key",
        [now],|r|Ok((r.get::<_,String>(0)?,json_column(r,1)?,r.get::<_,String>(2)?,r.get::<_,String>(3)?,
            r.get::<_,Option<String>>(4)?,r.get::<_,bool>(5)?,r.get::<_,String>(6)?,r.get::<_,bool>(7)?)))?;
    let mut deliveries = Vec::new();
    for (token, kind, title, body, task_id, important, key, task_open) in pending {
        let sound = if key.starts_with("test-") && prefs.notifications {
            Some(prefs.sound && auto_game.is_none() && !prefs.game && !prefs.quiet_at(minute))
        } else {
            prefs.delivery_sound(kind, important, minute, auto_game)
        };
        let still_relevant = task_open || matches!(kind, Kind::Focus | Kind::Custom | Kind::EndDay);
        if let Some(sound) = sound.filter(|_| still_relevant && deliveries.len() < 3) {
            sql(tx.execute(
                "UPDATE reminder_events SET state='claimed' WHERE token=?1",
                [&token],
            ))?;
            deliveries.push(Delivery {
                token,
                kind,
                title,
                body,
                task_id,
                sound,
            });
        } else {
            sql(tx.execute(
                "UPDATE reminder_events SET state='suppressed' WHERE token=?1",
                [&token],
            ))?;
        }
    }
    sql(tx.execute(
        "DELETE FROM reminder_events WHERE due_at<?1",
        [now - 14 * 86400],
    ))?;
    sql(tx.commit())?;
    Ok(deliveries)
}

pub fn finish_delivery(db: &Connection, token: &str, ok: bool) -> Result<(), String> {
    sql(db.execute(
        "UPDATE reminder_events SET state=?2 WHERE token=?1 AND state='claimed'",
        params![token, if ok { "sent" } else { "failed" }],
    ))?;
    Ok(())
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Open,
    Snooze,
    Done,
}

/// The token identifies an actual OS notification. Completion is handed back
/// to the host for explicit confirmation in the ordinary planner.
pub fn interact(
    db: &mut Connection,
    token: &str,
    action: Action,
    now: i64,
) -> Result<Option<(Kind, Option<String>)>, String> {
    if token.len() > 64 {
        return Ok(None);
    }
    let tx = sql(db.transaction_with_behavior(TransactionBehavior::Immediate))?;
    let original=sql(tx.query_row("SELECT kind,title,body,task_id,important,event_key FROM reminder_events
        WHERE token=?1 AND state IN ('claimed','sent') AND action IS NULL AND due_at BETWEEN ?2 AND ?3",
        params![token,now-86400,now],|r|Ok((json_column::<Kind>(r,0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?,
            r.get::<_,Option<String>>(3)?,r.get::<_,bool>(4)?,r.get::<_,String>(5)?))).optional())?;
    let Some((kind, title, body, task, important, key)) = original else {
        return Ok(None);
    };
    let label = match action {
        Action::Open => "open",
        Action::Snooze => "snooze",
        Action::Done if task.is_some() => "done",
        Action::Done => return Ok(None),
    };
    sql(tx.execute(
        "UPDATE reminder_events SET action=?2 WHERE token=?1",
        params![token, label],
    ))?;
    if matches!(action, Action::Snooze) {
        let due = now + i64::from(settings(&tx)?.snooze_minutes) * 60;
        enqueue(
            &tx,
            Event {
                key: format!("snooze:{key}:{now}"),
                kind,
                title: &title,
                body: &body,
                due,
                important,
                task: task.as_deref(),
            },
        )?;
    }
    sql(tx.commit())?;
    Ok(Some((kind, task)))
}
