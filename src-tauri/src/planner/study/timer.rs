use super::{duration, sql, Clock, Subject, MAX_SECONDS};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};

/// Wall time anchors dated facts. The process token scopes the portable monotonic clock.
#[derive(Clone, Copy)]
pub struct Sample<'a> {
    pub process: &'a str,
    pub tick: i64,
    pub wall: i64,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub struct Focus {
    pub work_seconds: i64,
    pub rest_seconds: i64,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Pause,
    Resume,
    Rest,
    Work,
    Cancel,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Running,
    Paused,
    Recovery,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub(super) struct Interval {
    pub start: i64,
    pub end: i64,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct Timer {
    pub id: String,
    pub title: String,
    pub subject: Subject,
    pub task_id: Option<String>,
    pub planned_seconds: Option<i64>,
    pub focus: Option<Focus>,
    pub state: State,
    pub seconds: i64,
    pub phase_seconds: i64,
    pub rest: bool,
    pub(super) started: i64,
    pub(super) timezone: String,
    pub(super) intervals: Vec<Interval>,
    process: String,
    tick: i64,
    wall: i64,
    cursor: i64,
}

#[derive(Debug)]
pub(super) struct Start {
    pub id: String,
    pub title: String,
    pub subject: Subject,
    pub task_id: Option<String>,
    pub planned: Option<i64>,
    pub focus: Option<Focus>,
}

impl Timer {
    pub(super) fn start(draft: Start, clock: &Clock, sample: &Sample<'_>) -> Result<Self, String> {
        duration(draft.planned)?;
        if draft.focus.is_some_and(|f| {
            !(60..=14400).contains(&f.work_seconds) || !(60..=7200).contains(&f.rest_seconds)
        }) {
            return Err("Рабочий интервал от 1 до 240 мин, отдых от 1 до 120 мин".into());
        }
        Ok(Self {
            id: draft.id,
            title: draft.title,
            subject: draft.subject,
            task_id: draft.task_id,
            planned_seconds: draft.planned,
            focus: draft.focus,
            state: State::Running,
            seconds: 0,
            phase_seconds: 0,
            rest: false,
            started: sample.wall,
            timezone: clock.zone.name().into(),
            intervals: Vec::new(),
            process: sample.process.into(),
            tick: sample.tick,
            wall: sample.wall,
            cursor: sample.wall,
        })
    }

    fn phase_limit(&self) -> i64 {
        self.focus.map_or(MAX_SECONDS, |f| {
            if self.rest {
                f.rest_seconds
            } else {
                f.work_seconds
            }
        })
    }

    fn run(&mut self, sample: &Sample<'_>) -> Result<(), String> {
        if self.intervals.last().is_some_and(|x| x.end > sample.wall) {
            return Err("Часы показывают время до последнего подтверждённого отрезка. Проверь системное время или сохрани занятие с исправлением.".into());
        }
        if self.seconds >= MAX_SECONDS {
            return Err("Достигнут предел одной сессии. Сохрани занятие.".into());
        }
        self.process = sample.process.into();
        self.tick = sample.tick;
        self.wall = sample.wall;
        self.cursor = sample.wall;
        self.state = State::Running;
        Ok(())
    }

    pub(super) fn control(&mut self, action: Action, sample: &Sample<'_>) -> Result<(), String> {
        match action {
            Action::Pause if self.state == State::Running => self.state = State::Paused,
            Action::Resume
                if self.state != State::Running && self.phase_seconds < self.phase_limit() =>
            {
                self.run(sample)?
            }
            Action::Rest if self.focus.is_some() && !self.rest => {
                self.rest = true;
                self.phase_seconds = 0;
                self.run(sample)?;
            }
            Action::Work if self.focus.is_some() && self.rest => {
                self.rest = false;
                self.phase_seconds = 0;
                self.run(sample)?;
            }
            _ => return Err("Действие неприменимо к текущему состоянию таймера".into()),
        }
        Ok(())
    }

    /// A delayed checkpoint or a clock discontinuity confirms none of the gap.
    pub(super) fn advance(&mut self, sample: &Sample<'_>) -> bool {
        if self.state != State::Running {
            return false;
        }
        let tick_delta = sample.tick.saturating_sub(self.tick);
        let wall_delta = sample.wall.saturating_sub(self.wall);
        if sample.process != self.process
            || !(0..=45).contains(&tick_delta)
            || !(0..=45).contains(&wall_delta)
            || tick_delta.abs_diff(wall_delta) > 3
            || self.cursor.abs_diff(sample.wall) > 48
        {
            self.state = State::Recovery;
            return true;
        }
        if tick_delta == 0 {
            return false;
        }
        let credited = tick_delta
            .min(self.phase_limit() - self.phase_seconds)
            .min(MAX_SECONDS - self.seconds);
        if !self.rest && credited > 0 {
            let end = self.cursor + credited;
            if let Some(last) = self.intervals.last_mut().filter(|x| x.end == self.cursor) {
                last.end = end;
            } else {
                self.intervals.push(Interval {
                    start: self.cursor,
                    end,
                });
            }
            self.seconds += credited;
        }
        self.cursor += tick_delta;
        self.tick = sample.tick;
        self.wall = sample.wall;
        self.phase_seconds += credited;
        if self.phase_seconds >= self.phase_limit() || self.seconds >= MAX_SECONDS {
            self.state = State::Paused;
        }
        true
    }

    pub fn running(&self) -> bool {
        self.state == State::Running
    }
}

pub(super) fn load(db: &Connection) -> Result<Option<Timer>, String> {
    sql(db
        .query_row("SELECT data FROM study_timer WHERE singleton=1", [], |r| {
            super::super::json_column(r, 0)
        })
        .optional())
}

pub(super) fn save(db: &Connection, timer: Option<&Timer>) -> Result<(), String> {
    if let Some(timer) = timer {
        sql(db.execute("INSERT INTO study_timer VALUES(1,?1) ON CONFLICT(singleton) DO UPDATE SET data=excluded.data",
            [super::super::json_text(timer)?]))?;
    } else {
        sql(db.execute("DELETE FROM study_timer WHERE singleton=1", []))?;
    }
    Ok(())
}

pub(super) fn matching<'a>(
    timer: &'a mut Option<Timer>,
    id: &str,
) -> Result<&'a mut Timer, String> {
    timer
        .as_mut()
        .filter(|t| t.id == id)
        .ok_or_else(|| "Этот таймер уже закрыт или заменён".into())
}

pub fn current_timer(db: &Connection, sample: &Sample<'_>) -> Result<Option<Timer>, String> {
    let mut timer = load(db)?;
    if let Some(timer) = &mut timer {
        timer.advance(sample);
    }
    Ok(timer)
}

pub fn checkpoint(db: &mut Connection, sample: &Sample<'_>) -> Result<Option<Timer>, String> {
    let tx = sql(db.transaction_with_behavior(TransactionBehavior::Immediate))?;
    let mut timer = load(&tx)?;
    if let Some(active) = &mut timer {
        if active.advance(sample) {
            save(&tx, Some(active))?;
        }
    }
    sql(tx.commit())?;
    Ok(timer)
}
