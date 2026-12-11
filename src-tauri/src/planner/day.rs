use super::{
    applicable, goal_definitions, json_column, json_text, new_id, preferred_rule, rows, rule,
    schedule_tasks, schedule_version, sql, validate_task,
};
use crate::{discipline, rules, template};
use chrono::{DateTime, Datelike, NaiveDate, Utc};
use chrono_tz::Tz;
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub(crate) struct Clock {
    pub(crate) day: NaiveDate,
    pub(crate) zone: Tz,
    pub(crate) now: i64,
}

impl Clock {
    pub(crate) fn new(timezone: &str, now: i64) -> Result<Self, String> {
        let zone: Tz = timezone.parse().map_err(|_| "Неизвестный часовой пояс")?;
        let instant = DateTime::<Utc>::from_timestamp(now, 0).ok_or("Недопустимое время")?;
        Ok(Self {
            day: instant.with_timezone(&zone).date_naive(),
            zone,
            now,
        })
    }

    pub(crate) fn local(
        &self,
        day: NaiveDate,
        minutes: u16,
        fold: rules::AmbiguousTime,
    ) -> Result<i64, String> {
        let time = day
            .and_hms_opt(u32::from(minutes / 60), u32::from(minutes % 60), 0)
            .ok_or("Недопустимое время")?;
        rules::resolve_local(time, self.zone, fold)
    }
}

pub(super) fn fold(value: Option<&str>) -> Result<rules::AmbiguousTime, String> {
    match value.unwrap_or("reject") {
        "reject" => Ok(rules::AmbiguousTime::Reject),
        "earlier" => Ok(rules::AmbiguousTime::Earlier),
        "later" => Ok(rules::AmbiguousTime::Later),
        _ => Err("Выбери вариант неоднозначного времени".into()),
    }
}

#[derive(Clone, Copy)]
struct Plan {
    start: Option<i64>,
    end: Option<i64>,
    deadline: i64,
    grace: u16,
}

fn plan(
    clock: &Clock,
    day: NaiveDate,
    task: &template::Task,
    day_grace: u16,
) -> Result<Plan, String> {
    let grace = task.grace_minutes.unwrap_or(day_grace);
    let choice = fold(task.fold.as_deref())?;
    let Some(start) = task.start.as_deref() else {
        return Ok(Plan {
            start: None,
            end: None,
            deadline: rules::free_goal_deadline(day, clock.zone, choice)?,
            grace: 0,
        });
    };
    let start_day = if task.wake_day {
        day.pred_opt().ok_or("Недопустимая дата")?
    } else {
        day
    };
    let end_day = if task.end_day_offset == 1 {
        start_day.succ_opt().ok_or("Недопустимая дата")?
    } else {
        start_day
    };
    let start = clock.local(start_day, template::minute(start)?, choice)?;
    let end = clock.local(
        end_day,
        template::minute(task.end.as_deref().ok_or("Укажи время окончания")?)?,
        choice,
    )?;
    if end < start {
        return Err("Проверь время и переход на следующие сутки".into());
    }
    Ok(Plan {
        start: Some(start),
        end: Some(end),
        deadline: if task.point_event { start } else { end },
        grace,
    })
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Subtask {
    id: String,
    title: String,
    completed: bool,
}

#[derive(Serialize, Clone)]
pub struct DayTask {
    id: String,
    day: String,
    title: String,
    description: String,
    category: Option<String>,
    category_name: Option<String>,
    color: Option<String>,
    icon: Option<String>,
    required: bool,
    planned_start: Option<i64>,
    planned_end: Option<i64>,
    deadline: Option<i64>,
    point_event: bool,
    actual_start: Option<i64>,
    actual_end: Option<i64>,
    actual_seconds: Option<i64>,
    study_seconds: Option<i64>,
    marked_at: Option<i64>,
    status: String,
    reason: Option<String>,
    comment: String,
    parallel: bool,
    grace_minutes: Option<u16>,
    duration_minutes: Option<u32>,
    revision: u64,
    subtasks: Vec<Subtask>,
    reminders: Vec<i32>,
    goal_id: Option<String>,
    sleep: Option<Sleep>,
    event_at: Option<i64>,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Sleep {
    pub planned_bed: i64,
    pub planned_wake: i64,
    pub actual_bed: Option<i64>,
    pub actual_wake: Option<i64>,
}

#[derive(Serialize)]
pub struct DayGoal {
    id: String,
    task_id: String,
    title: String,
    kind: String,
    unit: Option<String>,
    target_count: Option<f64>,
    target_seconds: Option<i64>,
    parts: Vec<Part>,
    progress: Vec<f64>,
    status: String,
    required: bool,
}

#[derive(Serialize, Deserialize)]
struct Part {
    title: String,
    target: f64,
}

#[derive(Serialize)]
pub struct DayView {
    date: String,
    timezone: String,
    now: i64,
    tasks: Vec<DayTask>,
    goals: Vec<DayGoal>,
    rules: template::Rules,
    score: Option<f64>,
    required: u32,
    completed: u32,
    completed_required: u32,
    waiting: u32,
    missed: u32,
    excused: u32,
    state: Option<String>,
}

pub(super) const DAY_TASKS: &str =
    "SELECT t.id,t.day,t.title,t.description,t.category,t.category_name,
     t.color,t.icon,t.required,t.planned_start,t.planned_end,
     t.deadline,t.point_event,t.actual_start,coalesce(t.actual_end,t.actual_end_only),t.actual_seconds,t.marked_at,t.status,
     t.reason,t.comment,t.parallel,t.grace_minutes,t.duration_minutes,t.revision,
     (SELECT json_group_array(json_object('id',id,'title',title,'completed',json(CASE completed WHEN 1 THEN 'true' ELSE 'false' END))) FROM
        (SELECT id,title,completed FROM subtasks WHERE task_id=t.id ORDER BY position,id)),
     (SELECT json_group_array(offset_minutes) FROM (SELECT offset_minutes FROM reminders WHERE task_id=t.id ORDER BY offset_minutes,id)),
     g.id, CASE WHEN sl.id IS NULL THEN 'null' ELSE json_object('planned_bed',sl.planned_bed,'planned_wake',sl.planned_wake,'actual_bed',sl.actual_bed,'actual_wake',sl.actual_wake) END,t.event_at,
     (SELECT sum(d.seconds) FROM time_sessions s JOIN study_session_days d ON d.session_id=s.id WHERE s.task_id=t.id)
     FROM tasks t LEFT JOIN goals g ON g.task_id=t.id LEFT JOIN sleep_entries sl ON sl.id=t.id";

pub(super) fn day_task_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<DayTask> {
    Ok(DayTask {
        id: r.get(0)?,
        day: r.get(1)?,
        title: r.get(2)?,
        description: r.get(3)?,
        category: r.get(4)?,
        category_name: r.get(5)?,
        color: r.get(6)?,
        icon: r.get(7)?,
        required: r.get(8)?,
        planned_start: r.get(9)?,
        planned_end: r.get(10)?,
        deadline: r.get(11)?,
        point_event: r.get(12)?,
        actual_start: r.get(13)?,
        actual_end: r.get(14)?,
        actual_seconds: r.get(15)?,
        marked_at: r.get(16)?,
        status: r.get(17)?,
        reason: r.get(18)?,
        comment: r.get(19)?,
        parallel: r.get(20)?,
        grace_minutes: r.get(21)?,
        duration_minutes: r.get(22)?,
        revision: r.get(23)?,
        subtasks: json_column(r, 24)?,
        reminders: json_column(r, 25)?,
        goal_id: r.get(26)?,
        sleep: json_column(r, 27)?,
        event_at: r.get(28)?,
        study_seconds: r.get(29)?,
    })
}

pub(super) fn task(db: &Connection, id: &str) -> Result<DayTask, String> {
    sql(db
        .query_row(&format!("{DAY_TASKS} WHERE t.id=?1"), [id], day_task_row)
        .optional())?
    .ok_or_else(|| "Задача уже удалена".into())
}

pub(super) fn local_date(clock: &Clock) -> String {
    clock.day.format("%Y-%m-%d").to_string()
}

fn day_rule_id(db: &Connection, date: &str) -> Result<Option<String>, String> {
    sql(db
        .query_row("SELECT rule_id FROM days WHERE date=?1", [date], |r| {
            r.get(0)
        })
        .optional())
}

fn assigned_schedule(db: &Connection, clock: &Clock) -> Result<Option<String>, String> {
    sql(db
        .query_row(
            "SELECT schedule_id FROM planner_weekdays WHERE weekday=?1",
            [clock.day.weekday().number_from_monday()],
            |r| r.get(0),
        )
        .optional())
}

pub(super) fn insert_day(
    db: &Connection,
    clock: &Clock,
    schedule: Option<&str>,
) -> Result<String, String> {
    let version = schedule.map(|id| schedule_version(db, id)).transpose()?;
    let fallback = match &version {
        Some(version) => sql(db.query_row(
            "SELECT rule_id FROM template_versions WHERE id=?1",
            [version],
            |r| r.get::<_, String>(0),
        ))?,
        None => "standard-v1".into(),
    };
    let rule_id = preferred_rule(db, &fallback)?;
    sql(db.execute(
        "INSERT INTO days(date,template_id,timezone,rule_id) VALUES(?1,?2,?3,?4)",
        params![local_date(clock), version, clock.zone.name(), rule_id],
    ))?;
    Ok(rule_id)
}

pub(crate) fn materialize(db: &Connection, clock: &Clock, force: bool) -> Result<(), String> {
    let date = local_date(clock);
    if day_rule_id(db, &date)?.is_some() {
        return Ok(());
    }
    let assigned = assigned_schedule(db, clock)?;
    let special=rows(db,
        "SELECT DISTINCT h.schedule_id FROM template_tasks t JOIN planner_task_heads h ON h.task_version=t.id
         JOIN planner_schedules s ON s.id=h.schedule_id WHERE t.once_on=?1 AND s.archived=0 AND h.schedule_id<>coalesce(?2,'')",
        params![date,assigned],|r|r.get::<_,String>(0),
    )?;
    let mut tasks = vec![];
    for schedule in assigned.iter().cloned().chain(special) {
        let selected = assigned.as_deref() == Some(&schedule);
        for task in schedule_tasks(db, &schedule)? {
            if (selected || task.once_on.is_some()) && applicable(&task, clock.day) {
                tasks.push(task);
            }
        }
    }
    let definitions: Vec<_> = goal_definitions(db)?
        .into_iter()
        .filter(|goal| goal_due(goal, clock))
        .collect();
    if !force && tasks.is_empty() && definitions.is_empty() {
        return Ok(());
    }
    let grace = rule(db, &insert_day(db, clock, assigned.as_deref())?)?.grace_minutes;
    for definition in tasks {
        let version: String = sql(db.query_row(
            "SELECT task_version FROM planner_task_heads WHERE id=?1",
            [&definition.id],
            |r| r.get(0),
        ))?;
        let planned = plan(clock, clock.day, &definition, grace)
            .map_err(|error| format!("«{}»: {error}", definition.title))?;
        insert_task(db, clock, &definition, Some(&version), planned)?;
    }
    for goal in definitions {
        insert_goal(db, clock, &goal)?;
    }
    Ok(())
}

type TaskAppearance = (Option<String>, Option<String>, Option<String>);

fn snapshot_category(db: &Connection, draft: &template::Task) -> Result<TaskAppearance, String> {
    let (name, color, icon) = match draft.category.as_deref() {
        Some(id) => sql(db.query_row(
            "SELECT name,color,icon FROM categories WHERE id=?1",
            [id],
            |r| Ok((Some(r.get(0)?), Some(r.get(1)?), Some(r.get(2)?))),
        ))?,
        None => (None, None, None),
    };
    Ok((
        name,
        draft.color.clone().or(color),
        draft.icon.clone().or(icon),
    ))
}

fn insert_task(
    db: &Connection,
    clock: &Clock,
    draft: &template::Task,
    version: Option<&str>,
    plan: Plan,
) -> Result<String, String> {
    let id = new_id(db, "day-task")?;
    let (name, color, icon) = snapshot_category(db, draft)?;
    sql(db.execute(
        "INSERT INTO tasks(id,day,template_task_id,title,category,category_name,required,planned_start,planned_end,
         deadline,point_event,description,comment,parallel,grace_minutes,duration_minutes,color,icon,position,study_template_head)
         VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,
            (SELECT coalesce(max(position)+1,0) FROM tasks WHERE day=?2),
            (SELECT id FROM planner_task_heads WHERE task_version=?3))",
        params![id,local_date(clock),version,draft.title.trim(),draft.category,name,draft.required,plan.start,plan.end,
            plan.deadline,draft.point_event,draft.description,draft.comment.as_deref().unwrap_or(""),draft.parallel,plan.grace,draft.duration_minutes,color,icon],
    ))?;
    write_children(db, &id, draft)?;
    if draft.wake_day {
        sql(db.execute(
            "INSERT INTO sleep_entries(id,day,planned_bed,planned_wake) VALUES(?1,?2,?3,?4)",
            params![id, local_date(clock), plan.start, plan.end],
        ))?;
    }
    Ok(id)
}

fn write_children(db: &Connection, id: &str, draft: &template::Task) -> Result<(), String> {
    let mut sub = sql(
        db.prepare_cached("INSERT INTO subtasks(id,task_id,title,position) VALUES(?1,?2,?3,?4)")
    )?;
    for (i, title) in draft.subtasks.iter().enumerate() {
        sql(sub.execute(params![format!("{id}-part-{i}"), id, title, i as i64]))?;
    }
    let mut reminder = sql(
        db.prepare_cached("INSERT INTO reminders(id,task_id,offset_minutes) VALUES(?1,?2,?3)")
    )?;
    for (i, offset) in draft.reminders.iter().enumerate() {
        sql(reminder.execute(params![format!("{id}-reminder-{i}"), id, offset]))?;
    }
    Ok(())
}

fn goal_due(goal: &template::Goal, clock: &Clock) -> bool {
    let date = local_date(clock);
    if let Some(once) = goal.config["once_on"].as_str() {
        return date == once;
    }
    if goal.config["active_from"]
        .as_str()
        .is_some_and(|from| date.as_str() < from)
        || goal.config["active_until"]
            .as_str()
            .is_some_and(|until| date.as_str() > until)
    {
        return false;
    }
    goal.config["weekdays"].as_array().is_none_or(|days| {
        days.iter()
            .any(|d| d.as_u64() == Some(u64::from(clock.day.weekday().number_from_monday())))
    })
}

fn composite_parts(config: &Value) -> Vec<Part> {
    if let Some(parts) = config["parts"].as_array() {
        return parts
            .iter()
            .filter_map(|part| {
                Some(Part {
                    title: part["title"].as_str()?.to_owned(),
                    target: part["target"].as_f64()?,
                })
            })
            .collect();
    }
    let sets = config["sets"].as_u64().unwrap_or(1).clamp(1, 100);
    let repetitions = config["reps"]
        .as_f64()
        .or_else(|| config["reps_min"].as_f64())
        .unwrap_or(1.);
    (1..=sets)
        .map(|set| Part {
            title: format!("Подход {set}"),
            target: repetitions,
        })
        .collect()
}

pub(crate) fn validate_goal(goal: &template::Goal) -> Result<(), String> {
    template::identifier(&goal.id)?;
    template::label(&goal.title)?;
    if !goal.config.is_object()
        || json_text(&goal.config)?.len() > 16384
        || goal
            .unit
            .as_ref()
            .is_some_and(|value| value.len() > 128 || value.contains('\0'))
    {
        return Err("Проверь параметры цели".into());
    }
    for key in ["once_on", "active_from", "active_until"] {
        if let Some(value) = goal.config.get(key).filter(|v| !v.is_null()) {
            template::date(value.as_str().ok_or("Укажи календарную дату")?)?;
        }
    }
    if goal.config["active_from"]
        .as_str()
        .zip(goal.config["active_until"].as_str())
        .is_some_and(|(a, b)| b < a)
    {
        return Err("Дата окончания должна быть после начала".into());
    }
    if let Some(value) = goal.config.get("weekdays") {
        let days: Vec<u8> =
            serde_json::from_value(value.clone()).map_err(|_| "Проверь дни недели")?;
        if template::weekdays_mask(&days)? == 0 && goal.config["once_on"].as_str().is_none() {
            return Err("Выбери дни недели или разовую дату".into());
        }
    }
    if let Some(value) = goal.config.get("deadline").filter(|v| !v.is_null()) {
        template::minute(value.as_str().ok_or("Укажи срок в формате ЧЧ:ММ")?)?;
    }
    let target = goal.target.filter(|value| value.is_finite() && *value > 0.);
    match goal.kind.as_str() {
        "check" if target.is_none() => {}
        "quantity" if target.is_some() => {}
        "duration"
            if target.is_some_and(|n| n.fract() == 0. && n <= i64::from(u32::MAX) as f64) => {}
        "composite" if target.is_none() => {
            let parts = composite_parts(&goal.config);
            if parts.is_empty()
                || parts.iter().any(|p| {
                    template::label(&p.title).is_err() || !p.target.is_finite() || p.target <= 0.
                })
            {
                return Err("Добавь подзадачи и укажи положительные значения".into());
            }
            if let Some(expected) = goal.config["parts"].as_array() {
                if expected.len() != parts.len() {
                    return Err("Проверь состав подзадач".into());
                }
            }
        }
        _ => return Err("Проверь тип и целевое значение".into()),
    }
    Ok(())
}

fn insert_goal(db: &Connection, clock: &Clock, goal: &template::Goal) -> Result<(), String> {
    let id = new_id(db, "day-goal")?;
    let task = new_id(db, "goal-task")?;
    let deadline = if let Some(value) = goal.config["deadline"].as_str() {
        clock.local(
            clock.day,
            template::minute(value)?,
            fold(goal.config["fold"].as_str())?,
        )?
    } else {
        rules::free_goal_deadline(clock.day, clock.zone, rules::AmbiguousTime::Reject)?
    };
    let grace = if goal.config["deadline"].is_string() {
        rule(
            db,
            &day_rule_id(db, &local_date(clock))?.ok_or("Нет снимка дня")?,
        )?
        .grace_minutes
    } else {
        0
    };
    sql(db.execute(
        "INSERT INTO tasks(id,day,title,required,deadline,grace_minutes)
        VALUES(?1,?2,?3,?4,?5,?6)",
        params![
            task,
            local_date(clock),
            goal.title,
            goal.required,
            deadline,
            grace
        ],
    ))?;
    let count = (goal.kind == "quantity").then_some(goal.target).flatten();
    let seconds = if goal.kind == "duration" {
        goal.target.map(|target| target.round() as i64)
    } else {
        None
    };
    let mut config = goal.config.clone();
    config["unit"] = json!(goal.unit);
    if goal.kind == "composite" {
        config["parts"] = json!(composite_parts(&goal.config));
    }
    sql(db.execute("INSERT INTO goals(id,day,task_id,definition_id,kind,target_count,target_seconds,load_json) VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
        params![id,local_date(clock),task,goal.id,goal.kind,count,seconds,json_text(&config)?]))?;
    Ok(())
}

pub(super) fn include_new_goal_today(
    db: &Connection,
    timezone: &str,
    now: i64,
    goal: &template::Goal,
) -> Result<(), String> {
    let clock = Clock::new(timezone, now)?;
    let open: bool = sql(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM days WHERE date=?1 AND state='open')",
        [local_date(&clock)],
        |r| r.get(0),
    ))?;
    if open && goal_due(goal, &clock) {
        insert_goal(db, &clock, goal)?;
    }
    Ok(())
}

fn progress(db: &Connection, goal: &str, slots: usize) -> Result<Vec<f64>, String> {
    let mut values = vec![0.; slots];
    for (slot, value) in rows(
        db,
        "SELECT slot,coalesce(amount,seconds,0) FROM goal_entries WHERE goal_id=?1",
        [goal],
        |r| Ok((r.get::<_, usize>(0)?, r.get::<_, f64>(1)?)),
    )? {
        if let Some(target) = values.get_mut(slot) {
            *target = value;
        }
    }
    Ok(values)
}

pub(super) fn goals(db: &Connection, date: &str) -> Result<Vec<DayGoal>, String> {
    let found=rows(db,
        "SELECT g.id,g.task_id,t.title,g.kind,g.target_count,g.target_seconds,g.load_json,t.status,t.required
         FROM goals g JOIN tasks t ON t.id=g.task_id WHERE g.day=?1 ORDER BY t.title,g.id",
        [date],|r|{
            let config:Value=json_column(r,6)?;
            let kind:String=r.get(3)?;
            let parts=if kind=="composite"{composite_parts(&config)}else{vec![]};
            Ok(DayGoal{id:r.get(0)?,task_id:r.get(1)?,title:r.get(2)?,kind,
                unit:config["unit"].as_str().map(str::to_owned),target_count:r.get(4)?,target_seconds:r.get(5)?,
                parts,progress:vec![],status:r.get(7)?,required:r.get(8)?})
        },
    )?;
    found
        .into_iter()
        .map(|mut goal| {
            goal.progress = if goal.kind == "duration" {
                let seconds: Option<f64> = sql(db.query_row(
                    &format!(
                        "SELECT {} FROM goals g WHERE id=?1",
                        super::analytics::GOAL_DURATION
                    ),
                    [&goal.id],
                    |r| r.get(0),
                ))?;
                vec![seconds.unwrap_or_default()]
            } else {
                progress(db, &goal.id, goal.parts.len().max(1))?
            };
            Ok(goal)
        })
        .collect()
}

pub fn current_day(db: &mut Connection, timezone: &str, now: i64) -> Result<DayView, String> {
    let clock = Clock::new(timezone, now)?;
    let date = local_date(&clock);
    if day_rule_id(db, &date)?.is_none() {
        let tx = sql(db.transaction_with_behavior(TransactionBehavior::Immediate))?;
        materialize(&tx, &clock, false)?;
        sql(tx.commit())?;
    }
    read_day(db, &clock, timezone)
}

pub fn preview_day(db: &Connection, timezone: &str, now: i64) -> Result<DayView, String> {
    read_day(db, &Clock::new(timezone, now)?, timezone)
}

fn read_day(db: &Connection, clock: &Clock, timezone: &str) -> Result<DayView, String> {
    let date = local_date(clock);
    let now = clock.now;
    let selected = assigned_schedule(db, clock)?;
    let fallback = match selected {
        Some(id) => sql(db.query_row(
            "SELECT rule_id FROM template_versions WHERE id=?1",
            [schedule_version(db, &id)?],
            |r| r.get::<_, String>(0),
        ))?,
        None => "standard-v1".into(),
    };
    let rule_id = day_rule_id(db, &date)?.unwrap_or(preferred_rule(db, &fallback)?);
    let rules = rule(db, &rule_id)?;
    let tasks=rows(db,&format!("{DAY_TASKS} WHERE t.day=?1
        OR (t.day=?2 AND t.planned_start<=?3 AND ?3<t.planned_end+60*coalesce(t.grace_minutes,0) AND t.status IN ('pending','active','rescheduled'))
        ORDER BY t.planned_start IS NULL,t.planned_start,t.position,t.id"),
        params![date,clock.day.pred_opt().map(|d|d.format("%Y-%m-%d").to_string()),now],day_task_row)?;
    let goals = goals(db, &date)?;
    let (required,on_time,late,completed,waiting,missed,excused):(u32,u32,u32,u32,u32,u32,u32)=sql(db.query_row(
        "SELECT coalesce(sum(required=1 AND status<>'excused'),0),
         coalesce(sum(required=1 AND status='done'),0),coalesce(sum(required=1 AND status='late'),0),
         coalesce(sum(status IN ('done','late')),0),
         coalesce(sum(status IN ('pending','active','rescheduled')),0),coalesce(sum(status='missed'),0),
         coalesce(sum(status='excused'),0) FROM tasks WHERE day=?1",
        [&date],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?,r.get(6)?))))?;
    let missed_required: u32 = sql(db.query_row(
        "SELECT count(*) FROM tasks WHERE day=?1 AND status='missed' AND required=1",
        [&date],
        |r| r.get(0),
    ))?;
    let score = discipline(
        on_time,
        late,
        missed_required,
        required,
        [rules.on_time, rules.late, rules.missed],
    );
    let state: Option<String> = sql(db
        .query_row("SELECT state FROM days WHERE date=?1", [&date], |r| {
            r.get(0)
        })
        .optional())?;
    Ok(DayView {
        date,
        timezone: timezone.to_owned(),
        now,
        tasks,
        goals,
        rules,
        score,
        required,
        completed,
        completed_required: on_time + late,
        waiting,
        missed,
        excused,
        state,
    })
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum DayAction {
    SaveTask {
        id: Option<String>,
        task: Box<template::Task>,
    },
    DeleteTask {
        id: String,
    },
    Status {
        id: String,
        status: String,
        reason: Option<String>,
        revision: u64,
    },
    Move {
        id: String,
        start: String,
        end: String,
        overnight: bool,
        parallel: bool,
        reason: String,
        fold: Option<String>,
        revision: u64,
    },
    Subtask {
        id: String,
        completed: bool,
    },
    Progress {
        id: String,
        values: Vec<f64>,
        intervals: Option<Vec<(i64, i64)>>,
    },
    ConfirmStudyGoal {
        id: String,
    },
    Adjust {
        id: String,
        target: f64,
        reason: String,
    },
    AdjustParts {
        id: String,
        targets: Vec<f64>,
        reason: String,
    },
    Sleep {
        id: String,
        bed: Option<String>,
        wake: Option<String>,
        fold: Option<String>,
    },
}

fn editable(db: &Connection, clock: &Clock, current: &DayTask) -> Result<(), String> {
    let date = local_date(clock);
    let from_previous = current.day != date
        && current
            .planned_start
            .is_some_and(|start| start <= clock.now)
        && current.planned_end.is_some_and(|end| {
            clock.now <= end + 60 * i64::from(current.grace_minutes.unwrap_or(0))
        });
    if current.day != date && !from_previous {
        return Err("Прошлые дни будут доступны в истории".into());
    }
    let state: String = sql(db.query_row(
        "SELECT state FROM days WHERE date=?1",
        [&current.day],
        |r| r.get(0),
    ))?;
    if state != "open" {
        return Err("День уже закрыт".into());
    }
    Ok(())
}

fn check_revision(current: &DayTask, expected: u64) -> Result<(), String> {
    if current.revision != expected {
        return Err("Задача уже изменена. Открой её снова.".into());
    }
    Ok(())
}

fn audit(
    db: &Connection,
    clock: &Clock,
    entity: &str,
    id: &str,
    operation: &str,
    reason: &str,
    snapshots: (&Value, &Value),
) -> Result<(), String> {
    let (before, after) = snapshots;
    sql(db.execute(
        "INSERT INTO audit_log(entity,entity_id,operation,at,reason,before_json,after_json)
        VALUES(?1,?2,?3,?4,?5,?6,?7)",
        params![
            entity,
            id,
            operation,
            clock.now,
            reason,
            json_text(before)?,
            json_text(after)?
        ],
    ))?;
    Ok(())
}

fn conflict(db: &Connection, id: Option<&str>, p: Plan, parallel: bool) -> Result<(), String> {
    let Some(start) = p.start else {
        return Ok(());
    };
    if parallel {
        return Ok(());
    }
    let end = p.end.unwrap_or(start).max(start + 1);
    let overlap:Option<String>=sql(db.query_row(
        "SELECT title FROM tasks WHERE id<>coalesce(?1,'') AND status IN ('pending','active','rescheduled')
         AND planned_start<?3 AND max(planned_end,planned_start+1)>?2 ORDER BY planned_start,id LIMIT 1",
        params![id,start,end],|r|r.get(0)).optional())?;
    if let Some(title) = overlap {
        return Err(format!(
            "Пересечение с задачей «{title}». Измени время или разреши параллельность."
        ));
    }
    Ok(())
}

pub(super) fn day_task_change(
    db: &Connection,
    clock: &Clock,
    id: Option<&str>,
    mut draft: template::Task,
) -> Result<String, String> {
    draft.id.clear();
    validate_task(db, &draft)?;
    let date = local_date(clock);
    let grace = rule(db, &day_rule_id(db, &date)?.ok_or("Нет снимка дня")?)?.grace_minutes;
    let planned = plan(clock, clock.day, &draft, grace)?;
    conflict(db, id, planned, draft.parallel)?;
    let Some(id) = id else {
        return insert_task(db, clock, &draft, None, planned);
    };
    let current = task(db, id)?;
    editable(db, clock, &current)?;
    if current.day != date
        || current.goal_id.is_some()
        || !["pending", "rescheduled"].contains(&current.status.as_str())
    {
        return Err("Редактировать план можно до начала выполнения".into());
    }
    let (name, color, icon) = snapshot_category(db, &draft)?;
    sql(db.execute(
        "UPDATE tasks SET title=?2,category=?3,category_name=?4,required=?5,planned_start=?6,planned_end=?7,
         deadline=?8,point_event=?9,description=?10,comment=?11,parallel=?12,grace_minutes=?13,duration_minutes=?14,color=?15,icon=?16,
         revision=revision+1 WHERE id=?1",
        params![id,draft.title.trim(),draft.category,name,draft.required,planned.start,planned.end,planned.deadline,draft.point_event,
            draft.description,draft.comment.as_deref().unwrap_or(""),draft.parallel,planned.grace,draft.duration_minutes,color,icon],
    ))?;
    sql(db.execute("DELETE FROM subtasks WHERE task_id=?1", [id]))?;
    sql(db.execute("DELETE FROM reminders WHERE task_id=?1", [id]))?;
    write_children(db, id, &draft)?;
    let mut previous = std::collections::HashMap::<&str, std::collections::VecDeque<bool>>::new();
    for subtask in &current.subtasks {
        previous
            .entry(&subtask.title)
            .or_default()
            .push_back(subtask.completed);
    }
    for (index, title) in draft.subtasks.iter().enumerate() {
        if previous
            .get_mut(title.as_str())
            .and_then(|items| items.pop_front())
            == Some(true)
        {
            sql(db.execute(
                "UPDATE subtasks SET completed=1 WHERE id=?1",
                [format!("{id}-part-{index}")],
            ))?;
        }
    }
    if draft.wake_day {
        sql(db.execute("INSERT INTO sleep_entries(id,day,planned_bed,planned_wake) VALUES(?1,?2,?3,?4)
            ON CONFLICT(id) DO UPDATE SET planned_bed=excluded.planned_bed,planned_wake=excluded.planned_wake",
            params![id,date,planned.start,planned.end]))?;
    } else if current
        .sleep
        .as_ref()
        .is_some_and(|sleep| sleep.actual_bed.is_none() && sleep.actual_wake.is_none())
    {
        sql(db.execute("DELETE FROM sleep_entries WHERE id=?1", [id]))?;
    }
    let after = task(db, id)?;
    audit(
        db,
        clock,
        "task",
        id,
        "edit_today",
        "Изменение плана на сегодня",
        (&json!(current), &json!(after)),
    )?;
    Ok(id.to_owned())
}

fn change_status(
    db: &Connection,
    clock: &Clock,
    current: DayTask,
    desired: &str,
    reason: Option<&str>,
) -> Result<(), String> {
    editable(db, clock, &current)?;
    let corrected = matches!(
        current.status.as_str(),
        "done" | "late" | "missed" | "excused"
    ) || desired == "pending";
    let reason = reason.map(str::trim).filter(|s| !s.is_empty());
    if corrected || desired == "excused" || (desired == "missed" && current.required) {
        template::label(reason.ok_or("Укажи причину")?)?;
    }
    if reason.is_some_and(|value| template::label(value).is_err()) {
        return Err("Недопустимая причина".into());
    }
    let boundary = current
        .deadline
        .unwrap_or(i64::MAX)
        .saturating_add(i64::from(current.grace_minutes.unwrap_or(0)) * 60);
    let status = match desired {
        "complete" => {
            if clock.now <= boundary {
                "done"
            } else {
                "late"
            }
        }
        "done" | "late" if corrected && reason.is_some() => desired,
        "pending" | "active" | "missed" | "excused" => desired,
        _ => return Err("Недопустимый статус задачи".into()),
    };
    let complete = matches!(status, "done" | "late");
    let mut actual_start = current.actual_start;
    let mut actual_end = current.actual_end;
    if status == "active" {
        actual_start = actual_start.or(Some(clock.now));
        actual_end = None;
    }
    if status == "pending" {
        actual_start = None;
        actual_end = None;
    }
    if complete && actual_start.is_some_and(|start| start <= clock.now) && actual_end.is_none() {
        actual_end = Some(clock.now);
    }
    let seconds = actual_start.zip(actual_end).map(|(start, end)| end - start);
    let marked = complete.then_some(clock.now);
    sql(db.execute(
        "UPDATE tasks SET status=?2,reason=?3,marked_at=?4,actual_start=?5,
         actual_end=CASE WHEN ?5 IS NULL THEN NULL ELSE ?6 END,
         actual_end_only=CASE WHEN ?5 IS NULL THEN ?6 ELSE NULL END,actual_seconds=?7,
         event_at=CASE WHEN ?2 IN ('done','late') THEN coalesce(event_at,?6) ELSE NULL END,
         source='user',revision=revision+1 WHERE id=?1",
        params![
            current.id,
            status,
            reason,
            marked,
            actual_start,
            actual_end,
            seconds
        ],
    ))?;
    let after = task(db, &current.id)?;
    audit(
        db,
        clock,
        "task",
        &current.id,
        if corrected {
            "correct_status"
        } else {
            "status"
        },
        reason.unwrap_or("Отметка пользователя"),
        (&json!(current), &json!(after)),
    )
}

fn move_task(
    db: &Connection,
    clock: &Clock,
    current: DayTask,
    request: DayAction,
) -> Result<(), String> {
    let DayAction::Move {
        start,
        end,
        overnight,
        parallel,
        reason,
        fold: choice,
        ..
    } = request
    else {
        unreachable!()
    };
    editable(db, clock, &current)?;
    template::label(reason.trim())?;
    if current.goal_id.is_some()
        || !["pending", "active", "rescheduled"].contains(&current.status.as_str())
    {
        return Err("Перенос доступен для незавершённой задачи".into());
    }
    let date = template::date(&current.day)?;
    let choice = fold(choice.as_deref())?;
    let (start_day, end_day) = if current.sleep.is_some() {
        if !overnight {
            return Err("Для плана сна укажи ночной интервал".into());
        }
        (date.pred_opt().ok_or("Недопустимая дата")?, date)
    } else if overnight {
        (date, date.succ_opt().ok_or("Недопустимая дата")?)
    } else {
        (date, date)
    };
    let start = clock.local(start_day, template::minute(&start)?, choice)?;
    let end = clock.local(end_day, template::minute(&end)?, choice)?;
    if end < start
        || (current.point_event && end != start)
        || (!current.point_event && end == start)
    {
        return Err("Проверь время переноса".into());
    }
    let deadline = if current.point_event { start } else { end };
    conflict(
        db,
        Some(&current.id),
        Plan {
            start: Some(start),
            end: Some(end),
            deadline,
            grace: 0,
        },
        parallel,
    )?;
    sql(db.execute(
        "INSERT INTO task_moves VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
        params![
            new_id(db, "move")?,
            current.id,
            clock.now,
            current.planned_start,
            current.planned_end,
            start,
            end,
            reason.trim()
        ],
    ))?;
    sql(db.execute(
        "UPDATE tasks SET planned_start=?2,planned_end=?3,deadline=?4,parallel=?5,
        status='rescheduled',reason=?6,revision=revision+1 WHERE id=?1",
        params![current.id, start, end, deadline, parallel, reason.trim()],
    ))?;
    if current.sleep.is_some() {
        sql(db.execute(
            "UPDATE sleep_entries SET planned_bed=?2,planned_wake=?3 WHERE id=?1",
            params![current.id, start, end],
        ))?;
    }
    let updated = task(db, &current.id)?;
    audit(
        db,
        clock,
        "task",
        &current.id,
        "move",
        reason.trim(),
        (&json!(current), &json!(updated)),
    )
}

pub(super) fn save_goal_values(
    db: &Connection,
    id: &str,
    at: i64,
    values: &[f64],
) -> Result<(Vec<f64>, bool), String> {
    let (kind, count, seconds, config): (String, Option<f64>, Option<i64>, Value) = sql(db
        .query_row(
            "SELECT kind,target_count,target_seconds,load_json FROM goals WHERE id=?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, json_column(r, 3)?)),
        ))?;
    let parts = if kind == "composite" {
        composite_parts(&config)
    } else {
        vec![]
    };
    if values.len() != parts.len().max(1)
        || values
            .iter()
            .any(|n| !n.is_finite() || *n < 0. || *n > 1e12)
        || (kind == "duration" && values[0].fract() != 0.)
        || (kind == "check" && ![0., 1.].contains(&values[0]))
    {
        return Err("Проверь значения прогресса".into());
    }
    let previous = progress(db, id, values.len())?;
    let done = match kind.as_str() {
        "check" => values[0] == 1.,
        "quantity" => values[0] >= count.ok_or("Нет целевого количества")?,
        "duration" => values[0] >= seconds.ok_or("Нет целевой длительности")? as f64,
        "composite" => parts.iter().zip(values).all(|(p, v)| *v >= p.target),
        _ => return Err("Неизвестный тип цели".into()),
    };
    let mut upsert = sql(db.prepare_cached(
        "INSERT INTO goal_entries(id,goal_id,slot,amount,seconds,at,source)
        VALUES(?1,?2,?3,?4,?5,?6,'user') ON CONFLICT(goal_id,slot)
        DO UPDATE SET amount=excluded.amount,seconds=excluded.seconds,at=excluded.at,source='user'",
    ))?;
    for (i, value) in values.iter().enumerate() {
        if previous[i] != *value {
            let amount = (kind != "duration").then_some(value);
            let seconds = (kind == "duration").then_some(*value as i64);
            sql(upsert.execute(params![
                format!("{id}-entry-{i}"),
                id,
                i as i64,
                amount,
                seconds,
                at
            ]))?;
        }
    }
    Ok((previous, done))
}

fn goal_progress(
    db: &Connection,
    clock: &Clock,
    id: &str,
    mut values: Vec<f64>,
    intervals: Option<Vec<(i64, i64)>>,
) -> Result<(), String> {
    let (task_id, kind): (String, String) = sql(db.query_row(
        "SELECT task_id,kind FROM goals WHERE id=?1",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    ))?;
    let current = task(db, &task_id)?;
    editable(db, clock, &current)?;
    if matches!(current.status.as_str(), "missed" | "excused") {
        return Err("Сначала восстанови выполнение цели".into());
    }
    if let Some(intervals) = &intervals {
        if kind != "duration"
            || intervals
                .iter()
                .any(|&(a, b)| b > clock.now || a < 0 || b < a)
        {
            return Err("Недопустимые интервалы фактической активности".into());
        }
        let start = clock.local(
            template::date(&current.day)?,
            0,
            rules::AmbiguousTime::Earlier,
        )?;
        let today: Vec<_> = intervals
            .iter()
            .filter(|&&(_, end)| end > start)
            .map(|&(from, to)| (from.max(start), to))
            .collect();
        if today.is_empty() {
            return Err("Укажи интервалы, которые относятся к сегодняшнему дню".into());
        }
        values = vec![rules::union_seconds(&today)? as f64];
    }
    let (previous, done) = save_goal_values(db, id, clock.now, &values)?;
    let was_done = matches!(current.status.as_str(), "done" | "late");
    if done && !was_done {
        change_status(db, clock, current, "complete", None)?;
    } else if !done && was_done {
        change_status(
            db,
            clock,
            current,
            "pending",
            Some("Исправление введённого прогресса"),
        )?;
    }
    if previous == values && intervals.is_none() {
        return Ok(());
    }
    let after = json!({"values":values,"intervals":intervals});
    audit(
        db,
        clock,
        "goal",
        id,
        "progress",
        "Прогресс указан пользователем",
        (&json!(previous), &after),
    )
}

pub(super) fn change(
    db: &mut Connection,
    action: DayAction,
    timezone: &str,
    now: i64,
) -> Result<Option<String>, String> {
    let clock = Clock::new(timezone, now)?;
    let tx = sql(db.transaction_with_behavior(TransactionBehavior::Immediate))?;
    let output = match action {
        DayAction::SaveTask { id, task } => {
            materialize(&tx, &clock, true)?;
            Some(day_task_change(&tx, &clock, id.as_deref(), *task)?)
        }
        DayAction::DeleteTask { id } => {
            let current = task(&tx, &id)?;
            editable(&tx, &clock, &current)?;
            if current.status != "pending"
                || current.goal_id.is_some()
                || current.actual_start.is_some()
                || current
                    .sleep
                    .as_ref()
                    .is_some_and(|s| s.actual_bed.is_some() || s.actual_wake.is_some())
            {
                return Err(
                    "У задачи есть фактические данные. Можно отменить её с причиной.".into(),
                );
            }
            let moved: bool = sql(tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM task_moves WHERE task_id=?1)",
                [&id],
                |r| r.get(0),
            ))?;
            if moved {
                return Err("У задачи есть история переносов".into());
            }
            audit(
                &tx,
                &clock,
                "task",
                &id,
                "delete_today",
                "Удаление задачи из плана дня",
                (&json!(current), &Value::Null),
            )?;
            sql(tx.execute("DELETE FROM subtasks WHERE task_id=?1", [&id]))?;
            sql(tx.execute("DELETE FROM reminders WHERE task_id=?1", [&id]))?;
            sql(tx.execute("DELETE FROM sleep_entries WHERE id=?1", [&id]))?;
            if sql(tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM time_sessions WHERE task_id=?1
                        UNION ALL SELECT 1 FROM study_timer WHERE json_extract(data,'$.task_id')=?1)",
                [&id],
                |r| r.get::<_, bool>(0),
            ))? {
                return Err(
                    "У задачи есть подтверждённое занятие или чтение. История сохранена.".into(),
                );
            }
            sql(tx.execute("DELETE FROM tasks WHERE id=?1", [&id]))?;
            None
        }
        DayAction::Status {
            id,
            status,
            reason,
            revision,
        } => {
            let current = task(&tx, &id)?;
            check_revision(&current, revision)?;
            if current.goal_id.is_some()
                && ["active", "complete", "done", "late"].contains(&status.as_str())
            {
                return Err("Отметь прогресс цели".into());
            }
            change_status(&tx, &clock, current, &status, reason.as_deref())?;
            None
        }
        move_action @ DayAction::Move { .. } => {
            if let DayAction::Move {
                ref id, revision, ..
            } = move_action
            {
                let current = task(&tx, id)?;
                check_revision(&current, revision)?;
                move_task(&tx, &clock, current, move_action)?;
            }
            None
        }
        DayAction::Subtask { id, completed } => {
            let owner: String = sql(tx.query_row(
                "SELECT task_id FROM subtasks WHERE id=?1",
                [&id],
                |r| r.get(0),
            ))?;
            editable(&tx, &clock, &task(&tx, &owner)?)?;
            sql(tx.execute(
                "UPDATE subtasks SET completed=?2 WHERE id=?1",
                params![id, completed],
            ))?;
            None
        }
        DayAction::Progress {
            id,
            values,
            intervals,
        } => {
            goal_progress(&tx, &clock, &id, values, intervals)?;
            None
        }
        DayAction::ConfirmStudyGoal { id } => {
            let (task_id, target): (String, i64) = sql(tx
                .query_row(
                    "SELECT task_id,target_seconds FROM goals WHERE id=?1 AND kind='duration'",
                    [&id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional())?
            .ok_or("Цель по времени недоступна")?;
            let current = task(&tx, &task_id)?;
            editable(&tx, &clock, &current)?;
            let confirmed = current
                .study_seconds
                .filter(|s| *s >= target)
                .ok_or("Подтверждённое время пока меньше цели")?;
            if matches!(current.status.as_str(), "missed" | "excused") {
                return Err("Сначала восстанови выполнение цели".into());
            }
            if !matches!(current.status.as_str(), "done" | "late") {
                change_status(&tx, &clock, current, "complete", None)?;
                audit(
                    &tx,
                    &clock,
                    "goal",
                    &id,
                    "confirm_study",
                    "Подтверждение цели по записи занятия",
                    (&Value::Null, &json!({"seconds":confirmed})),
                )?;
            }
            None
        }
        DayAction::Sleep {
            id,
            bed,
            wake,
            fold: choice,
        } => {
            let current = task(&tx, &id)?;
            editable(&tx, &clock, &current)?;
            let before = current.sleep.ok_or("У задачи нет плана сна")?;
            let resolve = |time: Option<String>| -> Result<Option<i64>, String> {
                time.map(|value| {
                    let (date, time) = value.split_once('T').ok_or("Укажи дату и время")?;
                    clock.local(
                        template::date(date)?,
                        template::minute(time)?,
                        fold(choice.as_deref())?,
                    )
                })
                .transpose()
            };
            let bed = resolve(bed)?;
            let wake = resolve(wake)?;
            if bed.zip(wake).is_some_and(|(bed, wake)| wake < bed)
                || bed.into_iter().chain(wake).any(|time| time > now)
            {
                return Err("Проверь фактическое время сна".into());
            }
            sql(tx.execute(
                "UPDATE sleep_entries SET actual_bed=?2,actual_wake=?3,source='user' WHERE id=?1",
                params![id, bed, wake],
            ))?;
            audit(
                &tx,
                &clock,
                "sleep",
                &id,
                "facts",
                "Фактические отметки пользователя",
                (
                    &json!(before),
                    &json!({"actual_bed":bed,"actual_wake":wake}),
                ),
            )?;
            None
        }
        DayAction::Adjust { id, target, reason } => {
            let (kind, task_id): (String, String) = sql(tx.query_row(
                "SELECT kind,task_id FROM goals WHERE id=?1",
                [&id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            ))?;
            let current = task(&tx, &task_id)?;
            editable(&tx, &clock, &current)?;
            let target = match kind.as_str() {
                "quantity" => rules::Target::Quantity(target),
                "duration"
                    if target.fract() == 0. && target > 0. && target <= f64::from(u32::MAX) =>
                {
                    rules::Target::Seconds(target as u32)
                }
                _ => return Err("Изменение нагрузки доступно для количества и длительности".into()),
            };
            rules::adjust_load_in(&tx, &id, target, &reason, now)?;
            if !matches!(current.status.as_str(), "missed" | "excused") {
                goal_progress(&tx, &clock, &id, progress(&tx, &id, 1)?, None)?;
            }
            None
        }
        DayAction::AdjustParts {
            id,
            targets,
            reason,
        } => {
            template::label(reason.trim())?;
            let (task_id, mut config): (String, Value) = sql(tx.query_row(
                "SELECT task_id,load_json FROM goals WHERE id=?1 AND kind='composite'",
                [&id],
                |r| Ok((r.get(0)?, json_column(r, 1)?)),
            ))?;
            let current = task(&tx, &task_id)?;
            editable(&tx, &clock, &current)?;
            let mut parts = composite_parts(&config);
            if parts.len() != targets.len()
                || targets
                    .iter()
                    .any(|target| !target.is_finite() || *target <= 0.)
            {
                return Err("Укажи положительное значение для каждой части цели".into());
            }
            let old = json!(parts);
            for (part, target) in parts.iter_mut().zip(targets) {
                part.target = target;
            }
            config["parts"] = json!(parts);
            sql(tx.execute(
                "UPDATE goals SET load_json=?2 WHERE id=?1",
                params![id, json_text(&config)?],
            ))?;
            audit(
                &tx,
                &clock,
                "goal",
                &id,
                "adjust_load",
                reason.trim(),
                (&old, &config["parts"]),
            )?;
            if !matches!(current.status.as_str(), "missed" | "excused") {
                goal_progress(&tx, &clock, &id, progress(&tx, &id, parts.len())?, None)?;
            }
            None
        }
    };
    sql(tx.commit())?;
    Ok(output)
}
