//! Locally configured marathon plans, confirmed progress, and lifecycle.
use super::{
    analytics::{self, Bucket, Range, Totals, GOAL_DURATION},
    day::Clock,
    json_text, new_id, rows, sql,
};
use crate::template;
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashSet;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Objective {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub title: String,
    pub metric: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goal_id: Option<String>,
    pub target: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upper_target: Option<f64>,
    pub unit: String,
}

impl Objective {
    pub(crate) fn validate(&self) -> Result<(), String> {
        template::label(&self.title)?;
        template::label(&self.unit)?;
        if self.unit.len() > 128
            || !self.target.is_finite()
            || self.target <= 0.
            || self.target > 1e12
            || self
                .upper_target
                .is_some_and(|n| !n.is_finite() || n < self.target || n > 1e12)
        {
            return Err("Проверь целевое значение и единицу измерения".into());
        }
        match (self.metric.as_str(), self.goal_id.as_deref()) {
            ("manual" | "learning_seconds" | "reading_seconds", None) => Ok(()),
            ("goal_count" | "goal_seconds" | "habit_days", Some(id)) => template::identifier(id),
            _ => Err("Проверь источник прогресса цели".into()),
        }
    }

    fn validate_source(&self, db: &Connection) -> Result<(), String> {
        self.validate()?;
        if let Some(id) = &self.goal_id {
            let kind: String = sql(db.query_row(
                "SELECT kind FROM goal_definitions WHERE id=?1",
                [id],
                |r| r.get(0),
            ))?;
            if (self.metric == "goal_seconds" && kind != "duration")
                || (self.metric == "goal_count"
                    && !matches!(kind.as_str(), "quantity" | "composite"))
            {
                return Err("Тип привычки несовместим с выбранным источником".into());
            }
        }
        Ok(())
    }
}

#[derive(Serialize)]
pub struct Plan {
    id: String,
    title: String,
    description: String,
    starts_on: String,
    ends_on: String,
    target: f64,
    state: String,
    counted_until: Option<String>,
    revision: u64,
    launched_at: Option<i64>,
    finished_at: Option<i64>,
}

fn plan_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Plan> {
    Ok(Plan {
        id: r.get(0)?,
        title: r.get(1)?,
        description: r.get(2)?,
        starts_on: r.get(3)?,
        ends_on: r.get(4)?,
        target: r.get(5)?,
        state: r.get(6)?,
        counted_until: r.get(7)?,
        revision: r.get(8)?,
        launched_at: r.get(9)?,
        finished_at: r.get(10)?,
    })
}
const PLANS:&str="SELECT id,title,description,starts_on,ends_on,target,state,counted_until,revision,launched_at,finished_at FROM marathons";
fn plan(db: &Connection, id: &str) -> Result<Plan, String> {
    sql(db
        .query_row(&format!("{PLANS} WHERE id=?1"), [id], plan_row)
        .optional())?
    .ok_or_else(|| "Марафон недоступен".into())
}
pub fn plans(db: &Connection) -> Result<Vec<Plan>, String> {
    rows(db,&format!("{PLANS} ORDER BY CASE state WHEN 'active' THEN 0 WHEN 'draft' THEN 1 ELSE 2 END,starts_on DESC,id"),[],plan_row)
}

pub(crate) fn objectives(db: &Connection, id: &str) -> Result<Vec<Objective>, String> {
    rows(
        db,
        "SELECT id,title,metric,goal_id,target,upper_target,unit FROM marathon_objectives
        WHERE marathon_id=?1 ORDER BY position,id",
        [id],
        |r| {
            Ok(Objective {
                id: r.get(0)?,
                title: r.get(1)?,
                metric: r.get(2)?,
                goal_id: r.get(3)?,
                target: r.get(4)?,
                upper_target: r.get(5)?,
                unit: r.get(6)?,
            })
        },
    )
}
fn put_objective(
    db: &Connection,
    marathon: &str,
    objective: &Objective,
    position: usize,
) -> Result<(), String> {
    objective.validate_source(db)?;
    let id = objective
        .id
        .clone()
        .map(Ok)
        .unwrap_or_else(|| new_id(db, "objective"))?;
    sql(db.execute("INSERT INTO marathon_objectives(id,marathon_id,title,metric,goal_id,target,upper_target,unit,position)
       VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9) ON CONFLICT(id) DO UPDATE SET title=excluded.title,
       metric=excluded.metric,goal_id=excluded.goal_id,target=excluded.target,
       upper_target=excluded.upper_target,unit=excluded.unit,position=excluded.position",
        params![id,marathon,objective.title.trim(),objective.metric,objective.goal_id,objective.target,objective.upper_target,objective.unit.trim(),position]))?;
    Ok(())
}

pub(crate) fn import_objectives(
    db: &Connection,
    marathon: &str,
    namespace: &str,
    specs: &[Objective],
) -> Result<(), String> {
    for (position, spec) in specs.iter().enumerate() {
        let mut definition = spec.clone();
        definition.id = None;
        if let Some(goal) = definition.goal_id.as_mut() {
            *goal = format!("{namespace}-{goal}");
        }
        put_objective(db, marathon, &definition, position)?;
    }
    Ok(())
}

#[derive(Serialize)]
struct Progress {
    #[serde(flatten)]
    objective: Objective,
    value: Option<f64>,
}
fn value(db: &Connection, range: Range, objective: &Objective) -> Result<Option<f64>, String> {
    match objective.metric.as_str(){
        "manual"=>sql(db.query_row("SELECT sum(amount) FROM marathon_values WHERE date BETWEEN ?1 AND ?2 AND objective_id=?3",
            params![range.from.to_string(),range.to.to_string(),objective.id],|r|r.get(0))),
        "goal_count"|"goal_seconds"|"habit_days"=>{
            let projection=match objective.metric.as_str(){
                "goal_count"=>"sum((SELECT sum(value) FROM (SELECT max(e.amount) value FROM goal_entries e
                    WHERE e.goal_id=g.id GROUP BY coalesce(e.session_id,e.id))))".into(),
                "goal_seconds"=>format!("sum({GOAL_DURATION})"),
                _=>"sum(CASE WHEN t.status IN('done','late') THEN 1 WHEN t.status IN('missed','excused') THEN 0 END)".into(),
            };
            sql(db.query_row(&format!("SELECT {projection} FROM goals g LEFT JOIN tasks t ON t.id=g.task_id
              WHERE g.day BETWEEN ?1 AND ?2 AND g.definition_id=?3"),
              params![range.from.to_string(),range.to.to_string(),objective.goal_id],|r|r.get(0)))
        }
        kind @ ("learning_seconds"|"reading_seconds")=>{
            let label=if kind=="learning_seconds"{"learning"}else{"reading"};
            let query=format!("{} SELECT sum(seconds) FROM recorded WHERE kind=?3",analytics::study_time_sql());
            sql(db.query_row(&query,params![range.from.to_string(),range.to.to_string(),label],|r|r.get(0)))
        }
        _=>Err("Недопустимый источник цели".into()),
    }
}

#[derive(Serialize)]
struct LogEntry {
    at: i64,
    operation: String,
    reason: String,
}
#[derive(Serialize)]
pub struct View {
    #[serde(flatten)]
    plan: Plan,
    total_days: u64,
    calendar_day: u64,
    elapsed_days: u64,
    days_left: u64,
    current_streak: u64,
    best_streak: u64,
    stats: Option<Totals>,
    trend: Vec<Bucket>,
    objectives: Vec<Progress>,
    log: Vec<LogEntry>,
}

pub fn view(db: &Connection, id: &str, timezone: &str, now: i64) -> Result<View, String> {
    let today = Clock::new(timezone, now)?.day;
    let plan = plan(db, id)?;
    let start = template::date(&plan.starts_on)?;
    let end = template::date(&plan.ends_on)?;
    let last = plan
        .counted_until
        .as_deref()
        .map(template::date)
        .transpose()?
        .unwrap_or(today.min(end));
    let total_days = Range {
        from: start,
        to: end,
    }
    .len();
    let elapsed_days = if last < start || plan.state == "draft" {
        0
    } else {
        Range {
            from: start,
            to: last,
        }
        .len()
    };
    let measured = (elapsed_days > 0 && plan.launched_at.is_some()).then_some(Range {
        from: start,
        to: last,
    });
    let objectives = objectives(db, id)?
        .into_iter()
        .map(|objective| {
            let value = measured
                .map(|r| value(db, r, &objective))
                .transpose()?
                .flatten();
            Ok(Progress { objective, value })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let dates = measured
        .map(|r| analytics::successful_dates(db, r, Some(plan.target)))
        .transpose()?
        .unwrap_or_default();
    let today_is_open = plan.state == "active"
        && last == today
        && !sql(db.query_row(
            "SELECT EXISTS(SELECT 1 FROM days WHERE date=?1 AND state='closed')",
            [today.to_string()],
            |r| r.get::<_, bool>(0),
        ))?;
    let (current_streak, best_streak) = analytics::streaks(&dates, last, today_is_open);
    let log=rows(db,"SELECT at,operation,reason FROM audit_log WHERE entity='marathon' AND entity_id=?1 ORDER BY id DESC LIMIT 25",
        [id],|r|Ok(LogEntry{at:r.get(0)?,operation:r.get(1)?,reason:r.get(2)?}))?;
    Ok(View {
        stats: measured
            .map(|r| analytics::totals(db, r, Some(plan.target)))
            .transpose()?,
        trend: measured
            .map(|r| analytics::trend(db, r))
            .transpose()?
            .unwrap_or_default(),
        days_left: total_days.saturating_sub(elapsed_days),
        calendar_day: elapsed_days,
        plan,
        total_days,
        elapsed_days,
        current_streak,
        best_streak,
        objectives,
        log,
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Draft {
    title: String,
    description: String,
    starts_on: String,
    ends_on: String,
    target: f64,
    objectives: Vec<Objective>,
}
#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Command {
    Save {
        id: Option<String>,
        revision: Option<u64>,
        draft: Box<Draft>,
        reason: Option<String>,
    },
    Transition {
        id: String,
        revision: u64,
        action: String,
        reason: Option<String>,
    },
    Record {
        id: String,
        revision: u64,
        objective: String,
        date: String,
        amount: f64,
        reason: String,
    },
}

fn check_revision(value: &Plan, revision: Option<u64>) -> Result<(), String> {
    if Some(value.revision) != revision {
        return Err("Марафон изменился. Открой его заново.".into());
    }
    Ok(())
}
fn audit(
    db: &Connection,
    id: &str,
    at: i64,
    op: &str,
    reason: &str,
    values: (&Value, &Value),
) -> Result<(), String> {
    sql(db.execute(
        "INSERT INTO audit_log(entity,entity_id,operation,at,reason,before_json,after_json)
      VALUES('marathon',?1,?2,?3,?4,?5,?6)",
        params![
            id,
            op,
            at,
            reason,
            json_text(values.0)?,
            json_text(values.1)?
        ],
    ))?;
    Ok(())
}
fn save(
    db: &Connection,
    clock: &Clock,
    id: Option<String>,
    revision: Option<u64>,
    draft: Draft,
    reason: Option<&str>,
) -> Result<String, String> {
    template::label(draft.title.trim())?;
    let (start, end) = (
        template::date(&draft.starts_on)?,
        template::date(&draft.ends_on)?,
    );
    if end < start
        || !(0. ..=100.).contains(&draft.target)
        || draft.description.len() > 4096
        || draft.description.contains('\0')
    {
        return Err("Проверь даты, порог и описание марафона".into());
    }
    let (id, old, existing, active, reason) = if let Some(id) = id {
        let current = plan(db, &id)?;
        check_revision(&current, revision)?;
        let active = current.state == "active";
        if !active && current.state != "draft" {
            return Err("Архивный марафон доступен для просмотра".into());
        }
        let reason = if active {
            let supplied = reason.unwrap_or("").trim();
            template::label(supplied)?;
            if clock.day >= template::date(&current.starts_on)?
                && (current.starts_on != draft.starts_on || current.ends_on != draft.ends_on)
            {
                return Err("После начала даты марафона зафиксированы".into());
            }
            supplied
        } else {
            "Изменение черновика"
        };
        let original = objectives(db, &id)?;
        let before = json!({"plan":current,"objectives":original});
        sql(db.execute("UPDATE marathons SET title=?2,description=?3,starts_on=?4,ends_on=?5,target=?6,revision=revision+1 WHERE id=?1",
            params![id,draft.title.trim(),draft.description.trim(),draft.starts_on,draft.ends_on,draft.target]))?;
        (id, before, original, active, reason)
    } else {
        let id = new_id(db, "marathon")?;
        sql(db.execute("INSERT INTO marathons(id,title,starts_on,ends_on,target,description) VALUES(?1,?2,?3,?4,?5,?6)",
            params![id,draft.title.trim(),draft.starts_on,draft.ends_on,draft.target,draft.description.trim()]))?;
        (id, Value::Null, vec![], false, "Создание марафона")
    };
    let mut seen = HashSet::new();
    for (position, objective) in draft.objectives.iter().enumerate() {
        if let Some(key) = &objective.id {
            let original = existing
                .iter()
                .find(|row| row.id.as_ref() == Some(key))
                .ok_or("Цель больше недоступна")?;
            if !seen.insert(key) {
                return Err("Цель указана дважды".into());
            }
            if active
                && (original.metric != objective.metric
                    || original.goal_id != objective.goal_id
                    || original.unit != objective.unit)
            {
                return Err("Источник и единица цели активного марафона зафиксированы".into());
            }
        }
        put_objective(db, &id, objective, position)?;
    }
    for old in existing {
        if let Some(key) = old.id.filter(|key| !seen.contains(key)) {
            if active {
                return Err("Цель активного марафона сохраняется в истории".into());
            }
            sql(db.execute("DELETE FROM marathon_objectives WHERE id=?1", [key]))?;
        }
    }
    audit(
        db,
        &id,
        clock.now,
        "save",
        reason,
        (
            &old,
            &json!({"plan":plan(db,&id)?,"objectives":objectives(db,&id)?}),
        ),
    )?;
    Ok(id)
}

fn transition(
    db: &Connection,
    clock: &Clock,
    id: &str,
    revision: u64,
    action: &str,
    reason: Option<&str>,
) -> Result<(), String> {
    let current = plan(db, id)?;
    check_revision(&current, Some(revision))?;
    let start = template::date(&current.starts_on)?;
    let end = template::date(&current.ends_on)?;
    let (state, last, started, finished, reason) = match (current.state.as_str(), action) {
        ("draft", "start") => {
            if clock.day > end {
                return Err("Дата окончания уже прошла. Измени черновик.".into());
            }
            ("active", None, Some(clock.now), None, "Запуск марафона")
        }
        ("active", "finish") if clock.day >= end => (
            "completed",
            Some(end),
            current.launched_at,
            Some(clock.now),
            "Завершение марафона",
        ),
        ("active", "end_early") if clock.day >= start && clock.day < end => {
            let reason = reason.unwrap_or("").trim();
            template::label(reason)?;
            (
                "ended_early",
                Some(clock.day),
                current.launched_at,
                Some(clock.now),
                reason,
            )
        }
        ("draft" | "active", "cancel") => {
            let reason = reason.unwrap_or("").trim();
            template::label(reason)?;
            (
                "cancelled",
                current.launched_at.map(|_| clock.day.min(end)),
                current.launched_at,
                Some(clock.now),
                reason,
            )
        }
        _ => return Err("Это действие недоступно для текущего состояния и даты".into()),
    };
    sql(db.execute("UPDATE marathons SET state=?2,counted_until=?3,launched_at=?4,finished_at=?5,revision=revision+1 WHERE id=?1",
        params![id,state,last.map(|day|day.to_string()),started,finished]))?;
    audit(
        db,
        id,
        clock.now,
        action,
        reason,
        (
            &json!(current),
            &json!(view(db, id, clock.zone.name(), clock.now)?),
        ),
    )
}

pub fn change(
    db: &mut Connection,
    command: Command,
    timezone: &str,
    now: i64,
) -> Result<String, String> {
    let clock = Clock::new(timezone, now)?;
    let tx = sql(db.transaction_with_behavior(TransactionBehavior::Immediate))?;
    let id = match command {
        Command::Save {
            id,
            revision,
            draft,
            reason,
        } => save(&tx, &clock, id, revision, *draft, reason.as_deref())?,
        Command::Transition {
            id,
            revision,
            action,
            reason,
        } => {
            transition(&tx, &clock, &id, revision, &action, reason.as_deref())?;
            if action == "finish" {
                analytics::reconcile_achievements(&tx, clock.day, now)?;
            }
            id
        }
        Command::Record {
            id,
            revision,
            objective,
            date,
            amount,
            reason,
        } => {
            let current = plan(&tx, &id)?;
            check_revision(&current, Some(revision))?;
            let local = template::date(&date)?;
            template::label(reason.trim())?;
            if current.state != "active"
                || local > clock.day
                || date < current.starts_on
                || date > current.ends_on
                || !(0. ..=1e12).contains(&amount)
            {
                return Err("Проверь дату или значение прогресса".into());
            }
            let exists:bool=sql(tx.query_row("SELECT EXISTS(SELECT 1 FROM marathon_objectives WHERE marathon_id=?1 AND id=?2 AND metric='manual')",
                params![id,objective],|r|r.get(0)))?;
            if !exists {
                return Err("У этой цели другой источник прогресса".into());
            }
            let previous: Option<f64> = sql(tx
                .query_row(
                    "SELECT amount FROM marathon_values WHERE objective_id=?1 AND date=?2",
                    params![objective, date],
                    |r| r.get(0),
                )
                .optional())?;
            sql(tx.execute("INSERT INTO marathon_values(objective_id,date,amount,recorded_at) VALUES(?1,?2,?3,?4)
               ON CONFLICT(objective_id,date) DO UPDATE SET amount=excluded.amount,recorded_at=excluded.recorded_at",params![objective,date,amount,now]))?;
            sql(tx.execute(
                "UPDATE marathons SET revision=revision+1 WHERE id=?1",
                [&id],
            ))?;
            audit(
                &tx,
                &id,
                now,
                "record",
                reason.trim(),
                (
                    &json!({"objective":objective,"date":date,"amount":previous}),
                    &json!({"objective":objective,"date":date,"amount":amount}),
                ),
            )?;
            id
        }
    };
    sql(tx.commit())?;
    Ok(id)
}
