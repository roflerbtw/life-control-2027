//! Portable education and reading facts. The host supplies wall and monotonic time.
mod catalog;
mod records;
mod timer;

use super::{day::Clock, new_id, rows, sql};
use crate::template;
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};

pub use catalog::{catalog, cover, Book, Catalog, Cover, Direction};
pub use records::{history, HistoryPage};
pub use timer::{checkpoint, current_timer, Sample, Timer};

const MAX_SECONDS: i64 = 7 * 86400;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Subject {
    Learning { id: String },
    Reading { id: String },
}

impl Subject {
    fn id(&self) -> &str {
        match self {
            Self::Learning { id } | Self::Reading { id } => id,
        }
    }

    fn kind(&self) -> &'static str {
        match self {
            Self::Learning { .. } => "learning",
            Self::Reading { .. } => "reading",
        }
    }

    fn title(&self, db: &Connection) -> Result<String, String> {
        let query = match self {
            Self::Learning { .. } => {
                "SELECT title FROM learning_directions WHERE id=?1 AND archived=0"
            }
            Self::Reading { .. } => "SELECT title FROM books WHERE id=?1 AND archived=0",
        };
        sql(db
            .query_row(query, [self.id()], |row| row.get(0))
            .optional())?
        .ok_or_else(|| "Открой активное направление или книгу".into())
    }
}

fn text(value: &str, max: usize) -> Result<(), String> {
    if value.chars().count() > max || value.contains('\0') {
        return Err(format!("Поле должно содержать не более {max} символов"));
    }
    Ok(())
}

fn duration(seconds: Option<i64>) -> Result<(), String> {
    if seconds.is_some_and(|s| !(1..=MAX_SECONDS).contains(&s)) {
        return Err("Укажи длительность от секунды до семи суток".into());
    }
    Ok(())
}

#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Command {
    SaveDirection {
        id: Option<String>,
        draft: Direction,
    },
    SaveBook {
        id: Option<String>,
        draft: Book,
        cover: Option<Cover>,
        remove_cover: bool,
    },
    Archive {
        subject: Subject,
        archived: bool,
    },
    Delete {
        subject: Subject,
    },
    Reread {
        id: String,
    },
    Link {
        template_id: Option<String>,
        task_id: Option<String>,
        subject: Option<Subject>,
    },
    Start {
        subject: Subject,
        task_id: Option<String>,
        planned_seconds: Option<i64>,
        focus: Option<timer::Focus>,
    },
    Control {
        id: String,
        action: timer::Action,
    },
    Finish {
        id: String,
        details: records::Details,
    },
    Log {
        subject: Subject,
        date: String,
        start: String,
        task_id: Option<String>,
        planned_seconds: Option<i64>,
        details: records::Details,
    },
    Correct {
        id: String,
        revision: i64,
        reason: String,
        details: records::Details,
    },
}

#[derive(Serialize)]
pub struct Change {
    id: Option<String>,
    timer: Option<Timer>,
}

pub fn change(
    db: &mut Connection,
    command: Command,
    timezone: &str,
    sample: &Sample<'_>,
) -> Result<Change, String> {
    let clock = Clock::new(timezone, sample.wall)?;
    let tx = sql(db.transaction_with_behavior(TransactionBehavior::Immediate))?;
    let mut timer = timer::load(&tx)?;
    if let Some(active) = &mut timer {
        active.advance(sample);
    }
    let mut id = None;
    let mut timer_changed = false;
    match command {
        Command::SaveDirection { id: key, draft } => {
            id = Some(catalog::save_direction(&tx, key, draft)?)
        }
        Command::SaveBook {
            id: key,
            draft,
            cover,
            remove_cover,
        } => {
            id = Some(catalog::save_book(
                &tx,
                &clock,
                key,
                draft,
                cover,
                remove_cover,
            )?);
        }
        Command::Archive { subject, archived } => {
            if archived {
                guard_subject(timer.as_ref(), &subject)?;
            }
            catalog::archive(&tx, &subject, archived)?;
        }
        Command::Delete { subject } => {
            guard_subject(timer.as_ref(), &subject)?;
            catalog::delete(&tx, &subject)?;
        }
        Command::Reread { id: key } => {
            let subject = Subject::Reading { id: key };
            guard_subject(timer.as_ref(), &subject)?;
            catalog::reread(&tx, &subject, &clock)?;
        }
        Command::Link {
            template_id,
            task_id,
            subject,
        } => {
            link(
                &tx,
                template_id.as_deref(),
                task_id.as_deref(),
                subject.as_ref(),
            )?;
        }
        Command::Start {
            subject,
            task_id,
            planned_seconds,
            focus,
        } => {
            if timer.is_some() {
                return Err("Уже есть занятие или чтение. Заверши его перед запуском другого таймера, чтобы не учесть время дважды.".into());
            }
            let title = subject.title(&tx)?;
            let planned = resolve_task(&tx, task_id.as_deref(), &subject, planned_seconds)?;
            let key = new_id(&tx, "study")?;
            id = Some(key.clone());
            timer = Some(Timer::start(
                timer::Start {
                    id: key,
                    title,
                    subject,
                    task_id,
                    planned,
                    focus,
                },
                &clock,
                sample,
            )?);
            timer_changed = true;
        }
        Command::Control { id, action } => {
            let active = timer::matching(&mut timer, &id)?;
            if matches!(action, timer::Action::Cancel) {
                timer = None;
            } else {
                active.control(action, sample)?;
            }
            timer_changed = true;
        }
        Command::Finish { id: key, details } => {
            let active = timer::matching(&mut timer, &key)?;
            id = Some(records::finish(&tx, sample.wall, active, details)?);
            timer = None;
            timer_changed = true;
        }
        Command::Log {
            subject,
            date,
            start,
            task_id,
            planned_seconds,
            details,
        } => {
            subject.title(&tx)?;
            let planned = resolve_task(&tx, task_id.as_deref(), &subject, planned_seconds)?;
            let started = clock.local(
                template::date(&date)?,
                template::minute(&start)?,
                crate::rules::AmbiguousTime::Reject,
            )?;
            let record = records::Entry {
                subject,
                task_id,
                planned,
                started,
                zone: clock.zone,
            };
            id = Some(records::manual(
                &tx,
                sample.wall,
                record,
                details,
                timer.as_ref(),
            )?);
        }
        Command::Correct {
            id: key,
            revision,
            reason,
            details,
        } => {
            records::correct(
                &tx,
                sample.wall,
                &key,
                revision,
                &reason,
                details,
                timer.as_ref(),
            )?;
            id = Some(key);
        }
    }
    if timer_changed {
        timer::save(&tx, timer.as_ref())?;
    }
    sql(tx.commit())?;
    Ok(Change { id, timer })
}

fn guard_subject(timer: Option<&Timer>, subject: &Subject) -> Result<(), String> {
    if timer.is_some_and(|t| t.subject.kind() == subject.kind() && t.subject.id() == subject.id()) {
        return Err("Сначала заверши или отмени открытый таймер".into());
    }
    Ok(())
}

#[derive(Serialize)]
pub struct ScheduleLink {
    subject: Subject,
    title: String,
}

fn linked(db: &Connection, key: &str, template: bool) -> Result<Option<ScheduleLink>, String> {
    let key_clause = if template {
        "l.template_id=?1"
    } else {
        "(l.task_id=?1 OR l.template_id=(SELECT study_template_head FROM tasks WHERE id=?1))"
    };
    let result = sql(db
        .query_row(
            &format!(
                "SELECT l.direction_id,l.book_id,coalesce(d.title,b.title)
        FROM study_task_links l LEFT JOIN learning_directions d ON d.id=l.direction_id
        LEFT JOIN books b ON b.id=l.book_id WHERE {key_clause} AND coalesce(d.archived,b.archived,0)=0
        ORDER BY l.task_id IS NULL LIMIT 1"
            ),
            [key],
            |r| {
                let subject = match (r.get::<_, Option<String>>(0)?,r.get::<_, Option<String>>(1)?) {
                    (Some(id),_) => Subject::Learning { id },
                    (_,Some(id)) => Subject::Reading { id },
                    _=>return Ok(None),
                };
                Ok(Some(ScheduleLink {
                    subject,
                    title: r.get(2)?,
                }))
            },
        )
        .optional())?;
    Ok(result.flatten())
}

pub fn schedule_link(
    db: &Connection,
    key: &str,
    template: bool,
) -> Result<Option<ScheduleLink>, String> {
    linked(db, key, template)
}

fn link(
    db: &Connection,
    template: Option<&str>,
    task: Option<&str>,
    subject: Option<&Subject>,
) -> Result<(), String> {
    let (column, id) = match (template, task) {
        (Some(id), None) => ("template_id", id),
        (None, Some(id)) => ("task_id", id),
        _ => return Err("Выбери задачу или шаблон задачи".into()),
    };
    sql(db.execute(
        &format!("DELETE FROM study_task_links WHERE {column}=?1"),
        [id],
    ))?;
    if let Some(subject) = subject {
        subject.title(db)?;
        let (direction, book) = match subject {
            Subject::Learning { id } => (Some(id), None),
            Subject::Reading { id } => (None, Some(id)),
        };
        sql(db.execute(
            &format!(
                "INSERT INTO study_task_links({column},direction_id,book_id) VALUES(?1,?2,?3)"
            ),
            params![id, direction, book],
        ))?;
    } else if task.is_some() && sql(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM tasks t JOIN study_task_links l ON l.template_id=t.study_template_head WHERE t.id=?1)",
        [id],|r|r.get::<_,bool>(0)))? {
        sql(db.execute("INSERT INTO study_task_links(task_id) VALUES(?1)",[id]))?;
    }
    Ok(())
}

fn resolve_task(
    db: &Connection,
    task: Option<&str>,
    subject: &Subject,
    planned: Option<i64>,
) -> Result<Option<i64>, String> {
    duration(planned)?;
    let Some(id) = task else {
        return Ok(planned);
    };
    let task_planned: Option<i64> = sql(db
        .query_row(
            "SELECT CASE
        WHEN planned_end>planned_start THEN planned_end-planned_start ELSE duration_minutes*60 END
        FROM tasks WHERE id=?1 AND NOT EXISTS(SELECT 1 FROM sleep_entries s WHERE s.id=tasks.id)
            AND NOT EXISTS(SELECT 1 FROM goals g WHERE g.task_id=tasks.id AND g.kind<>'duration')",
            [id],
            |r| r.get(0),
        )
        .optional())?
    .ok_or("Задача уже недоступна")?;
    if let Some(link) = linked(db, id, false)? {
        if link.subject.kind() != subject.kind() || link.subject.id() != subject.id() {
            return Err(
                "У задачи уже другое направление или книга. Измени связь в расписании.".into(),
            );
        }
    }
    Ok(planned.or(task_planned))
}

#[derive(Serialize)]
pub struct TaskChoice {
    id: String,
    title: String,
}

pub fn tasks(db: &Connection, date: &str) -> Result<Vec<TaskChoice>, String> {
    template::date(date)?;
    rows(
        db,
        "SELECT t.id,t.title FROM tasks t WHERE day=?1
        AND NOT EXISTS(SELECT 1 FROM goals g WHERE g.task_id=t.id AND g.kind<>'duration')
        AND NOT EXISTS(SELECT 1 FROM sleep_entries s WHERE s.id=t.id)
        ORDER BY planned_start IS NULL,planned_start,id",
        [date],
        |r| {
            Ok(TaskChoice {
                id: r.get(0)?,
                title: r.get(1)?,
            })
        },
    )
}
