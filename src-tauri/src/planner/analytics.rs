//! Read models for statistics and calendar streaks.
use super::{day::Clock, rows, sql};
use crate::template;
use chrono::{Datelike, Days, Months, NaiveDate};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize, Serializer};
use std::collections::BTreeMap;

fn date_string<S: Serializer>(date: &NaiveDate, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.collect_str(date)
}

#[derive(Serialize, Clone, Copy)]
pub struct Range {
    #[serde(serialize_with = "date_string")]
    pub(super) from: NaiveDate,
    #[serde(serialize_with = "date_string")]
    pub(super) to: NaiveDate,
}

impl Range {
    pub(super) fn len(self) -> u64 {
        (self.to - self.from).num_days() as u64 + 1
    }
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Period {
    Today,
    Week,
    Month,
    Year,
    All,
    Custom { from: String, to: String },
}

impl Period {
    fn dates(self, db: &Connection, today: NaiveDate) -> Result<(Range, Option<Range>), String> {
        let year = today.year();
        let month = today.month();
        let fixed = |y, m, d| NaiveDate::from_ymd_opt(y, m, d).ok_or("Недопустимый диапазон");
        let year_start = || fixed(year, 1, 1);
        let month_start = || fixed(year, month, 1);
        let previous = |from: NaiveDate, to: NaiveDate| Some(Range { from, to });
        let pair = match self {
            Self::Today => (
                Range {
                    from: today,
                    to: today,
                },
                today.pred_opt().and_then(|d| previous(d, d)),
            ),
            Self::Week => {
                let from = today
                    .checked_sub_days(Days::new(u64::from(today.weekday().num_days_from_monday())))
                    .ok_or("Дата вне диапазона")?;
                (
                    Range { from, to: today },
                    from.checked_sub_days(Days::new(7))
                        .zip(today.checked_sub_days(Days::new(7)))
                        .and_then(|(a, b)| previous(a, b)),
                )
            }
            Self::Month | Self::Year => {
                let is_year = matches!(self, Self::Year);
                let from = if is_year {
                    year_start()?
                } else {
                    month_start()?
                };
                let span = Months::new(if is_year { 12 } else { 1 });
                (
                    Range { from, to: today },
                    from.checked_sub_months(span)
                        .zip(today.checked_sub_months(span))
                        .and_then(|(a, b)| previous(a, b)),
                )
            }
            Self::All => {
                let first: Option<String> = sql(db.query_row(
                    "SELECT min(date) FROM days WHERE date<=?1",
                    [today.to_string()],
                    |r| r.get(0),
                ))?;
                (
                    Range {
                        from: first
                            .as_deref()
                            .map(template::date)
                            .transpose()?
                            .unwrap_or(today),
                        to: today,
                    },
                    None,
                )
            }
            Self::Custom { from, to } => {
                let range = Range {
                    from: template::date(&from)?,
                    to: template::date(&to)?,
                };
                if range.from > range.to || range.to > today {
                    return Err("Проверь даты диапазона".into());
                }
                let days = Days::new(range.len());
                (
                    range,
                    range
                        .from
                        .checked_sub_days(days)
                        .zip(range.from.pred_opt())
                        .and_then(|(a, b)| previous(a, b)),
                )
            }
        };
        Ok(pair)
    }
}

#[derive(Serialize)]
pub struct Totals {
    pub(super) average: Option<f64>,
    pub(super) closed: u64,
    pub(super) successful: u64,
    pub(super) scored: u64,
    pub(super) with_target: u64,
    open: u64,
    missing: u64,
    zero: u64,
    unscored: u64,
    without_required: u64,
    pub(super) done: u64,
    pub(super) late: u64,
    pub(super) missed: u64,
    excused: u64,
    unfinished: u64,
}

pub(super) fn totals(
    db: &Connection,
    range: Range,
    custom_target: Option<f64>,
) -> Result<Totals, String> {
    let bounds = params![range.from.to_string(), range.to.to_string(), custom_target];
    sql(db.query_row(
        "WITH finished AS (
           SELECT avg(score) average,count(*) closed,count(score) scored,
             count(CASE WHEN score>=coalesce(?3,target_score) THEN 1 END) successful,
             count(CASE WHEN score IS NOT NULL AND coalesce(?3,target_score) IS NOT NULL THEN 1 END) with_target,
             count(CASE WHEN score=0 THEN 1 END) zero,
             count(CASE WHEN accountable=0 THEN 1 END) without_required
           FROM finalized_days WHERE date BETWEEN ?1 AND ?2
         ), day_count AS (
           SELECT count(*) days,count(CASE WHEN state='open' THEN 1 END) opened FROM days WHERE date BETWEEN ?1 AND ?2
         ), task_count AS (
           SELECT count(CASE WHEN status='done' THEN 1 END) done,count(CASE WHEN status='late' THEN 1 END) late,
                  count(CASE WHEN status='missed' THEN 1 END) missed,count(CASE WHEN status='excused' THEN 1 END) excused,
                  count(CASE WHEN status IN('pending','active','rescheduled') THEN 1 END) unfinished
           FROM tasks WHERE day BETWEEN ?1 AND ?2
         ) SELECT average,closed,scored,successful,with_target,zero,without_required,days,opened,
             done,late,missed,excused,unfinished FROM finished,day_count,task_count",
        bounds,|r| {let closed=r.get::<_,u64>(1)?;let scored=r.get::<_,u64>(2)?; Ok(Totals{
            average:r.get(0)?,closed,scored,successful:r.get(3)?,with_target:r.get(4)?,zero:r.get(5)?,
            without_required:r.get(6)?,missing:range.len().saturating_sub(r.get::<_,u64>(7)?),open:r.get(8)?,
            done:r.get(9)?,late:r.get(10)?,missed:r.get(11)?,excused:r.get(12)?,unfinished:r.get(13)?,unscored:closed-scored,
        })},
    ))
}

#[derive(Serialize)]
pub struct Bucket {
    #[serde(serialize_with = "date_string")]
    from: NaiveDate,
    #[serde(serialize_with = "date_string")]
    to: NaiveDate,
    score: Option<f64>,
    scored: u64,
    done: u64,
    late: u64,
    missed: u64,
    excused: u64,
    goals_done: u64,
    goals_total: u64,
}

fn empty_buckets(range: Range) -> (u64, Vec<Bucket>) {
    let step = range.len().div_ceil(96);
    let buckets = (0..range.len())
        .step_by(step as usize)
        .map(|offset| Bucket {
            from: range.from + Days::new(offset),
            to: range.from + Days::new((offset + step).min(range.len()) - 1),
            score: None,
            scored: 0,
            done: 0,
            late: 0,
            missed: 0,
            excused: 0,
            goals_done: 0,
            goals_total: 0,
        })
        .collect::<Vec<_>>();
    (step, buckets)
}

pub(super) fn trend(db: &Connection, range: Range) -> Result<Vec<Bucket>, String> {
    let (step, mut buckets) = empty_buckets(range);
    let parameters = params![range.from.to_string(), range.to.to_string(), step];
    for (index, score, count) in rows(
        db,
        "SELECT CAST((julianday(date)-julianday(?1))/?3 AS INTEGER),avg(score),count(score)
         FROM finalized_days WHERE date BETWEEN ?1 AND ?2 GROUP BY 1",
        parameters,
        |r| Ok((r.get::<_, usize>(0)?, r.get(1)?, r.get(2)?)),
    )? {
        buckets[index].score = score;
        buckets[index].scored = count;
    }
    for (index,done,late,missed,excused,goals_done,goals_total) in rows(db,
        "SELECT CAST((julianday(t.day)-julianday(?1))/?3 AS INTEGER),
           count(CASE WHEN t.status='done' THEN 1 END),count(CASE WHEN t.status='late' THEN 1 END),
           count(CASE WHEN t.status='missed' THEN 1 END),count(CASE WHEN t.status='excused' THEN 1 END),
           count(CASE WHEN g.id IS NOT NULL AND t.status IN('done','late') THEN 1 END),count(g.id)
         FROM tasks t LEFT JOIN goals g ON g.task_id=t.id WHERE t.day BETWEEN ?1 AND ?2 GROUP BY 1",parameters,
        |r|Ok((r.get::<_,usize>(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?,r.get(6)?)))? {
        let b=&mut buckets[index]; b.done=done;b.late=late;b.missed=missed;b.excused=excused;b.goals_done=goals_done;b.goals_total=goals_total;
    }
    Ok(buckets)
}

#[derive(Serialize)]
struct DayPoint {
    date: String,
    state: String,
    score: Option<f64>,
    target: Option<f64>,
}
fn heatmap(db: &Connection, range: Range) -> Result<Vec<DayPoint>, String> {
    let from = (range.to - Days::new(u64::from(range.to.day0()))).max(range.from);
    let found=rows(db,
        "SELECT d.date,d.state,f.score,f.target_score FROM days d LEFT JOIN finalized_days f ON f.date=d.date
         WHERE d.date BETWEEN ?1 AND ?2 ORDER BY d.date",params![from.to_string(),range.to.to_string()],
        |r|Ok(DayPoint{date:r.get(0)?,state:r.get(1)?,score:r.get(2)?,target:r.get(3)?}))?;
    let mut states = found.into_iter().peekable();
    Ok((0..Range { from, to: range.to }.len())
        .map(|offset| {
            let key = (from + Days::new(offset)).to_string();
            if states.peek().is_some_and(|entry| entry.date == key) {
                states.next().expect("peeked entry")
            } else {
                DayPoint {
                    date: key,
                    state: "missing".into(),
                    score: None,
                    target: None,
                }
            }
        })
        .collect())
}

#[derive(Serialize)]
struct Ranked {
    name: String,
    count: u64,
}
fn ranked(db: &Connection, range: Range, column: &str) -> Result<Vec<Ranked>, String> {
    let query = format!(
        "SELECT {column},count(*) FROM tasks WHERE day BETWEEN ?1 AND ?2 AND status='missed'
      AND {column} IS NOT NULL AND trim({column})<>'' GROUP BY 1 ORDER BY 2 DESC,1 LIMIT 15"
    );
    rows(
        db,
        &query,
        params![range.from.to_string(), range.to.to_string()],
        |r| {
            Ok(Ranked {
                name: r.get(0)?,
                count: r.get(1)?,
            })
        },
    )
}

#[derive(Serialize)]
struct CategoryTime {
    name: String,
    planned: Option<i64>,
    actual: Option<i64>,
    measured: u64,
    done: u64,
    late: u64,
    missed: u64,
    excused: u64,
}

// Segments take precedence over a recorded continuous session. Reading linked
// to a session is represented by that session exactly once.
pub(super) const LEGACY_SESSION_SECONDS: &str =
    "CASE WHEN EXISTS(SELECT 1 FROM session_segments x WHERE x.session_id=s.id)
      THEN (SELECT sum(max(0,ended_at-max(started_at,coalesce(previous_end,started_at)))) FROM (
        SELECT started_at,ended_at,max(ended_at) OVER (ORDER BY started_at,ended_at,id
          ROWS BETWEEN UNBOUNDED PRECEDING AND 1 PRECEDING) previous_end
        FROM session_segments WHERE session_id=s.id AND ended_at IS NOT NULL
      ))
      ELSE s.ended_at-s.started_at END";

fn session_facts() -> String {
    format!("SELECT d.day,s.kind,d.seconds,s.task_id,1 study
      FROM study_session_days d JOIN time_sessions s ON s.id=d.session_id WHERE d.day BETWEEN ?1 AND ?2
      UNION ALL SELECT s.day,s.kind,{LEGACY_SESSION_SECONDS} seconds,s.task_id,0 study
      FROM time_sessions s WHERE s.day BETWEEN ?1 AND ?2
        AND NOT EXISTS(SELECT 1 FROM study_sessions m WHERE m.session_id=s.id)")
}

const STUDY_TASK_HAS_TIME: &str = "EXISTS(SELECT 1 FROM time_sessions s
    JOIN study_session_days d ON d.session_id=s.id WHERE s.task_id=t.id)";

// A confirmed interval supersedes a second duration on the same scheduled task.
// Older category-only facts and unlinked reading entries remain reportable.
pub(super) fn study_time_sql() -> String {
    let session_facts = session_facts();
    format!("WITH session_facts AS ({session_facts}), recorded AS (
        SELECT f.day,f.kind,f.seconds FROM session_facts f WHERE kind IN ('learning','reading')
          AND seconds IS NOT NULL AND (f.study=1 OR NOT EXISTS(
            SELECT 1 FROM tasks t WHERE t.id=f.task_id AND t.actual_seconds IS NOT NULL
              AND t.category_name=CASE f.kind WHEN 'learning' THEN 'Обучение' ELSE 'Чтение' END
              AND t.day BETWEEN ?1 AND ?2))
        UNION ALL SELECT t.day,CASE t.category_name WHEN 'Обучение' THEN 'learning' ELSE 'reading' END,t.actual_seconds
          FROM tasks t WHERE t.day BETWEEN ?1 AND ?2 AND t.category_name IN ('Обучение','Чтение')
            AND t.actual_seconds IS NOT NULL AND NOT {STUDY_TASK_HAS_TIME}
        UNION ALL SELECT day,'reading',seconds FROM reading_entries WHERE day BETWEEN ?1 AND ?2
          AND session_id IS NULL AND seconds IS NOT NULL)")
}

pub(super) const GOAL_DURATION: &str = "coalesce(
    (SELECT sum(d.seconds) FROM time_sessions s JOIN study_session_days d ON d.session_id=s.id WHERE s.task_id=g.task_id),
    (SELECT sum(value) FROM (SELECT max(e.seconds) value FROM goal_entries e WHERE e.goal_id=g.id
        GROUP BY coalesce(e.session_id,e.id))))";

fn categories(db: &Connection, range: Range) -> Result<Vec<CategoryTime>, String> {
    let session_facts = session_facts();
    let query=format!("WITH session_facts AS ({session_facts}), facts AS (
        SELECT coalesce(t.category_name,'Без категории') category,
          CASE WHEN t.planned_start IS NOT NULL THEN t.planned_end-t.planned_start ELSE t.duration_minutes*60 END planned,
          CASE WHEN s.id IS NOT NULL THEN s.actual_wake-s.actual_bed
               WHEN NOT {STUDY_TASK_HAS_TIME} THEN t.actual_seconds END actual,t.status
        FROM tasks t LEFT JOIN sleep_entries s ON t.id=s.id WHERE t.day BETWEEN ?1 AND ?2
        UNION ALL
        SELECT CASE kind WHEN 'learning' THEN 'Обучение' WHEN 'reading' THEN 'Чтение' WHEN 'walking' THEN 'Ходьба'
          WHEN 'computer' THEN 'Компьютер' WHEN 'idle' THEN 'Простой' WHEN 'game' THEN 'Игры' ELSE 'Приложения' END,
          NULL,seconds,NULL FROM session_facts f WHERE seconds IS NOT NULL AND (f.study=1 OR NOT EXISTS(
            SELECT 1 FROM tasks t WHERE t.id=f.task_id AND t.actual_seconds IS NOT NULL AND t.day BETWEEN ?1 AND ?2))
        UNION ALL
        SELECT 'Чтение',NULL,seconds,NULL FROM reading_entries WHERE day BETWEEN ?1 AND ?2 AND session_id IS NULL AND seconds IS NOT NULL
      ) SELECT category,sum(planned),sum(actual),count(actual),count(CASE WHEN status='done' THEN 1 END),
        count(CASE WHEN status='late' THEN 1 END),count(CASE WHEN status='missed' THEN 1 END),
        count(CASE WHEN status='excused' THEN 1 END)
      FROM facts GROUP BY category ORDER BY sum(actual) DESC,category");
    rows(
        db,
        &query,
        params![range.from.to_string(), range.to.to_string()],
        |r| {
            Ok(CategoryTime {
                name: r.get(0)?,
                planned: r.get(1)?,
                actual: r.get(2)?,
                measured: r.get(3)?,
                done: r.get(4)?,
                late: r.get(5)?,
                missed: r.get(6)?,
                excused: r.get(7)?,
            })
        },
    )
}

#[derive(Serialize)]
struct Habit {
    key: String,
    title: String,
    kind: String,
    scheduled: u64,
    done: u64,
    amount: Option<f64>,
}
fn habits(db: &Connection, range: Range) -> Result<Vec<Habit>, String> {
    rows(db,&format!("SELECT coalesce('definition:'||g.definition_id,'name:'||t.title,'legacy:'||g.id),coalesce(d.title,t.title,'Цель'),g.kind,count(g.id),
      count(CASE WHEN t.status IN('done','late') THEN 1 END),
      sum(CASE WHEN g.kind='duration' THEN {GOAL_DURATION} WHEN g.kind='quantity' THEN
           (SELECT sum(value) FROM (SELECT max(e.amount) value FROM goal_entries e
                WHERE e.goal_id=g.id GROUP BY coalesce(e.session_id,e.id))) END)
      FROM goals g LEFT JOIN tasks t ON t.id=g.task_id LEFT JOIN goal_definitions d ON d.id=g.definition_id
      WHERE g.day BETWEEN ?1 AND ?2 GROUP BY 1,g.kind ORDER BY 2,3"),
      params![range.from.to_string(),range.to.to_string()],|r|Ok(Habit{key:r.get(0)?,title:r.get(1)?,kind:r.get(2)?,scheduled:r.get(3)?,done:r.get(4)?,amount:r.get(5)?}))
}

pub fn habit_trend(
    db: &Connection,
    from: &str,
    to: &str,
    key: &str,
    kind: &str,
) -> Result<Vec<Bucket>, String> {
    let range = Range {
        from: template::date(from)?,
        to: template::date(to)?,
    };
    if range.from > range.to || !matches!(kind, "check" | "quantity" | "duration" | "composite") {
        return Err("Проверь привычку и диапазон".into());
    }
    let (step, mut buckets) = empty_buckets(range);
    for (index,done,total) in rows(db,"SELECT CAST((julianday(g.day)-julianday(?1))/?3 AS INTEGER),
        count(CASE WHEN t.status IN('done','late') THEN 1 END),count(*)
      FROM goals g LEFT JOIN tasks t ON t.id=g.task_id WHERE g.day BETWEEN ?1 AND ?2 AND g.kind=?5
        AND coalesce('definition:'||g.definition_id,'name:'||t.title,'legacy:'||g.id)=?4 GROUP BY 1",
        params![from,to,step,key,kind],|r|Ok((r.get::<_,usize>(0)?,r.get(1)?,r.get(2)?)))?{
        buckets[index].goals_done=done;
        buckets[index].goals_total=total;
    }
    Ok(buckets)
}

#[derive(Serialize)]
struct SleepTotals {
    planned: u64,
    bed_known: u64,
    wake_known: u64,
    bed_on_time: u64,
    wake_on_time: u64,
    planned_seconds: Option<i64>,
    actual_seconds: Option<i64>,
}
fn sleep(db: &Connection, range: Range) -> Result<SleepTotals, String> {
    sql(db.query_row(
        "SELECT count(*),count(s.actual_bed),count(s.actual_wake),
          count(CASE WHEN s.actual_bed<=s.planned_bed+60*coalesce(t.grace_minutes,r.grace_minutes) THEN 1 END),
          count(CASE WHEN s.actual_wake<=s.planned_wake+60*coalesce(t.grace_minutes,r.grace_minutes) THEN 1 END),
          sum(s.planned_wake-s.planned_bed),sum(s.actual_wake-s.actual_bed)
         FROM sleep_entries s JOIN days d ON d.date=s.day JOIN discipline_rules r ON r.id=d.rule_id
         LEFT JOIN tasks t ON t.id=s.id WHERE s.day BETWEEN ?1 AND ?2",
        params![range.from.to_string(),range.to.to_string()],
        |r|Ok(SleepTotals{planned:r.get(0)?,bed_known:r.get(1)?,wake_known:r.get(2)?,bed_on_time:r.get(3)?,
            wake_on_time:r.get(4)?,planned_seconds:r.get(5)?,actual_seconds:r.get(6)?}),
    ))
}

#[derive(Serialize)]
struct StudyBucket {
    from: String,
    to: String,
    learning: Option<i64>,
    reading: Option<i64>,
}

#[derive(Serialize)]
struct StudyTotals {
    learning: Option<i64>,
    reading: Option<i64>,
    lessons: u64,
    readings: u64,
    pages: Option<u64>,
    finished_books: u64,
    topics: Vec<(String, u64)>,
    trend: Vec<StudyBucket>,
}

fn study(db: &Connection, range: Range) -> Result<StudyTotals, String> {
    let from = range.from.to_string();
    let to = range.to.to_string();
    let (step, buckets) = empty_buckets(range);
    let mut trend: Vec<_> = buckets
        .into_iter()
        .map(|b| StudyBucket {
            from: b.from.to_string(),
            to: b.to.to_string(),
            learning: None,
            reading: None,
        })
        .collect();
    let mut totals: BTreeMap<String, i64> = BTreeMap::new();
    for (index, kind, seconds) in rows(
        db,
        &format!(
            "{} SELECT CAST((julianday(day)-julianday(?1))/?3 AS INTEGER),
        kind,sum(seconds) FROM recorded GROUP BY 1,2",
            study_time_sql()
        ),
        params![from, to, step],
        |r| {
            Ok((
                r.get::<_, usize>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
            ))
        },
    )? {
        let item = &mut trend[index];
        if kind == "learning" {
            item.learning = Some(seconds);
        } else {
            item.reading = Some(seconds);
        }
        *totals.entry(kind).or_default() += seconds;
    }
    let (lessons,readings,pages,finished_books)=sql(db.query_row("SELECT
        (SELECT count(*) FROM time_sessions WHERE day BETWEEN ?1 AND ?2 AND kind='learning' AND ended_at IS NOT NULL),
        (SELECT count(*) FROM time_sessions WHERE day BETWEEN ?1 AND ?2 AND kind='reading' AND ended_at IS NOT NULL)
           +(SELECT count(*) FROM reading_entries WHERE day BETWEEN ?1 AND ?2 AND session_id IS NULL),
        (SELECT sum(e.page_to-e.page_from) FROM reading_entries e WHERE e.day BETWEEN ?1 AND ?2
           AND (e.session_id IS NULL OR e.id=(SELECT min(x.id) FROM reading_entries x WHERE x.session_id=e.session_id))),
        (SELECT count(DISTINCT book_id) FROM study_readings WHERE finished_on BETWEEN ?1 AND ?2)",
        params![from,to],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))))?;
    let topics=rows(db,"SELECT topic,count(*) FROM time_sessions
        WHERE day BETWEEN ?1 AND ?2 AND kind='learning' AND ended_at IS NOT NULL AND topic IS NOT NULL AND trim(topic)<>''
        GROUP BY topic ORDER BY 2 DESC,1 LIMIT 30",params![from,to],|r|Ok((r.get(0)?,r.get(1)?)))?;
    Ok(StudyTotals {
        learning: totals.get("learning").copied(),
        reading: totals.get("reading").copied(),
        lessons,
        readings,
        pages,
        finished_books,
        topics,
        trend,
    })
}

#[derive(Serialize)]
pub struct Report {
    range: Range,
    totals: Totals,
    previous: Option<(Range, Totals)>,
    trend: Vec<Bucket>,
    heatmap: Vec<DayPoint>,
    categories: Vec<CategoryTime>,
    missed_tasks: Vec<Ranked>,
    reasons: Vec<Ranked>,
    habits: Vec<Habit>,
    sleep: SleepTotals,
    study: StudyTotals,
}
pub fn report(db: &Connection, period: Period, timezone: &str, now: i64) -> Result<Report, String> {
    let today = Clock::new(timezone, now)?.day;
    let (range, previous) = period.dates(db, today)?;
    Ok(Report {
        range,
        totals: totals(db, range, None)?,
        previous: previous
            .map(|r| totals(db, r, None).map(|t| (r, t)))
            .transpose()?,
        trend: trend(db, range)?,
        heatmap: heatmap(db, range)?,
        categories: categories(db, range)?,
        missed_tasks: ranked(db, range, "title")?,
        reasons: ranked(db, range, "reason")?,
        habits: habits(db, range)?,
        sleep: sleep(db, range)?,
        study: study(db, range)?,
    })
}

pub(super) fn successful_dates(
    db: &Connection,
    range: Range,
    target: Option<f64>,
) -> Result<Vec<NaiveDate>, String> {
    let dates = rows(
        db,
        "SELECT date FROM finalized_days WHERE date BETWEEN ?1 AND ?2
        AND score>=coalesce(?3,target_score) ORDER BY date",
        params![range.from.to_string(), range.to.to_string(), target],
        |r| r.get::<_, String>(0),
    )?;
    dates.iter().map(|d| template::date(d)).collect()
}

pub(super) fn streaks(dates: &[NaiveDate], through: NaiveDate, today_is_open: bool) -> (u64, u64) {
    let (mut length, mut best, mut last) = (0, 0, None::<NaiveDate>);
    for &date in dates {
        length = if last.and_then(|date| date.succ_opt()) == Some(date) {
            length + 1
        } else {
            1
        };
        best = best.max(length);
        last = Some(date);
    }
    let current = if last == Some(through)
        || (today_is_open && last.is_some() && last == through.pred_opt())
    {
        length
    } else {
        0
    };
    (current, best)
}

#[derive(Serialize)]
pub struct Achievement {
    key: String,
    title: &'static str,
    earned_at: Option<i64>,
    active: bool,
}

pub fn achievements(
    db: &mut Connection,
    timezone: &str,
    now: i64,
) -> Result<Vec<Achievement>, String> {
    let today = Clock::new(timezone, now)?.day;
    let tx = sql(db.transaction_with_behavior(TransactionBehavior::Immediate))?;
    let values = reconcile_achievements(&tx, today, now)?;
    sql(tx.commit())?;
    Ok(values)
}

pub(super) fn reconcile_achievements(
    db: &Connection,
    today: NaiveDate,
    now: i64,
) -> Result<Vec<Achievement>, String> {
    let first = NaiveDate::from_ymd_opt(1, 1, 1).expect("constant date");
    let range = Range {
        from: first,
        to: today,
    };
    let counts = totals(db, range, None)?;
    let dates = successful_dates(db, range, None)?;
    let (_, best) = streaks(&dates, today, false);
    let marathons: u64 = sql(db.query_row(
        "SELECT count(*) FROM marathons WHERE state='completed'
        AND counted_until<=?1",
        [today.to_string()],
        |r| r.get(0),
    ))?;
    let (lesson, pages, book): (bool,bool,bool) = sql(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM time_sessions WHERE kind='learning' AND ended_at>started_at AND day<=?1),
           EXISTS(SELECT 1 FROM reading_entries WHERE page_to>page_from AND day<=?1),
           EXISTS(SELECT 1 FROM study_readings WHERE finished_on<=?1)",
        [today.to_string()],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))))?;
    let thresholds = [
        ("first-day", "Первый завершённый день", counts.closed >= 1),
        ("first-success", "Первый успешный день", !dates.is_empty()),
        ("streak-3", "3 успешных дня подряд", best >= 3),
        ("streak-7", "7 успешных дней подряд", best >= 7),
        ("streak-21", "21 успешный день подряд", best >= 21),
        ("days-30", "30 завершённых дней", counts.closed >= 30),
        (
            "first-marathon",
            "Первый завершённый марафон",
            marathons >= 1,
        ),
        (
            "tasks-100",
            "100 выполненных задач",
            counts.done + counts.late >= 100,
        ),
        (
            "tasks-1000",
            "1000 выполненных задач",
            counts.done + counts.late >= 1000,
        ),
        ("first-lesson", "Первое занятие", lesson),
        ("first-reading-pages", "Первые прочитанные страницы", pages),
        ("first-finished-book", "Первая прочитанная книга", book),
    ];
    let mut output = Vec::with_capacity(thresholds.len());
    for (key, title, active) in thresholds {
        let id = format!("local-{key}");
        let known: Option<(i64, bool)> = sql(db
            .query_row(
                "SELECT earned_at,valid FROM achievements WHERE id=?1",
                [&id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional())?;
        if let Some((_, previous)) = known {
            if previous != active {
                sql(db.execute(
                    "UPDATE achievements SET valid=?2 WHERE id=?1",
                    params![id, active],
                ))?;
            }
        } else if active {
            sql(db.execute(
                "INSERT INTO achievements(id,kind,earned_at,valid) VALUES(?1,?2,?3,1)",
                params![id, key, now],
            ))?;
        }
        output.push(Achievement {
            key: key.into(),
            title,
            earned_at: known.map(|v| v.0).or(active.then_some(now)),
            active,
        });
    }
    Ok(output)
}
