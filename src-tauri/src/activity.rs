//! Portable activity policy and intervals. Platform adapters supply coarse samples.
mod report;
pub use report::{report, ActivityReport};

use crate::{
    integrations::Kind,
    planner::{json_column, sql},
};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

const KEY: &str = "activity.monitor";
const MAX_SAMPLE_GAP_MS: i64 = 4_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Work,
    Game,
    #[default]
    Other,
}

impl Role {
    fn value(self) -> &'static str {
        match self {
            Self::Work => "work",
            Self::Game => "game",
            Self::Other => "other",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Category {
    pub name: String,
    pub role: Role,
    #[serde(default)]
    pub schedule_category: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct AppRule {
    pub executable: String,
    pub category: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct GameAlerts {
    pub important: bool,
    pub kinds: BTreeSet<Kind>,
}

impl Default for GameAlerts {
    fn default() -> Self {
        Self {
            important: true,
            kinds: BTreeSet::new(),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default)]
pub struct Config {
    pub enabled: bool,
    pub idle_seconds: u16,
    pub auto_game: bool,
    pub game_alerts: GameAlerts,
    pub categories: Vec<Category>,
    pub apps: Vec<AppRule>,
    pub exclusions: Vec<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            enabled: false,
            idle_seconds: 300,
            auto_game: false,
            game_alerts: GameAlerts::default(),
            categories: [
                ("Работа", Role::Work),
                ("Обучение", Role::Other),
                ("Игры", Role::Game),
                ("Развлечения", Role::Other),
                ("Общение", Role::Other),
            ]
            .into_iter()
            .map(|(name, role)| Category {
                name: name.into(),
                role,
                schedule_category: None,
            })
            .collect(),
            apps: Vec::new(),
            exclusions: Vec::new(),
        }
    }
}

pub fn executable(value: &str) -> Option<String> {
    let name = value.trim().to_lowercase();
    if name.chars().count() > 128
        || name.len() <= 4
        || !name.ends_with(".exe")
        || name
            .chars()
            .any(|c| c.is_control() || r#"\/:*?"<>|"#.contains(c))
    {
        return None;
    }
    Some(name)
}

impl Config {
    pub fn validate(mut self) -> Result<Self, String> {
        if !(15..=3600).contains(&self.idle_seconds)
            || self.categories.len() > 100
            || self.apps.len() > 256
            || self.exclusions.len() > 256
        {
            return Err("Проверь порог бездействия и число правил".into());
        }
        let mut labels = BTreeSet::new();
        for category in &mut self.categories {
            category.name = category.name.trim().to_string();
            if !(1..=64).contains(&category.name.chars().count())
                || category.name.chars().any(char::is_control)
                || !labels.insert(category.name.to_lowercase())
                || category
                    .schedule_category
                    .as_ref()
                    .is_some_and(|id| id.len() > 160 || id.chars().any(char::is_control))
            {
                return Err("Укажи уникальные названия категорий до 64 символов".into());
            }
        }
        let mut apps = BTreeSet::new();
        for rule in &mut self.apps {
            rule.executable =
                executable(&rule.executable).ok_or("Укажи имя файла с расширением .exe")?;
            if !self
                .categories
                .iter()
                .any(|category| category.name == rule.category)
                || !apps.insert(rule.executable.clone())
            {
                return Err("Выбери категорию и добавь каждое приложение один раз".into());
            }
        }
        for name in &mut self.exclusions {
            *name = executable(name).ok_or("Укажи имя файла с расширением .exe")?;
        }
        self.exclusions.sort_unstable();
        self.exclusions.dedup();
        Ok(self)
    }

    fn excluded(&self, name: &str) -> bool {
        self.exclusions.iter().any(|item| item == name)
    }

    fn category_for(&self, executable: &str) -> Option<&Category> {
        let rule = self
            .apps
            .iter()
            .find(|rule| rule.executable == executable)?;
        self.categories
            .iter()
            .find(|category| category.name == rule.category)
    }

    pub fn games(&self) -> impl Iterator<Item = &str> {
        self.apps
            .iter()
            .filter(|rule| {
                self.enabled
                    && self.auto_game
                    && !self.excluded(&rule.executable)
                    && self
                        .category_for(&rule.executable)
                        .is_some_and(|group| group.role == Role::Game)
            })
            .map(|rule| rule.executable.as_str())
    }

    fn classify(&self, sample: &Sample) -> Option<Observation> {
        if !self.enabled
            || !sample.foreground
            || sample
                .executable
                .as_deref()
                .is_some_and(|name| self.excluded(name))
        {
            return None;
        }
        if sample.idle_ms >= i64::from(self.idle_seconds) * 1000 {
            return Some(Observation::Idle);
        }
        Some(Observation::Active(sample.executable.as_ref().and_then(
            |name| {
                self.category_for(name).map(|category| Selected {
                    executable: name.clone(),
                    category: category.clone(),
                })
            },
        )))
    }
}

pub fn read_config(db: &Connection) -> Result<Config, String> {
    let value = sql(db
        .query_row(
            "SELECT value_json FROM settings WHERE key=?1",
            [KEY],
            |row| json_column(row, 0),
        )
        .optional())?;
    Ok(value.unwrap_or_default())
}

pub fn write_config(db: &Connection, value: &Config) -> Result<(), String> {
    let json = serde_json::to_string(value).map_err(|error| error.to_string())?;
    sql(db.execute(
        "INSERT INTO settings(key,value_json) VALUES(?1,?2)
        ON CONFLICT(key) DO UPDATE SET value_json=excluded.value_json",
        params![KEY, json],
    ))?;
    Ok(())
}

pub fn delete_history(db: &Connection) -> Result<(), String> {
    // Recoverable space is overwritten without touching any other history.
    let previous: i64 = sql(db.pragma_query_value(None, "secure_delete", |r| r.get(0)))?;
    sql(db.pragma_update(None, "secure_delete", "ON"))?;
    let result = sql(db.execute("DELETE FROM activity_intervals", []));
    let mode = match previous {
        1 => "ON",
        2 => "FAST",
        _ => "OFF",
    };
    let restored = sql(db.pragma_update(None, "secure_delete", mode));
    result.and(restored)?;
    Ok(())
}

pub struct Sample {
    pub at_ms: i64,
    pub tick_ms: u64,
    pub idle_ms: i64,
    pub foreground: bool,
    pub executable: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Selected {
    executable: String,
    category: Category,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Observation {
    Active(Option<Selected>),
    Idle,
}

struct Previous {
    at_ms: i64,
    tick_ms: u64,
    state: Option<Observation>,
}

struct Interval {
    start: i64,
    end: i64,
    state: Observation,
}

#[derive(Default)]
pub struct Recorder {
    previous: Option<Previous>,
    pending: Vec<Interval>,
}

impl Recorder {
    pub fn observe(&mut self, config: &Config, sample: Sample) {
        let state = config.classify(&sample);
        let current = Previous {
            at_ms: sample.at_ms,
            tick_ms: sample.tick_ms,
            state,
        };
        let Some(previous) = self.previous.replace(current) else {
            return;
        };
        let current = self.previous.as_ref().expect("sample just stored");
        let elapsed = current.at_ms.saturating_sub(previous.at_ms);
        let tick = current
            .tick_ms
            .checked_sub(previous.tick_ms)
            .and_then(|value| i64::try_from(value).ok());
        if !(1..=MAX_SAMPLE_GAP_MS).contains(&elapsed)
            || tick.is_none_or(|value| elapsed.abs_diff(value) > 250)
        {
            return;
        }
        let (Some(prior), Some(next)) = (previous.state, current.state.clone()) else {
            return;
        };
        let boundary = match (&prior, &next) {
            (Observation::Active(_), Observation::Idle) => {
                sample.at_ms - sample.idle_ms + i64::from(config.idle_seconds) * 1000
            }
            (Observation::Idle, Observation::Active(_)) => sample.at_ms - sample.idle_ms,
            _ => sample.at_ms,
        }
        .clamp(previous.at_ms, sample.at_ms);
        self.push(previous.at_ms, boundary, prior);
        self.push(boundary, sample.at_ms, next);
    }

    fn push(&mut self, start: i64, end: i64, state: Observation) {
        if start == end {
            return;
        }
        if let Some(last) = self.pending.last_mut() {
            if last.end == start && last.state == state {
                last.end = end;
                return;
            }
        }
        if self.pending.len() < 512 {
            self.pending.push(Interval { start, end, state });
        }
    }

    pub fn reset(&mut self) {
        self.previous = None;
        self.pending.clear();
    }

    pub fn break_interval(&mut self) {
        self.previous = None;
    }

    pub fn has_pending(&self) -> bool {
        !self.pending.is_empty()
    }

    pub fn flush(&mut self, db: &mut Connection) -> Result<(), String> {
        if self.pending.is_empty() {
            return Ok(());
        }
        let tx = sql(db.transaction_with_behavior(TransactionBehavior::Immediate))?;
        let mut last_end: i64 = sql(tx.query_row(
            "SELECT COALESCE(max(end_ms),0) FROM activity_intervals",
            [],
            |row| row.get(0),
        ))?;
        {
            let mut insert = sql(tx.prepare_cached(
                "INSERT INTO activity_intervals(start_ms,end_ms,state,executable,category,role) VALUES(?1,?2,?3,?4,?5,?6)"
            ))?;
            for item in &self.pending {
                let start = item.start.max(last_end);
                if item.end <= start {
                    continue;
                }
                let (state, exe, category, role) = match &item.state {
                    Observation::Active(Some(app)) => (
                        "active",
                        Some(app.executable.as_str()),
                        Some(app.category.name.as_str()),
                        Some(app.category.role.value()),
                    ),
                    Observation::Active(None) => ("active", None, None, None),
                    Observation::Idle => ("idle", None, None, None),
                };
                sql(insert.execute(params![start, item.end, state, exe, category, role]))?;
                last_end = item.end;
            }
        }
        sql(tx.commit())?;
        self.pending.clear();
        Ok(())
    }
}
