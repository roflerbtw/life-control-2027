use crate::planner::{rows, sql};
use chrono::{Days, NaiveDate, TimeZone};
use chrono_tz::Tz;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

#[derive(Debug, Default, PartialEq, Eq, Serialize)]
pub struct Totals {
    pub active_ms: i64,
    pub idle_ms: i64,
    pub work_ms: i64,
    pub game_ms: i64,
}

#[derive(Debug, Serialize)]
struct Day {
    date: String,
    through: String,
    active_ms: i64,
    idle_ms: i64,
}

#[derive(Debug, Serialize)]
struct Group {
    name: String,
    ms: i64,
    schedule_category: Option<String>,
}

#[derive(Debug, Serialize)]
struct Segment {
    start_ms: i64,
    end_ms: i64,
    state: String,
    executable: Option<String>,
    category: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct ActivityReport {
    pub enabled: bool,
    pub current: Totals,
    pub previous: Totals,
    pub previous_from: String,
    pub previous_to: String,
    days: Vec<Day>,
    apps: Vec<Group>,
    categories: Vec<Group>,
    segments: Vec<Segment>,
    next_before: Option<i64>,
}

const PAGE_SIZE: usize = 40;
const CLIP: &str = "min(end_ms,?2)-max(start_ms,?1)";

fn date_boundary(day: NaiveDate, zone: Tz) -> Result<i64, String> {
    for minute in 0..1440 {
        let wall = day
            .and_hms_opt(minute / 60, minute % 60, 0)
            .ok_or("Недопустимая дата")?;
        if let Some(value) = zone.from_local_datetime(&wall).earliest() {
            return Ok(value.timestamp_millis());
        }
    }
    // Some historical timezone changes skipped a whole calendar day.
    let next = day.succ_opt().ok_or("Недопустимая дата")?;
    zone.from_local_datetime(&next.and_hms_opt(0, 0, 0).ok_or("Недопустимая дата")?)
        .earliest()
        .map(|value| value.timestamp_millis())
        .ok_or_else(|| "Недоступная граница дня".into())
}

fn totals(db: &Connection, start: i64, end: i64) -> Result<Totals, String> {
    sql(db.query_row(
        &format!(
            "SELECT
            coalesce(sum(CASE WHEN state='active' THEN {CLIP} ELSE 0 END),0),
            coalesce(sum(CASE WHEN state='idle' THEN {CLIP} ELSE 0 END),0),
            coalesce(sum(CASE WHEN role='work' THEN {CLIP} ELSE 0 END),0),
            coalesce(sum(CASE WHEN role='game' THEN {CLIP} ELSE 0 END),0)
            FROM activity_intervals WHERE end_ms>?1 AND start_ms<?2"
        ),
        params![start, end],
        |r| {
            Ok(Totals {
                active_ms: r.get(0)?,
                idle_ms: r.get(1)?,
                work_ms: r.get(2)?,
                game_ms: r.get(3)?,
            })
        },
    ))
}

fn grouped(
    db: &Connection,
    start: i64,
    end: i64,
    applications: bool,
    config: &super::Config,
) -> Result<Vec<Group>, String> {
    let column = if applications {
        "executable"
    } else {
        "category"
    };
    let mut groups = rows(
        db,
        &format!(
            "SELECT {column},sum({CLIP}) AS total FROM activity_intervals
         WHERE end_ms>?1 AND start_ms<?2 AND {column} IS NOT NULL GROUP BY {column}
         ORDER BY total DESC,{column}"
        ),
        params![start, end],
        |r| {
            Ok(Group {
                name: r.get(0)?,
                ms: r.get(1)?,
                schedule_category: None,
            })
        },
    )?;
    if !applications {
        let mut query = sql(db.prepare_cached("SELECT name FROM categories WHERE id=?1"))?;
        for group in &mut groups {
            if let Some(id) = config
                .categories
                .iter()
                .find(|item| item.name == group.name)
                .and_then(|item| item.schedule_category.as_ref())
            {
                group.schedule_category = sql(query.query_row([id], |r| r.get(0)).optional())?;
            }
        }
    }
    Ok(groups)
}

pub fn report(
    db: &Connection,
    zone: &str,
    from: &str,
    to: &str,
    before: Option<i64>,
) -> Result<ActivityReport, String> {
    let date =
        |value| NaiveDate::parse_from_str(value, "%Y-%m-%d").map_err(|_| "Проверь даты периода");
    let from = date(from)?;
    let to = date(to)?;
    let length = (to - from).num_days() + 1;
    if length <= 0 {
        return Err("Дата окончания должна быть не раньше начала".into());
    }
    let zone = zone.parse::<Tz>().map_err(|_| "Неизвестный часовой пояс")?;
    let previous_from = from
        .checked_sub_days(Days::new(length as u64))
        .ok_or("Недопустимая дата")?;
    let mut buckets = Vec::new();
    let mut current = date_boundary(from, zone)?;
    let start = current;
    let stride = ((length as u64).div_ceil(90)).max(1);
    for offset in (0..length as u64).step_by(stride as usize) {
        let day = from
            .checked_add_days(Days::new(offset))
            .ok_or("Недопустимая дата")?;
        let last = day
            .checked_add_days(Days::new((length as u64 - offset).min(stride) - 1))
            .ok_or("Недопустимая дата")?;
        let end = date_boundary(last.succ_opt().ok_or("Недопустимая дата")?, zone)?;
        buckets.push((day.to_string(), current, end, last.to_string()));
        current = end;
    }
    let end = current;
    let bounds = serde_json::to_string(&buckets).map_err(|error| error.to_string())?;
    let days = rows(db,
        "WITH buckets AS (
           SELECT json_extract(value,'$[0]') AS day,
                  json_extract(value,'$[1]') AS lo,
                  json_extract(value,'$[2]') AS hi,
                  json_extract(value,'$[3]') AS through FROM json_each(?1)
        )
        SELECT b.day,b.through,
          coalesce(sum(CASE WHEN a.state='active' THEN min(a.end_ms,b.hi)-max(a.start_ms,b.lo) ELSE 0 END),0),
          coalesce(sum(CASE WHEN a.state='idle' THEN min(a.end_ms,b.hi)-max(a.start_ms,b.lo) ELSE 0 END),0)
        FROM buckets b LEFT JOIN activity_intervals a ON a.end_ms>b.lo AND a.start_ms<b.hi
        GROUP BY b.day,b.through ORDER BY b.day",
        [bounds], |r| Ok(Day { date: r.get(0)?, through:r.get(1)?, active_ms:r.get(2)?, idle_ms:r.get(3)? }))?;
    let mut segments = rows(
        db,
        "SELECT max(start_ms,?1),min(end_ms,?2),state,executable,category
         FROM activity_intervals WHERE end_ms>?1 AND start_ms<?2 AND start_ms<?3
         ORDER BY start_ms DESC LIMIT ?4",
        params![start, end, before.unwrap_or(end), PAGE_SIZE as i64 + 1],
        |r| {
            Ok(Segment {
                start_ms: r.get(0)?,
                end_ms: r.get(1)?,
                state: r.get(2)?,
                executable: r.get(3)?,
                category: r.get(4)?,
            })
        },
    )?;
    let next_before = if segments.len() > PAGE_SIZE {
        segments.truncate(PAGE_SIZE);
        segments.last().map(|row| row.start_ms)
    } else {
        None
    };
    let config = super::read_config(db)?;
    Ok(ActivityReport {
        enabled: config.enabled,
        current: totals(db, start, end)?,
        previous: totals(db, date_boundary(previous_from, zone)?, start)?,
        previous_from: previous_from.to_string(),
        previous_to: from.pred_opt().ok_or("Недопустимая дата")?.to_string(),
        days,
        apps: grouped(db, start, end, true, &config)?,
        categories: grouped(db, start, end, false, &config)?,
        segments,
        next_before,
    })
}
