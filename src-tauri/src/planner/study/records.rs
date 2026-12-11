use super::timer::{Interval, Timer};
use super::{catalog, duration, new_id, rows, sql, text, Clock, Subject};
use chrono::{DateTime, Utc};
use chrono_tz::Tz;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeMap;

#[derive(Debug, Deserialize, Serialize)]
pub struct Details {
    seconds: Option<i64>,
    topic: Option<String>,
    notes: String,
    page_from: Option<u32>,
    page_to: Option<u32>,
}

pub(super) struct Entry {
    pub subject: Subject,
    pub task_id: Option<String>,
    pub planned: Option<i64>,
    pub started: i64,
    pub zone: Tz,
}

#[derive(Serialize)]
struct Record {
    id: String,
    day: String,
    started_at: i64,
    title: String,
    kind: String,
    source: String,
    run: Option<String>,
    task: Option<String>,
    planned_seconds: Option<i64>,
    revision: Option<i64>,
    #[serde(flatten)]
    details: Details,
}

#[derive(Serialize)]
struct Run {
    id: String,
    starts_on: Option<String>,
    finished_on: Option<String>,
    current: bool,
}

#[derive(Serialize)]
pub struct HistoryPage {
    entries: Vec<Record>,
    more: bool,
    runs: Vec<Run>,
}

pub fn history(db: &Connection, subject: &Subject, offset: u64) -> Result<HistoryPage, String> {
    if offset > 10_000_000 {
        return Err("Страница истории вне диапазона".into());
    }
    let runs = match subject {
        Subject::Learning { .. } => vec![],
        Subject::Reading { id } if offset == 0 => rows(
            db,
            "SELECT id,starts_on,finished_on,is_current FROM study_readings
            WHERE book_id=?1 ORDER BY is_current DESC,rowid DESC",
            [id],
            |r| {
                Ok(Run {
                    id: r.get(0)?,
                    starts_on: r.get(1)?,
                    finished_on: r.get(2)?,
                    current: r.get(3)?,
                })
            },
        )?,
        _ => vec![],
    };
    let actual = catalog::actual_sql();
    let query=match subject {
        Subject::Learning{..}=>"SELECT s.id,s.day,s.started_at,d.title,s.kind,s.source,NULL,t.title,
              m.planned_seconds,m.revision,s.topic,s.notes,NULL,NULL,
              {actual}
            FROM time_sessions s JOIN learning_directions d ON d.id=s.direction_id
            LEFT JOIN study_sessions m ON m.session_id=s.id LEFT JOIN tasks t ON t.id=s.task_id
            WHERE s.direction_id=?1 AND s.kind='learning' AND s.ended_at IS NOT NULL
            ORDER BY s.day DESC,s.started_at DESC,s.id LIMIT 41 OFFSET ?2",
        Subject::Reading{..}=>"SELECT coalesce(s.id,e.id),e.day,coalesce(s.started_at,0),b.title,'reading',coalesce(s.source,e.source),e.run_id,t.title,
            m.planned_seconds,m.revision,s.topic,coalesce(s.notes,''),e.page_from,e.page_to,
            CASE WHEN e.session_id IS NULL THEN e.seconds ELSE {actual} END
            FROM reading_entries e JOIN books b ON b.id=e.book_id LEFT JOIN time_sessions s ON s.id=e.session_id
            LEFT JOIN study_sessions m ON m.session_id=s.id LEFT JOIN tasks t ON t.id=s.task_id
            WHERE e.book_id=?1 ORDER BY e.day DESC,3 DESC,e.rowid DESC LIMIT 41 OFFSET ?2",
    };
    let query = query.replace("{actual}", &actual);
    let mut entries = rows(db, &query, params![subject.id(), offset], |r| {
        Ok(Record {
            id: r.get(0)?,
            day: r.get(1)?,
            started_at: r.get(2)?,
            title: r.get(3)?,
            kind: r.get(4)?,
            source: r.get(5)?,
            run: r.get(6)?,
            task: r.get(7)?,
            planned_seconds: r.get(8)?,
            revision: r.get(9)?,
            details: Details {
                topic: r.get(10)?,
                notes: r.get(11)?,
                page_from: r.get(12)?,
                page_to: r.get(13)?,
                seconds: r.get(14)?,
            },
        })
    })?;
    let more = entries.len() > 40;
    entries.truncate(40);
    Ok(HistoryPage {
        entries,
        more,
        runs,
    })
}

fn date(zone: Tz, at: i64) -> Result<String, String> {
    Ok(DateTime::<Utc>::from_timestamp(at, 0)
        .ok_or("Недопустимое время")?
        .with_timezone(&zone)
        .date_naive()
        .to_string())
}

fn split_days(zone: Tz, intervals: &[Interval]) -> Result<BTreeMap<String, i64>, String> {
    let mut days = BTreeMap::new();
    for &Interval { mut start, end } in intervals {
        while start < end {
            let day = date(zone, start)?;
            let mut next = end;
            if date(zone, end - 1)? != day {
                let mut same = start;
                while next - same > 1 {
                    let middle = (same + next) / 2;
                    if date(zone, middle)? == day {
                        same = middle;
                    } else {
                        next = middle;
                    }
                }
            }
            *days.entry(day).or_default() += next - start;
            start = next;
        }
    }
    Ok(days)
}

fn validate(db: &Connection, subject: &Subject, details: &Details) -> Result<(), String> {
    text(details.topic.as_deref().unwrap_or(""), 200)?;
    text(&details.notes, 4096)?;
    duration(details.seconds.filter(|n| *n != 0))?;
    match (subject, details.page_from, details.page_to) {
        (_, None, None) => Ok(()),
        (Subject::Reading { id }, Some(from), Some(to)) if to >= from => {
            let pages: Option<u32> =
                sql(db.query_row("SELECT pages FROM books WHERE id=?1", [id], |r| r.get(0)))?;
            if to > pages.unwrap_or(10_000_000) {
                return Err("Страница выходит за пределы книги".into());
            }
            Ok(())
        }
        _ => Err("Укажи обе страницы чтения и проверь их порядок".into()),
    }
}

fn confirm_intervals(
    db: &Connection,
    id: &str,
    intervals: &[Interval],
    other: Option<&Timer>,
) -> Result<(), String> {
    for interval in intervals {
        let overlap:bool=sql(db.query_row("SELECT EXISTS(SELECT 1 FROM session_segments x JOIN time_sessions s ON s.id=x.session_id
            WHERE x.ended_at IS NOT NULL AND x.started_at<?3 AND x.ended_at>?2 AND s.id<>?1 AND s.kind IN ('reading','learning')
            UNION ALL SELECT 1 FROM time_sessions s WHERE s.kind IN ('reading','learning') AND s.id<>?1
                AND s.started_at<?3 AND s.ended_at>?2 AND NOT EXISTS(SELECT 1 FROM session_segments x WHERE x.session_id=s.id))",
            params![id,interval.start,interval.end],|r|r.get(0)))?;
        if overlap
            || other.is_some_and(|t| {
                t.intervals
                    .iter()
                    .any(|a| a.start < interval.end && a.end > interval.start)
            })
        {
            return Err("Это время уже учтено в другом занятии или чтении. Проверь интервалы, чтобы избежать двойного учёта.".into());
        }
    }
    Ok(())
}

fn adjusted(
    mut ranges: Vec<Interval>,
    started: i64,
    requested: Option<i64>,
    now: i64,
) -> Result<Vec<Interval>, String> {
    if let Some(mut remaining) = requested {
        let anchor = ranges.last().map_or(started, |x| x.end);
        ranges.retain_mut(|x| {
            let take = (x.end - x.start).min(remaining);
            remaining -= take;
            x.end = x.start + take;
            take > 0
        });
        if remaining > 0 {
            let end = anchor.checked_add(remaining).ok_or("Недопустимое время")?;
            if end > now {
                return Err("Фактическое время не может заходить в будущее".into());
            }
            if let Some(last) = ranges.last_mut().filter(|x| x.end == anchor) {
                last.end = end;
            } else {
                ranges.push(Interval { start: anchor, end });
            }
        }
    }
    Ok(ranges)
}

struct Confirmed {
    id: String,
    entry: Entry,
    intervals: Vec<Interval>,
    details: Details,
    source: &'static str,
}

fn check_content(intervals: &[Interval], details: &Details) -> Result<(), String> {
    if intervals.is_empty()
        && !details
            .page_from
            .zip(details.page_to)
            .is_some_and(|(a, b)| b > a)
    {
        return Err("Укажи фактическое время или прочитанные страницы".into());
    }
    Ok(())
}

fn insert(
    db: &Connection,
    record: Confirmed,
    other: Option<&Timer>,
    now: i64,
) -> Result<String, String> {
    let Confirmed {
        id,
        entry,
        intervals,
        details,
        source,
    } = record;
    validate(db, &entry.subject, &details)?;
    check_content(&intervals, &details)?;
    confirm_intervals(db, &id, &intervals, other)?;
    let day = date(entry.zone, entry.started)?;
    if entry.started > now && intervals.is_empty() {
        return Err("Выбери фактическую дату и время".into());
    }
    if !sql(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM days WHERE date=?1)",
        [&day],
        |r| r.get::<_, bool>(0),
    ))? {
        let day_clock = Clock::new(entry.zone.name(), entry.started)?;
        if Clock::new(entry.zone.name(), now)?.day == day_clock.day {
            super::super::day::materialize(db, &day_clock, true)?;
        } else {
            super::super::day::insert_day(db, &day_clock, None)?;
        }
    }
    let (direction, run) = match &entry.subject {
        Subject::Learning { id } => (Some(id), None),
        Subject::Reading { id } => (None, Some(catalog::ensure_run(db, id)?)),
    };
    let end = intervals
        .last()
        .map_or(entry.started, |last| last.end.max(entry.started));
    sql(db.execute("INSERT INTO time_sessions(id,day,task_id,kind,started_at,ended_at,source,topic,notes,direction_id)
        VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",params![id,day,entry.task_id,entry.subject.kind(),entry.started,end,source,
        details.topic.as_deref().map(str::trim).filter(|s|!s.is_empty()),details.notes.trim(),direction]))?;
    sql(db.execute("INSERT INTO study_sessions(session_id,timezone,planned_seconds,run_id) VALUES(?1,?2,?3,?4)",
        params![id,entry.zone.name(),entry.planned,run]))?;
    write_intervals(db, &id, entry.zone, &intervals)?;
    if let (Subject::Reading { id: book }, Some(run)) = (&entry.subject, run) {
        sql(db.execute(
            "INSERT INTO reading_entries(id,book_id,session_id,day,page_from,page_to,source,run_id)
            VALUES(?1,?2,?1,?3,?4,?5,?6,?7)",
            params![
                id,
                book,
                day,
                details.page_from,
                details.page_to,
                source,
                run
            ],
        ))?;
        sql(db.execute(
            "UPDATE study_readings SET starts_on=min(coalesce(starts_on,?2),?2) WHERE id=?1",
            params![run, day],
        ))?;
        sql(db.execute(
            "UPDATE books SET status='reading' WHERE id=?1 AND status='planned'",
            [book],
        ))?;
        catalog::refresh_page(db, book, &run)?;
    }
    Ok(id)
}

fn write_intervals(
    db: &Connection,
    id: &str,
    zone: Tz,
    intervals: &[Interval],
) -> Result<(), String> {
    let mut segment = sql(db.prepare_cached(
        "INSERT INTO session_segments(id,session_id,started_at,ended_at) VALUES(?1,?2,?3,?4)",
    ))?;
    for (i, piece) in intervals.iter().enumerate() {
        sql(segment.execute(params![format!("{id}-{i}"), id, piece.start, piece.end]))?;
    }
    let mut slice = sql(db.prepare_cached("INSERT INTO study_session_days VALUES(?1,?2,?3)"))?;
    for (day, seconds) in split_days(zone, intervals)? {
        sql(slice.execute(params![id, day, seconds]))?;
    }
    Ok(())
}

pub(super) fn finish(
    db: &Connection,
    now: i64,
    timer: &Timer,
    details: Details,
) -> Result<String, String> {
    duration(details.seconds.filter(|n| *n != 0))?;
    let intervals = adjusted(timer.intervals.clone(), timer.started, details.seconds, now)?;
    let entry = Entry {
        subject: timer.subject.clone(),
        task_id: timer.task_id.clone(),
        planned: timer.planned_seconds,
        started: timer.started,
        zone: timer
            .timezone
            .parse()
            .map_err(|_| "Неизвестный часовой пояс")?,
    };
    insert(
        db,
        Confirmed {
            id: timer.id.clone(),
            entry,
            intervals,
            details,
            source: "timer",
        },
        None,
        now,
    )
}

pub(super) fn manual(
    db: &Connection,
    now: i64,
    entry: Entry,
    details: Details,
    timer: Option<&Timer>,
) -> Result<String, String> {
    duration(details.seconds.filter(|n| *n != 0))?;
    let intervals = adjusted(vec![], entry.started, details.seconds, now)?;
    insert(
        db,
        Confirmed {
            id: new_id(db, "study")?,
            entry,
            intervals,
            details,
            source: "user",
        },
        timer,
        now,
    )
}

pub(super) fn correct(
    db: &Connection,
    now: i64,
    id: &str,
    revision: i64,
    reason: &str,
    details: Details,
    timer: Option<&Timer>,
) -> Result<(), String> {
    crate::template::label(reason.trim())?;
    let (started,timezone,old_revision,direction,reading,old_topic,old_notes)=sql(db.query_row(
        "SELECT s.started_at,m.timezone,m.revision,s.direction_id,m.run_id,s.topic,s.notes FROM study_sessions m
         JOIN time_sessions s ON s.id=m.session_id WHERE s.id=?1",[id],|r|Ok((
            r.get::<_,i64>(0)?,r.get::<_,String>(1)?,r.get::<_,i64>(2)?,r.get::<_,Option<String>>(3)?,
            r.get::<_,Option<String>>(4)?,r.get::<_,Option<String>>(5)?,r.get::<_,String>(6)?
         ))).optional())?.ok_or("Запись недоступна для исправления")?;
    if revision != old_revision {
        return Err("Запись уже обновлена. Открой её заново.".into());
    }
    let reading = reading
        .map(|run| -> Result<_, String> {
            let (book, from, to) = sql(db.query_row(
                "SELECT book_id,page_from,page_to FROM reading_entries WHERE session_id=?1",
                [id],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, Option<u32>>(1)?,
                        r.get::<_, Option<u32>>(2)?,
                    ))
                },
            ))?;
            Ok((run, book, from, to))
        })
        .transpose()?;
    let subject = if let Some((_, book, ..)) = &reading {
        Subject::Reading { id: book.clone() }
    } else {
        Subject::Learning {
            id: direction.ok_or("Направление недоступно")?,
        }
    };
    validate(db, &subject, &details)?;
    let old=rows(db,"SELECT started_at,ended_at FROM session_segments WHERE session_id=?1 AND ended_at IS NOT NULL ORDER BY started_at,id",
        [id],|r|Ok(Interval{start:r.get(0)?,end:r.get(1)?}))?;
    let before = super::super::json_text(
        &json!({"intervals":old,"topic":old_topic,"notes":old_notes,
        "page_from":reading.as_ref().and_then(|r|r.2),"page_to":reading.as_ref().and_then(|r|r.3)}),
    )?;
    let intervals = adjusted(old, started, details.seconds, now)?;
    check_content(&intervals, &details)?;
    confirm_intervals(db, id, &intervals, timer)?;
    sql(db.execute("DELETE FROM session_segments WHERE session_id=?1", [id]))?;
    sql(db.execute("DELETE FROM study_session_days WHERE session_id=?1", [id]))?;
    write_intervals(
        db,
        id,
        timezone.parse().map_err(|_| "Неизвестный часовой пояс")?,
        &intervals,
    )?;
    sql(db.execute(
        "UPDATE time_sessions SET ended_at=?2,topic=?3,notes=?4 WHERE id=?1",
        params![
            id,
            intervals.last().map_or(started, |x| x.end.max(started)),
            details
                .topic
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty()),
            details.notes.trim()
        ],
    ))?;
    sql(db.execute(
        "UPDATE study_sessions SET revision=revision+1 WHERE session_id=?1",
        [id],
    ))?;
    sql(db.execute(
        "INSERT INTO study_session_edits VALUES(?1,?2,?3,?4,?5)",
        params![id, revision + 1, now, reason.trim(), before],
    ))?;
    if let Some((run, book, ..)) = reading {
        sql(db.execute(
            "UPDATE reading_entries SET page_from=?2,page_to=?3 WHERE session_id=?1",
            params![id, details.page_from, details.page_to],
        ))?;
        catalog::refresh_page(db, &book, &run)?;
    }
    Ok(())
}
