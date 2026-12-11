//! Planner commands and portable definitions. The desktop shell supplies the clock.
pub mod analytics;
pub(crate) mod day;
pub mod history;
pub mod marathons;
pub mod study;

pub(crate) use day::validate_goal;
pub use day::{current_day, preview_day, DayAction, DayView};

use crate::template::{self, Category, Goal, Rules, Schedule, Task, Template};
use chrono::{Datelike, Days, NaiveDate};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};

pub(crate) fn sql<T>(result: rusqlite::Result<T>) -> Result<T, String> {
    result.map_err(|error| error.to_string())
}

pub(crate) fn rows<T>(
    db: &Connection,
    query: &str,
    parameters: impl rusqlite::Params,
    map: impl FnMut(&rusqlite::Row<'_>) -> rusqlite::Result<T>,
) -> Result<Vec<T>, String> {
    let mut statement = sql(db.prepare_cached(query))?;
    let mapped = sql(statement.query_map(parameters, map))?;
    sql(mapped.collect())
}

pub(crate) fn new_id(db: &Connection, prefix: &str) -> Result<String, String> {
    sql(db.query_row(
        "SELECT ?1 || '-' || lower(hex(randomblob(16)))",
        [prefix],
        |row| row.get(0),
    ))
}

pub(crate) fn insert_rule(db: &Connection, id: &str, rules: &Rules) -> Result<(), String> {
    template::validate_rules(rules)?;
    sql(db.execute(
        "INSERT INTO discipline_rules VALUES(?1,1,?2,?3,?4,?5,strftime('%Y-%m-%dT%H:%M:%fZ','now'))",
        params![id,rules.on_time,rules.late,rules.missed,rules.grace_minutes],
    ))?;
    Ok(())
}

fn rule(db: &Connection, id: &str) -> Result<Rules, String> {
    sql(db.query_row(
        "SELECT on_time,late,missed,grace_minutes FROM discipline_rules WHERE id=?1",
        [id],
        |r| {
            Ok(Rules {
                on_time: r.get(0)?,
                late: r.get(1)?,
                missed: r.get(2)?,
                grace_minutes: r.get(3)?,
            })
        },
    ))
}

fn preferred_rule(db: &Connection, fallback: &str) -> Result<String, String> {
    Ok(sql(db
        .query_row(
            "SELECT json_extract(value_json,'$') FROM settings WHERE key='planner.default_rule'",
            [],
            |r| r.get(0),
        )
        .optional())?
    .unwrap_or_else(|| fallback.to_owned()))
}

fn json_text<T: Serialize>(value: &T) -> Result<String, String> {
    serde_json::to_string(value).map_err(|error| error.to_string())
}

pub(crate) fn json_column<T: serde::de::DeserializeOwned>(
    row: &rusqlite::Row<'_>,
    index: usize,
) -> rusqlite::Result<T> {
    let text: String = row.get(index)?;
    serde_json::from_str(&text).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(
            index,
            rusqlite::types::Type::Text,
            Box::new(error),
        )
    })
}

#[derive(Serialize)]
pub struct Catalog {
    schedules: Vec<ScheduleEntry>,
    categories: Vec<Category>,
    goals: Vec<Goal>,
    rules: Rules,
}

#[derive(Serialize)]
pub struct ScheduleEntry {
    id: String,
    name: String,
    weekdays: Vec<u8>,
}

fn days_for(mask: u8) -> Vec<u8> {
    (1..=7).filter(|day| mask & (1 << (day - 1)) != 0).collect()
}

fn categories(db: &Connection) -> Result<Vec<Category>, String> {
    rows(
        db,
        "SELECT id,name,color,icon FROM categories WHERE archived=0 ORDER BY name,id",
        [],
        |row| {
            Ok(Category {
                id: row.get(0)?,
                name: row.get(1)?,
                color: row.get(2)?,
                icon: row.get(3)?,
            })
        },
    )
}

fn goal_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Goal> {
    Ok(Goal {
        id: row.get(0)?,
        title: row.get(1)?,
        kind: row.get(2)?,
        required: row.get(3)?,
        target: row.get(4)?,
        unit: row.get(5)?,
        config: json_column(row, 6)?,
    })
}
fn goal_definitions(db: &Connection) -> Result<Vec<Goal>, String> {
    rows(db,"SELECT id,title,kind,required,target,unit,config_json FROM goal_definitions WHERE archived=0 ORDER BY title,id",[],goal_row)
}

pub fn catalog(db: &Connection) -> Result<Catalog, String> {
    let schedules = rows(
        db,
        "SELECT s.id,COALESCE(NULLIF(v.name,''),v.kind),COALESCE(sum(1 << (w.weekday-1)),0)
         FROM planner_schedules s JOIN template_versions v ON v.id=s.version_id
         LEFT JOIN planner_weekdays w ON w.schedule_id=s.id WHERE s.archived=0
         GROUP BY s.id ORDER BY v.created_at,s.id",
        [],
        |r| {
            Ok(ScheduleEntry {
                id: r.get(0)?,
                name: r.get(1)?,
                weekdays: days_for(r.get(2)?),
            })
        },
    )?;
    Ok(Catalog {
        schedules,
        categories: categories(db)?,
        goals: goal_definitions(db)?,
        rules: rule(db, &preferred_rule(db, "standard-v1")?)?,
    })
}

fn schedule_version(db: &Connection, schedule: &str) -> Result<String, String> {
    sql(db
        .query_row(
            "SELECT version_id FROM planner_schedules WHERE id=?1 AND archived=0",
            [schedule],
            |r| r.get(0),
        )
        .optional())?
    .ok_or_else(|| "Шаблон уже удалён".into())
}

fn task_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Task> {
    let time = |index| -> rusqlite::Result<Option<String>> {
        Ok(row
            .get::<_, Option<u16>>(index)?
            .map(|n| format!("{:02}:{:02}", (n / 60) % 24, n % 60)))
    };
    let midnight = row.get::<_, Option<u16>>(6)? == Some(1440);
    Ok(Task {
        id: row.get(0)?,
        title: row.get(1)?,
        description: row.get(2)?,
        category: row.get(3)?,
        required: row.get(4)?,
        start: time(5)?,
        end: time(6)?,
        end_day_offset: if midnight { 1 } else { row.get(7)? },
        duration_minutes: row.get(8)?,
        once_on: row.get(9)?,
        active_from: row.get(10)?,
        active_until: row.get(11)?,
        point_event: row.get(12)?,
        wake_day: row.get(13)?,
        parallel: row.get(14)?,
        grace_minutes: row.get(15)?,
        weekdays: Some(days_for(row.get(16)?)),
        color: row.get(17)?,
        icon: row.get(18)?,
        comment: row.get::<_, Option<String>>(19)?.filter(|s| !s.is_empty()),
        fold: row.get(20)?,
        subtasks: json_column(row, 21)?,
        reminders: json_column(row, 22)?,
    })
}

pub fn schedule_tasks(db: &Connection, schedule: &str) -> Result<Vec<Task>, String> {
    schedule_version(db, schedule)?;
    rows(db,
        "SELECT h.id,t.title,t.description,h.category,t.required,t.start_min,t.end_min,t.end_day_offset,
         t.duration_minutes,t.once_on,t.active_from,t.active_until,t.point_event,t.sleep,t.parallel,t.grace_minutes,
         t.weekdays,t.color,t.icon,t.comment,t.fold,
         (SELECT json_group_array(title) FROM (SELECT title FROM subtasks WHERE template_task_id=t.id ORDER BY position,id)),
         (SELECT json_group_array(offset_minutes) FROM (SELECT offset_minutes FROM reminders WHERE template_task_id=t.id ORDER BY offset_minutes,id))
         FROM planner_task_heads h JOIN template_tasks t ON t.id=h.task_version
         WHERE h.schedule_id=?1 ORDER BY h.position,h.id",
        [schedule],task_from_row,
    )
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Change {
    SaveSchedule {
        id: Option<String>,
        name: String,
        weekdays: Vec<u8>,
    },
    CopySchedule {
        id: String,
        name: String,
    },
    DeleteSchedule {
        id: String,
    },
    SaveTask {
        schedule: String,
        task: Box<Task>,
    },
    DeleteTask {
        schedule: String,
        id: String,
    },
    ReorderTask {
        schedule: String,
        id: String,
        before: Option<String>,
    },
    SaveCategory {
        category: Category,
    },
    AddDefaultCategories,
    DeleteCategory {
        id: String,
        replacement: Option<String>,
    },
    SaveGoal {
        goal: Goal,
    },
    ArchiveGoal {
        id: String,
    },
    SaveRules {
        rules: Rules,
    },
    Day {
        action: Box<DayAction>,
    },
}

pub fn change(
    db: &mut Connection,
    command: Change,
    timezone: &str,
    now: i64,
) -> Result<Option<String>, String> {
    if let Change::Day { action } = command {
        return day::change(db, *action, timezone, now);
    }
    let tx = sql(db.transaction_with_behavior(TransactionBehavior::Immediate))?;
    let changed = match command {
        Change::SaveSchedule { id, name, weekdays } => {
            Some(save_schedule(&tx, id.as_deref(), &name, &weekdays)?)
        }
        Change::CopySchedule { id, name } => {
            let copy = save_schedule(&tx, None, &name, &[])?;
            let source_rule: String = sql(tx.query_row(
                "SELECT rule_id FROM template_versions WHERE id=?1",
                [schedule_version(&tx, &id)?],
                |r| r.get(0),
            ))?;
            set_schedule_rule(&tx, &copy, &source_rule)?;
            for mut task in schedule_tasks(&tx, &id)? {
                task.id.clear();
                write_head(&tx, &copy, task)?;
            }
            Some(copy)
        }
        Change::DeleteSchedule { id } => {
            schedule_version(&tx, &id)?;
            sql(tx.execute("DELETE FROM planner_weekdays WHERE schedule_id=?1", [&id]))?;
            sql(tx.execute("UPDATE planner_schedules SET archived=1 WHERE id=?1", [&id]))?;
            None
        }
        Change::SaveTask { schedule, task } => {
            validate_task(&tx, &task)?;
            guard_schedule_conflicts(&tx, &schedule, &task)?;
            Some(write_head(&tx, &schedule, *task)?)
        }
        Change::DeleteTask { schedule, id } => {
            sql(tx.execute(
                "DELETE FROM planner_task_heads WHERE schedule_id=?1 AND id=?2",
                params![schedule, id],
            ))?;
            None
        }
        Change::ReorderTask {
            schedule,
            id,
            before,
        } => {
            reorder(&tx, &schedule, &id, before.as_deref())?;
            None
        }
        Change::SaveCategory { category } => Some(save_category(&tx, category)?),
        Change::AddDefaultCategories => {
            for (name, color, icon) in [
                ("Работа", "#9162d8", "briefcase"),
                ("Обучение", "#5b78d5", "book"),
                ("Спорт", "#248d78", "heart"),
                ("Отдых", "#9276be", "moon"),
                ("Семья", "#b4598f", "heart"),
                ("Быт", "#a3733e", "calendar"),
                ("Здоровье", "#538b74", "heart"),
                ("Другое", "#7c7595", "star"),
            ] {
                let present: bool = sql(tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM categories WHERE name=?1 AND archived=0)",
                    [name],
                    |r| r.get(0),
                ))?;
                if !present {
                    save_category(
                        &tx,
                        Category {
                            id: String::new(),
                            name: name.into(),
                            color: color.into(),
                            icon: icon.into(),
                        },
                    )?;
                }
            }
            None
        }
        Change::DeleteCategory { id, replacement } => {
            if replacement.as_deref() == Some(&id) {
                return Err("Выбери другую категорию".into());
            }
            ensure_category(&tx, replacement.as_deref())?;
            sql(tx.execute(
                "UPDATE planner_task_heads SET category=?1 WHERE category=?2",
                params![replacement, id],
            ))?;
            sql(tx.execute("UPDATE categories SET archived=1 WHERE id=?1", [id]))?;
            None
        }
        Change::SaveGoal { goal } => Some(save_goal(&tx, goal, timezone, now)?),
        Change::ArchiveGoal { id } => {
            sql(tx.execute("UPDATE goal_definitions SET archived=1 WHERE id=?1", [id]))?;
            None
        }
        Change::SaveRules { rules } => {
            let id = new_id(&tx, "rules")?;
            insert_rule(&tx, &id, &rules)?;
            sql(tx.execute("INSERT INTO settings VALUES('planner.default_rule',?1) ON CONFLICT(key) DO UPDATE SET value_json=excluded.value_json",[json_text(&id)?]))?;
            None
        }
        Change::Day { .. } => unreachable!(),
    };
    sql(tx.commit())?;
    Ok(changed)
}

fn save_schedule(
    db: &Connection,
    id: Option<&str>,
    name: &str,
    days: &[u8],
) -> Result<String, String> {
    let name = name.trim();
    template::label(name)?;
    template::weekdays_mask(days)?;
    let duplicate:bool=sql(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM planner_schedules s JOIN template_versions v ON v.id=s.version_id
         WHERE s.archived=0 AND v.name=?1 AND s.id<>coalesce(?2,''))",params![name,id],|r|r.get(0),
    ))?;
    if duplicate {
        return Err("Шаблон с таким названием уже есть".into());
    }
    let id = if let Some(id) = id {
        let version = schedule_version(db, id)?;
        let (kind, number, rule_id, old_name): (String, i64, String, String) = sql(db.query_row(
            "SELECT kind,version,rule_id,name FROM template_versions WHERE id=?1",
            [version],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        ))?;
        if old_name != name {
            append_version(db, id, name, &kind, number + 1, &rule_id)?;
        }
        id.to_owned()
    } else {
        let id = new_id(db, "schedule")?;
        sql(db.execute("INSERT INTO template_versions VALUES(?1,?1,1,strftime('%Y-%m-%dT%H:%M:%fZ','now'),?2,'standard-v1')",params![id,name]))?;
        sql(db.execute(
            "INSERT INTO planner_schedules(id,version_id) VALUES(?1,?1)",
            [&id],
        ))?;
        id
    };
    sql(db.execute("DELETE FROM planner_weekdays WHERE schedule_id=?1", [&id]))?;
    for day in days {
        sql(db.execute("INSERT INTO planner_weekdays VALUES(?1,?2) ON CONFLICT(weekday) DO UPDATE SET schedule_id=excluded.schedule_id",params![day,id]))?;
    }
    Ok(id)
}

fn append_version(
    db: &Connection,
    schedule: &str,
    name: &str,
    kind: &str,
    number: i64,
    rule_id: &str,
) -> Result<(), String> {
    let version = new_id(db, "schedule-revision")?;
    sql(db.execute(
        "INSERT INTO template_versions VALUES(?1,?2,?3,strftime('%Y-%m-%dT%H:%M:%fZ','now'),?4,?5)",
        params![version, kind, number, name, rule_id],
    ))?;
    sql(db.execute(
        "UPDATE planner_schedules SET version_id=?1 WHERE id=?2",
        params![version, schedule],
    ))?;
    Ok(())
}

fn set_schedule_rule(db: &Connection, id: &str, rule_id: &str) -> Result<(), String> {
    let (kind, number, name): (String, i64, String) = sql(db.query_row(
        "SELECT kind,version,name FROM template_versions WHERE id=?1",
        [schedule_version(db, id)?],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    ))?;
    append_version(db, id, &name, &kind, number + 1, rule_id)
}

fn ensure_category(db: &Connection, id: Option<&str>) -> Result<(), String> {
    if let Some(id) = id {
        let active: bool = sql(db.query_row(
            "SELECT EXISTS(SELECT 1 FROM categories WHERE id=?1 AND archived=0)",
            [id],
            |r| r.get(0),
        ))?;
        if !active {
            return Err("Категория уже удалена".into());
        }
    }
    Ok(())
}

fn save_category(db: &Connection, mut category: Category) -> Result<String, String> {
    template::label(category.name.trim())?;
    template::identifier(&category.icon)?;
    if !template::color(&category.color) {
        return Err("Укажи цвет в формате #RRGGBB".into());
    }
    if category.id.is_empty() {
        category.id = new_id(db, "category")?;
        sql(db.execute(
            "INSERT INTO categories(id,name,color,icon) VALUES(?1,?2,?3,?4)",
            params![
                category.id,
                category.name.trim(),
                category.color,
                category.icon
            ],
        ))?;
    } else {
        ensure_category(db, Some(&category.id))?;
        sql(db.execute(
            "UPDATE categories SET name=?2,color=?3,icon=?4 WHERE id=?1",
            params![
                category.id,
                category.name.trim(),
                category.color,
                category.icon
            ],
        ))?;
    }
    Ok(category.id)
}

fn draft_for_validation(task: &Task, rules: Rules, categories: Vec<Category>) -> Template {
    Template {
        format: "life-control-template".into(),
        version: 2,
        name: "Schedule".into(),
        rules,
        categories,
        schedules: vec![Schedule {
            name: "Schedule".into(),
            weekdays: vec![],
            tasks: vec![task.clone()],
            rules: None,
        }],
        goals: vec![],
        learning: vec![],
        books: vec![],
        marathons: vec![],
    }
}

fn validate_task(db: &Connection, task: &Task) -> Result<(), String> {
    ensure_category(db, task.category.as_deref())?;
    let cats = if let Some(id) = &task.category {
        rows(
            db,
            "SELECT id,name,color,icon FROM categories WHERE id=?1",
            [id],
            |r| {
                Ok(Category {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    color: r.get(2)?,
                    icon: r.get(3)?,
                })
            },
        )?
    } else {
        vec![]
    };
    let mut draft = task.clone();
    if draft.id.is_empty() {
        draft.id = "new".into();
    }
    template::validate(&draft_for_validation(
        &draft,
        rule(db, "standard-v1")?,
        cats,
    ))?;
    if let (Some(a), Some(b)) = (&task.start, &task.end) {
        let duration = i32::from(template::minute(b)?) + i32::from(task.end_day_offset) * 1440
            - i32::from(template::minute(a)?);
        if (task.point_event && duration != 0)
            || (!task.point_event && !(1..=1440).contains(&duration))
        {
            return Err("Проверь время и длительность интервала".into());
        }
        if task.wake_day && task.end_day_offset == 0 {
            return Err("День пробуждения применяется только к ночному интервалу".into());
        }
    }
    Ok(())
}

fn write_head(db: &Connection, schedule: &str, mut task: Task) -> Result<String, String> {
    let schedule_version = schedule_version(db, schedule)?;
    let position = if task.id.is_empty() {
        task.id = new_id(db, "task")?;
        sql(db.query_row(
            "SELECT coalesce(max(position)+1,0) FROM planner_task_heads WHERE schedule_id=?1",
            [schedule],
            |r| r.get(0),
        ))?
    } else {
        sql(db
            .query_row(
                "SELECT position FROM planner_task_heads WHERE id=?1 AND schedule_id=?2",
                params![task.id, schedule],
                |r| r.get(0),
            )
            .optional())?
        .ok_or("Задача уже удалена")?
    };
    let version = new_id(db, "task-revision")?;
    let mask = task
        .weekdays
        .as_deref()
        .map(template::weekdays_mask)
        .transpose()?
        .unwrap_or(127);
    template::insert_task(
        db,
        &task,
        &version,
        &schedule_version,
        task.category.as_deref(),
        mask,
        position,
    )?;
    sql(db.execute("INSERT INTO planner_task_heads VALUES(?1,?2,?3,?4,?5)
        ON CONFLICT(id) DO UPDATE SET task_version=excluded.task_version,category=excluded.category",
        params![task.id,schedule,version,position,task.category]))?;
    Ok(task.id)
}

fn reorder(db: &Connection, schedule: &str, id: &str, before: Option<&str>) -> Result<(), String> {
    if before == Some(id) {
        return Ok(());
    }
    schedule_version(db, schedule)?;
    let mut ordered = rows(
        db,
        "SELECT id,position FROM planner_task_heads WHERE schedule_id=?1 ORDER BY position,id",
        [schedule],
        |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)),
    )?;
    let index = ordered
        .iter()
        .position(|(key, _)| key == id)
        .ok_or("Задача уже удалена")?;
    let moving = ordered.remove(index);
    let index = match before {
        Some(key) => ordered
            .iter()
            .position(|(x, _)| x == key)
            .ok_or("Цель перемещения уже удалена")?,
        None => ordered.len(),
    };
    ordered.insert(index, moving);
    let mut update =
        sql(db.prepare_cached("UPDATE planner_task_heads SET position=?1 WHERE id=?2"))?;
    for (next, (id, previous)) in ordered.iter().enumerate() {
        if next as i64 != *previous {
            sql(update.execute(params![next as i64, id]))?;
        }
    }
    Ok(())
}

fn applicable(task: &Task, day: NaiveDate) -> bool {
    let date = day.format("%Y-%m-%d").to_string();
    if let Some(once) = &task.once_on {
        return date == *once;
    }
    task.weekdays
        .as_ref()
        .is_none_or(|days| days.contains(&(day.weekday().number_from_monday() as u8)))
        && task.active_from.as_ref().is_none_or(|from| date >= *from)
        && task
            .active_until
            .as_ref()
            .is_none_or(|until| date <= *until)
}

fn calendar_intersection(a: &Task, b: &Task, shift: i32, allow_a: &[u8], allow_b: &[u8]) -> bool {
    let next =
        |day: NaiveDate, n: i32| day.checked_add_signed(chrono::TimeDelta::days(i64::from(n)));
    let matches = |a_day: NaiveDate, b_day: NaiveDate| {
        applicable(a, a_day)
            && applicable(b, b_day)
            && (a.once_on.is_some()
                || allow_a.contains(&(a_day.weekday().number_from_monday() as u8)))
            && (b.once_on.is_some()
                || allow_b.contains(&(b_day.weekday().number_from_monday() as u8)))
    };
    if let Some(day) = a.once_on.as_deref().and_then(|d| template::date(d).ok()) {
        return next(day, shift).is_some_and(|other| matches(day, other));
    }
    if let Some(day) = b.once_on.as_deref().and_then(|d| template::date(d).ok()) {
        return next(day, -shift).is_some_and(|other| matches(other, day));
    }
    let first = NaiveDate::from_ymd_opt(1, 1, 1).expect("constant date");
    let start = a
        .active_from
        .as_deref()
        .and_then(|d| template::date(d).ok())
        .unwrap_or(first);
    let other_start = b
        .active_from
        .as_deref()
        .and_then(|d| template::date(d).ok())
        .and_then(|d| next(d, -shift))
        .unwrap_or(first);
    (0..7)
        .filter_map(|n| start.max(other_start).checked_add_days(Days::new(n)))
        .any(|day| next(day, shift).is_some_and(|other| matches(day, other)))
}

fn window(task: &Task) -> Option<(i64, i64)> {
    let anchor = i64::from(task.wake_day) * 1440;
    let start = i64::from(template::minute(task.start.as_deref()?).ok()?) - anchor;
    let end = i64::from(template::minute(task.end.as_deref()?).ok()?)
        + i64::from(task.end_day_offset) * 1440
        - anchor;
    Some((start, end.max(start + 1)))
}

fn guard_schedule_conflicts(db: &Connection, schedule: &str, task: &Task) -> Result<(), String> {
    schedule_version(db, schedule)?;
    let Some(a) = window(task) else {
        return Ok(());
    };
    if task.parallel {
        return Ok(());
    }
    let own = assigned_days(db, schedule)?;
    let other_schedules = rows(
        db,
        "SELECT DISTINCT schedule_id FROM planner_weekdays WHERE schedule_id<>?1",
        [schedule],
        |r| r.get::<_, String>(0),
    )?;
    let every = days_for(127);
    for other in std::iter::once(schedule.to_owned()).chain(other_schedules) {
        let days = assigned_days(db, &other)?;
        // Detached schedules can be edited in advance without conflicting with active schedules.
        if other != schedule && own.is_empty() && task.once_on.is_none() {
            continue;
        }
        for candidate in schedule_tasks(db, &other)? {
            if candidate.id == task.id {
                continue;
            }
            let Some(b) = window(&candidate) else {
                continue;
            };
            for shift in -1..=1 {
                let offset = i64::from(shift) * 1440;
                let own_days = if own.is_empty() { &every } else { &own };
                let other_days = if days.is_empty() { &every } else { &days };
                if crate::rules::overlaps(a, (b.0 + offset, b.1 + offset))
                    && calendar_intersection(task, &candidate, shift, own_days, other_days)
                {
                    return Err(format!(
                        "Пересечение с задачей «{}». Измени время или разреши параллельность.",
                        candidate.title
                    ));
                }
            }
        }
    }
    Ok(())
}

fn assigned_days(db: &Connection, schedule: &str) -> Result<Vec<u8>, String> {
    rows(
        db,
        "SELECT weekday FROM planner_weekdays WHERE schedule_id=?1 ORDER BY weekday",
        [schedule],
        |r| r.get(0),
    )
}

fn save_goal(db: &Connection, mut goal: Goal, timezone: &str, now: i64) -> Result<String, String> {
    let is_new = goal.id.is_empty();
    if is_new {
        goal.id = new_id(db, "goal")?;
    }
    day::validate_goal(&goal)?;
    goal.title = goal.title.trim().to_owned();
    let modified = if is_new {
        sql(db.execute(
            "INSERT INTO goal_definitions(id,title,kind,unit,target,required,config_json)
            VALUES(?1,?2,?3,?4,?5,?6,?7)",
            params![
                goal.id,
                goal.title.trim(),
                goal.kind,
                goal.unit,
                goal.target,
                goal.required,
                json_text(&goal.config)?
            ],
        ))?
    } else {
        sql(db.execute("UPDATE goal_definitions SET title=?2,kind=?3,unit=?4,target=?5,required=?6,config_json=?7,version=version+1
            WHERE id=?1 AND archived=0",params![goal.id,goal.title.trim(),goal.kind,goal.unit,goal.target,goal.required,json_text(&goal.config)?]))?
    };
    if modified != 1 {
        return Err("Цель уже удалена".into());
    }
    if is_new {
        day::include_new_goal_today(db, timezone, now, &goal)?;
    }
    Ok(goal.id)
}

pub fn export(db: &Connection, selection: Option<&str>) -> Result<String, String> {
    let state = catalog(db)?;
    let mut categories = state.categories;
    let category_ids: std::collections::HashMap<_, _> = categories
        .iter_mut()
        .enumerate()
        .map(|(index, category)| {
            let id = format!("category-{index}");
            let old = std::mem::replace(&mut category.id, id.clone());
            (old, id)
        })
        .collect();
    let mut schedules = vec![];
    let mut names = std::collections::HashSet::new();
    let mut task_number = 0;
    for item in state
        .schedules
        .into_iter()
        .filter(|item| selection.is_none_or(|id| item.id == id))
    {
        let rule_id: String = sql(db.query_row(
            "SELECT rule_id FROM template_versions WHERE id=?1",
            [schedule_version(db, &item.id)?],
            |r| r.get(0),
        ))?;
        let mut name = item.name;
        if !names.insert(name.clone()) {
            let base = name.clone();
            let mut index = 2;
            while !names.insert(format!("{base} ({index})")) {
                index += 1;
            }
            name = format!("{base} ({index})");
        }
        let mut tasks = schedule_tasks(db, &item.id)?;
        for task in &mut tasks {
            task_number += 1;
            task.id = format!("task-{task_number}");
            task.category = task
                .category
                .take()
                .and_then(|id| category_ids.get(&id).cloned());
        }
        schedules.push(Schedule {
            name,
            weekdays: item.weekdays,
            tasks,
            rules: Some(rule(db, &preferred_rule(db, &rule_id)?)?),
        });
    }
    if selection.is_some() && schedules.is_empty() {
        return Err("Шаблон уже удалён".into());
    }
    let mut goals = state.goals;
    let mut learning = vec![];
    let mut books = vec![];
    let mut marathons = vec![];
    if selection.is_none() {
        goals.extend(rows(db,"SELECT id,title,kind,required,target,unit,config_json FROM goal_definitions d
            WHERE archived=1 AND EXISTS(SELECT 1 FROM marathon_objectives WHERE goal_id=d.id) ORDER BY title,id",[],goal_row)?);
        let aliases: std::collections::HashMap<_, _> = goals
            .iter_mut()
            .enumerate()
            .map(|(index, goal)| {
                let portable = format!("goal-{index}");
                (std::mem::replace(&mut goal.id, portable.clone()), portable)
            })
            .collect();
        learning = rows(
            db,
            "SELECT title FROM learning_directions WHERE archived=0 ORDER BY id",
            [],
            |row| row.get(0),
        )?;
        books = rows(
            db,
            "SELECT title,author,pages FROM books WHERE archived=0 ORDER BY id",
            [],
            |row| {
                Ok(template::Book {
                    title: row.get(0)?,
                    author: row.get(1)?,
                    pages: row.get(2)?,
                    current_page: None,
                })
            },
        )?;
        let plans = rows(
            db,
            "SELECT title,starts_on,ends_on,target,description,id FROM marathons ORDER BY id",
            [],
            |row| {
                Ok((
                    row.get::<_, String>(5)?,
                    template::Marathon {
                        title: row.get(0)?,
                        starts_on: row.get(1)?,
                        ends_on: row.get(2)?,
                        target: row.get(3)?,
                        description: row.get(4)?,
                        objectives: vec![],
                    },
                ))
            },
        )?;
        for (id, mut plan) in plans {
            plan.objectives = marathons::objectives(db, &id)?;
            for item in &mut plan.objectives {
                item.id = None;
                if let Some(goal) = item.goal_id.as_mut() {
                    *goal = aliases
                        .get(goal)
                        .cloned()
                        .ok_or("Связанная цель недоступна для экспорта")?;
                }
            }
            marathons.push(plan);
        }
    } else {
        goals.clear();
        let used: std::collections::HashSet<_> = schedules
            .iter()
            .flat_map(|schedule| {
                schedule
                    .tasks
                    .iter()
                    .filter_map(|task| task.category.as_deref())
            })
            .collect();
        categories.retain(|category| used.contains(category.id.as_str()));
    }
    template::export(&Template {
        format: "life-control-template".into(),
        version: if marathons
            .iter()
            .any(|plan| !plan.description.is_empty() || !plan.objectives.is_empty())
        {
            3
        } else {
            2
        },
        name: "Расписание".into(),
        rules: state.rules,
        categories,
        schedules,
        goals,
        learning,
        books,
        marathons,
    })
}
