//! Versioned, data-only template exchange. Never executes code or creates history.
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Template {
    pub format: String,
    pub version: u32,
    pub name: String,
    pub rules: Rules,
    #[serde(default)]
    pub categories: Vec<Category>,
    pub schedules: Vec<Schedule>,
    #[serde(default)]
    pub goals: Vec<Goal>,
    #[serde(default)]
    pub learning: Vec<String>,
    #[serde(default)]
    pub books: Vec<Book>,
    #[serde(default)]
    pub marathons: Vec<Marathon>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rules {
    pub on_time: f64,
    pub late: f64,
    pub missed: f64,
    pub grace_minutes: u16,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Category {
    pub id: String,
    pub name: String,
    pub color: String,
    pub icon: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Schedule {
    pub name: String,
    pub weekdays: Vec<u8>,
    pub tasks: Vec<Task>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rules: Option<Rules>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Task {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub description: String,
    pub category: Option<String>,
    pub required: bool,
    pub start: Option<String>,
    pub end: Option<String>,
    #[serde(default)]
    pub end_day_offset: u8,
    pub duration_minutes: Option<u32>,
    pub once_on: Option<String>,
    pub active_from: Option<String>,
    pub active_until: Option<String>,
    #[serde(default)]
    pub point_event: bool,
    #[serde(default)]
    pub wake_day: bool,
    #[serde(default)]
    pub parallel: bool,
    pub grace_minutes: Option<u16>,
    #[serde(default)]
    pub subtasks: Vec<String>,
    #[serde(default)]
    pub reminders: Vec<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weekdays: Option<Vec<u8>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fold: Option<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Goal {
    pub id: String,
    pub title: String,
    pub kind: String,
    pub required: bool,
    pub target: Option<f64>,
    pub unit: Option<String>,
    #[serde(default = "empty_config")]
    pub config: serde_json::Value,
}
fn empty_config() -> serde_json::Value {
    serde_json::json!({})
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Book {
    pub title: String,
    pub author: Option<String>,
    pub pages: Option<u32>,
    pub current_page: Option<u32>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Marathon {
    pub title: String,
    pub starts_on: String,
    pub ends_on: String,
    pub target: f64,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub objectives: Vec<crate::planner::marathons::Objective>,
}

pub(crate) fn minute(value: &str) -> Result<u16, String> {
    let b = value.as_bytes();
    if b.len() != 5 || b[2] != b':' || ![b[0], b[1], b[3], b[4]].iter().all(u8::is_ascii_digit) {
        return Err("Time must be HH:MM".into());
    }
    let h = (b[0] - b'0') as u16 * 10 + (b[1] - b'0') as u16;
    let m = (b[3] - b'0') as u16 * 10 + (b[4] - b'0') as u16;
    if h > 23 || m > 59 {
        return Err("Invalid time".into());
    }
    Ok(h * 60 + m)
}
pub(crate) fn date(s: &str) -> Result<chrono::NaiveDate, String> {
    let d = chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d")
        .map_err(|_| "Invalid calendar date".to_string())?;
    if d.format("%Y-%m-%d").to_string() != s {
        return Err("Date must be YYYY-MM-DD".into());
    }
    Ok(d)
}
pub(crate) fn label(s: &str) -> Result<(), String> {
    if s.trim().is_empty() || s.len() > 4096 || s.contains('\0') {
        Err("Invalid text field".into())
    } else {
        Ok(())
    }
}
pub(crate) fn identifier(s: &str) -> Result<(), String> {
    if s.is_empty()
        || s.len() > 128
        || !s
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_".contains(&c))
    {
        Err("Invalid identifier".into())
    } else {
        Ok(())
    }
}
pub fn parse(input: &str) -> Result<Template, String> {
    if input.len() > 4 * 1024 * 1024 {
        return Err("Template exceeds 4 MiB".into());
    }
    let value: serde_json::Value = serde_json::from_str(input).map_err(|e| e.to_string())?;
    if matches!(value["version"].as_u64(), Some(1 | 2))
        && value["marathons"].as_array().is_some_and(|plans| {
            plans
                .iter()
                .any(|plan| plan.get("description").is_some() || plan.get("objectives").is_some())
        })
    {
        return Err("Marathon fields require template version 3".into());
    }
    if value["version"] == 1 {
        if let Some(schedules) = value["schedules"].as_array() {
            for schedule in schedules {
                if schedule.get("rules").is_some()
                    || schedule["tasks"].as_array().is_some_and(|tasks| {
                        tasks.iter().any(|task| {
                            ["weekdays", "color", "icon", "comment", "fold"]
                                .iter()
                                .any(|key| task.get(key).is_some())
                        })
                    })
                {
                    return Err("Field requires template version 2".into());
                }
            }
        }
    }
    let template: Template = serde_json::from_str(input).map_err(|e| e.to_string())?;
    validate(&template)?;
    Ok(template)
}
pub fn export(template: &Template) -> Result<String, String> {
    validate(template)?;
    let json = serde_json::to_string_pretty(template).map_err(|e| e.to_string())?;
    if json.len() > 4 * 1024 * 1024 {
        return Err("Export exceeds 4 MiB".into());
    }
    Ok(json)
}
pub fn validate(t: &Template) -> Result<(), String> {
    if t.format != "life-control-template" || ![1, 2, 3].contains(&t.version) {
        return Err("Unsupported template format/version".into());
    }
    label(&t.name)?;
    validate_rules(&t.rules)?;
    let mut categories = HashSet::new();
    for c in &t.categories {
        identifier(&c.id)?;
        label(&c.name)?;
        identifier(&c.icon)?;
        if !categories.insert(c.id.as_str())
            || c.color.len() != 7
            || !c.color.starts_with('#')
            || !c.color[1..].bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err("Invalid/duplicate category".into());
        }
    }
    let mut ids = HashSet::new();
    let mut names = HashSet::new();
    for s in &t.schedules {
        label(&s.name)?;
        if !names.insert(&s.name) {
            return Err("Duplicate schedule".into());
        }
        if let Some(rules) = &s.rules {
            if t.version == 1 {
                return Err("Schedule rules require version 2".into());
            }
            validate_rules(rules)?;
        }
        let mut days = HashSet::new();
        for d in &s.weekdays {
            if !(1..=7).contains(d) || !days.insert(d) {
                return Err("Invalid/duplicate weekday".into());
            }
        }
        for task in &s.tasks {
            identifier(&task.id)?;
            label(&task.title)?;
            if !ids.insert(&task.id) {
                return Err("Duplicate task id".into());
            }
            if task
                .category
                .as_ref()
                .is_some_and(|c| !categories.contains(c.as_str()))
            {
                return Err("Unknown category".into());
            }
            if task.end_day_offset > 1
                || task.grace_minutes.is_some_and(|n| n > 1440)
                || task.duration_minutes == Some(0)
            {
                return Err("Invalid task limits".into());
            }
            match (&task.start, &task.end) {
                (Some(a), Some(b)) => {
                    if u32::from(minute(b)?) + 1440 * u32::from(task.end_day_offset)
                        < u32::from(minute(a)?)
                    {
                        return Err("End before start".into());
                    }
                }
                (None, None) if task.end_day_offset == 0 && !task.point_event && !task.wake_day => {
                }
                _ => return Err("Incomplete time interval".into()),
            }
            for d in [&task.once_on, &task.active_from, &task.active_until]
                .into_iter()
                .flatten()
            {
                date(d)?;
            }
            if t.version == 1 && s.weekdays.is_empty() && task.once_on.is_none() {
                return Err("Task has no occurrence".into());
            }
            validate_task_extras(task, t.version)?;
            if task
                .active_from
                .as_ref()
                .zip(task.active_until.as_ref())
                .is_some_and(|(a, b)| b < a)
            {
                return Err("Invalid recurrence range".into());
            }
            if task.reminders.iter().any(|n| n.unsigned_abs() > 10080) {
                return Err("Invalid reminder offset".into());
            }
            for sub in &task.subtasks {
                label(sub)?;
            }
        }
    }
    let mut goals = HashSet::new();
    for g in &t.goals {
        identifier(&g.id)?;
        label(&g.title)?;
        if !goals.insert(&g.id)
            || !["check", "quantity", "duration", "composite"].contains(&g.kind.as_str())
            || !g.config.is_object()
            || g.target.is_some_and(|n| !n.is_finite() || n <= 0.)
            || (["quantity", "duration"].contains(&g.kind.as_str()) && g.target.is_none())
        {
            return Err("Invalid goal".into());
        }
        if t.version >= 2 {
            crate::planner::validate_goal(g)?;
        }
    }
    for s in &t.learning {
        label(s)?;
    }
    for b in &t.books {
        label(&b.title)?;
        if b.pages == Some(0) || b.pages.zip(b.current_page).is_some_and(|(a, b)| b > a) {
            return Err("Invalid book progress".into());
        }
    }
    for m in &t.marathons {
        label(&m.title)?;
        if date(&m.ends_on)? < date(&m.starts_on)?
            || !m.target.is_finite()
            || !(0.0..=100.0).contains(&m.target)
        {
            return Err("Invalid marathon".into());
        }
        if m.description.len() > 4096
            || m.description.contains('\0')
            || (t.version < 3 && (!m.description.is_empty() || !m.objectives.is_empty()))
        {
            return Err("Invalid marathon description or version".into());
        }
        for objective in &m.objectives {
            objective.validate()?;
            if objective.id.is_some() {
                return Err("Portable objectives do not use database IDs".into());
            }
            if let Some(id) = &objective.goal_id {
                let goal = t
                    .goals
                    .iter()
                    .find(|g| g.id == *id)
                    .ok_or("Unknown marathon goal")?;
                if (objective.metric == "goal_seconds" && goal.kind != "duration")
                    || (objective.metric == "goal_count"
                        && !matches!(goal.kind.as_str(), "quantity" | "composite"))
                {
                    return Err("Invalid marathon goal source".into());
                }
            }
        }
    }
    Ok(())
}

pub(crate) fn validate_rules(rules: &Rules) -> Result<(), String> {
    if crate::discipline(1, 0, 0, 1, [rules.on_time, rules.late, rules.missed]).is_none()
        || rules.grace_minutes > 1440
    {
        return Err("Invalid discipline rules".into());
    }
    Ok(())
}

pub(crate) fn weekdays_mask(days: &[u8]) -> Result<u8, String> {
    let mut mask = 0;
    for day in days {
        if !(1..=7).contains(day) || mask & (1 << (day - 1)) != 0 {
            return Err("Invalid/duplicate weekday".into());
        }
        mask |= 1 << (day - 1);
    }
    Ok(mask)
}

pub(crate) fn color(value: &str) -> bool {
    value.len() == 7 && value.starts_with('#') && value[1..].bytes().all(|b| b.is_ascii_hexdigit())
}

pub(crate) fn insert_task(
    db: &Connection,
    task: &Task,
    id: &str,
    schedule: &str,
    category: Option<&str>,
    mask: u8,
    position: i64,
) -> Result<(), String> {
    let start = task.start.as_deref().map(minute).transpose()?;
    let end = task.end.as_deref().map(minute).transpose()?;
    crate::planner::sql(db.execute(
        "INSERT INTO template_tasks(id,template_id,title,category,required,start_min,end_min,point_event,sleep,description,duration_minutes,end_day_offset,weekdays,once_on,active_from,active_until,parallel,grace_minutes,position,color,icon,comment,fold)
         VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21,?22,?23)",
        params![id,schedule,task.title,category,task.required,start,end,task.point_event,task.wake_day,task.description,task.duration_minutes,task.end_day_offset,mask,task.once_on,task.active_from,task.active_until,task.parallel,task.grace_minutes,position,task.color,task.icon,task.comment.as_deref().unwrap_or(""),task.fold.as_deref().unwrap_or("reject")],
    ))?;
    let mut sub = crate::planner::sql(db.prepare_cached(
        "INSERT INTO subtasks(id,template_task_id,title,position) VALUES(?1,?2,?3,?4)",
    ))?;
    for (index, title) in task.subtasks.iter().enumerate() {
        crate::planner::sql(sub.execute(params![
            format!("{id}-sub-{index}"),
            id,
            title,
            index as i64
        ]))?;
    }
    let mut reminder = crate::planner::sql(db.prepare_cached(
        "INSERT INTO reminders(id,template_task_id,offset_minutes) VALUES(?1,?2,?3)",
    ))?;
    for (index, offset) in task.reminders.iter().enumerate() {
        crate::planner::sql(reminder.execute(params![
            format!("{id}-reminder-{index}"),
            id,
            offset
        ]))?;
    }
    Ok(())
}

fn validate_task_extras(task: &Task, version: u32) -> Result<(), String> {
    if version == 1
        && (task.weekdays.is_some()
            || task.color.is_some()
            || task.icon.is_some()
            || task.comment.is_some()
            || task.fold.is_some())
    {
        return Err("Task fields require version 2".into());
    }
    if let Some(days) = &task.weekdays {
        if weekdays_mask(days)? == 0 && task.once_on.is_none() {
            return Err("Task has no occurrence".into());
        }
    }
    if let Some(icon) = &task.icon {
        identifier(icon)?;
    }
    if task.color.as_deref().is_some_and(|value| !color(value))
        || task.description.len() > 4096
        || task
            .comment
            .as_deref()
            .is_some_and(|text| text.len() > 4096 || text.contains('\0'))
        || task
            .fold
            .as_deref()
            .is_some_and(|fold| !["reject", "earlier", "later"].contains(&fold))
    {
        return Err("Invalid task appearance, text or time choice".into());
    }
    Ok(())
}
/// Atomic import of definitions only. Caller chooses a fresh namespace; collisions
/// fail the whole transaction. No replacement, merge, or execution history.
pub fn import(db: &mut Connection, input: &str, namespace: &str) -> Result<(), String> {
    use crate::planner::sql;
    identifier(namespace)?;
    let t = parse(input)?;
    let result = (|| -> Result<(), String> {
        let tx = sql(db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate))?;
        let rule = format!("{namespace}-rule");
        crate::planner::insert_rule(&tx, &rule, &t.rules)?;
        if t.version >= 2 {
            sql(tx.execute("INSERT OR IGNORE INTO settings(key,value_json)
                SELECT 'planner.default_rule',json_quote(?1)
                WHERE NOT EXISTS(SELECT 1 FROM planner_schedules) AND NOT EXISTS(SELECT 1 FROM goal_definitions)",[&rule]))?;
        }
        for c in &t.categories {
            sql(tx.execute(
                "INSERT INTO categories(id,name,color,icon) VALUES(?1,?2,?3,?4)",
                params![format!("{namespace}-{}", c.id), c.name, c.color, c.icon],
            ))?;
        }
        for (i, s) in t.schedules.iter().enumerate() {
            let tid = format!("{namespace}-schedule-{i}");
            let schedule_rule = if let Some(rules) = &s.rules {
                let id = format!("{tid}-rule");
                crate::planner::insert_rule(&tx, &id, rules)?;
                id
            } else {
                rule.clone()
            };
            sql(tx.execute("INSERT INTO template_versions VALUES(?1,?1,1,strftime('%Y-%m-%dT%H:%M:%fZ','now'),?2,?3)",params![tid,s.name,schedule_rule]))?;
            sql(tx.execute(
                "INSERT INTO planner_schedules(id,version_id) VALUES(?1,?1)",
                [&tid],
            ))?;
            let mask = weekdays_mask(&s.weekdays)?;
            for day in &s.weekdays {
                sql(tx.execute(
                    "INSERT OR IGNORE INTO planner_weekdays VALUES(?1,?2)",
                    params![day, tid],
                ))?;
            }
            for (position, task) in s.tasks.iter().enumerate() {
                let id = format!("{namespace}-{}", task.id);
                let category = task.category.as_ref().map(|c| format!("{namespace}-{c}"));
                let task_mask = task
                    .weekdays
                    .as_deref()
                    .map(weekdays_mask)
                    .transpose()?
                    .unwrap_or(mask);
                insert_task(
                    &tx,
                    task,
                    &id,
                    &tid,
                    category.as_deref(),
                    task_mask,
                    position as i64,
                )?;
                sql(tx.execute(
                    "INSERT INTO planner_task_heads VALUES(?1,?2,?1,?3,?4)",
                    params![id, tid, position as i64, category],
                ))?;
            }
        }
        for g in &t.goals {
            sql(tx.execute("INSERT INTO goal_definitions(id,title,kind,unit,target,required,config_json) VALUES(?1,?2,?3,?4,?5,?6,?7)",params![format!("{namespace}-{}",g.id),g.title,g.kind,g.unit,g.target,g.required,g.config.to_string()]))?;
        }
        for (i, title) in t.learning.iter().enumerate() {
            sql(tx.execute(
                "INSERT INTO learning_directions(id,title) VALUES(?1,?2)",
                params![format!("{namespace}-learning-{i}"), title],
            ))?;
        }
        for (i, b) in t.books.iter().enumerate() {
            sql(tx.execute(
                "INSERT INTO books(id,title,author,pages,current_page) VALUES(?1,?2,?3,?4,?5)",
                params![
                    format!("{namespace}-book-{i}"),
                    b.title,
                    b.author,
                    b.pages,
                    b.current_page
                ],
            ))?;
        }
        for (i, m) in t.marathons.iter().enumerate() {
            let id = format!("{namespace}-marathon-{i}");
            sql(tx.execute(
                "INSERT INTO marathons(id,title,starts_on,ends_on,target,description) VALUES(?1,?2,?3,?4,?5,?6)",
                params![
                    id,
                    m.title,
                    m.starts_on,
                    m.ends_on,
                    m.target,
                    m.description
                ],
            ))?;
            crate::planner::marathons::import_objectives(&tx, &id, namespace, &m.objectives)?;
        }
        sql(tx.execute("INSERT INTO audit_log(entity,entity_id,operation,at,reason,after_json) VALUES('template',?1,'import',unixepoch(),'Explicit template import',?2)",params![namespace,serde_json::to_string(&t).map_err(|error| error.to_string())?]))?;
        sql(tx.commit())
    })();
    result
}
