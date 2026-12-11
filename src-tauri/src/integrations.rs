//! Portable policy and durable notification queue. The desktop adapter owns delivery.
mod scheduler;

pub use scheduler::{
    claim_due, claim_due_with_game, enqueue_focus, enqueue_test, finish_delivery, interact, Action,
    Delivery,
};

use crate::{
    planner::{new_id, rows, sql},
    template,
};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CloseBehavior {
    #[default]
    Ask,
    Tray,
    Exit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Approach,
    Start,
    End,
    Overdue,
    Goal,
    Study,
    Focus,
    EndDay,
    Custom,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Settings {
    pub notifications: bool,
    pub kinds: BTreeSet<Kind>,
    pub sound: bool,
    pub lead_minutes: u16,
    pub repeat_minutes: u16,
    pub snooze_minutes: u16,
    pub goals_at: u16,
    pub end_day_at: u16,
    pub quiet: bool,
    pub quiet_hours: Option<(u16, u16)>,
    pub allow_important: bool,
    pub game: bool,
    pub close_behavior: CloseBehavior,
    pub autostart: bool,
    pub autostart_tray: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            notifications: false,
            kinds: BTreeSet::from([
                Kind::Approach,
                Kind::Start,
                Kind::End,
                Kind::Overdue,
                Kind::Goal,
                Kind::Study,
                Kind::Focus,
                Kind::EndDay,
                Kind::Custom,
            ]),
            sound: true,
            lead_minutes: 5,
            repeat_minutes: 0,
            snooze_minutes: 10,
            goals_at: 18 * 60,
            end_day_at: 22 * 60,
            quiet: false,
            quiet_hours: None,
            allow_important: true,
            game: false,
            close_behavior: CloseBehavior::Ask,
            autostart: false,
            autostart_tray: true,
        }
    }
}

impl Settings {
    pub fn validate(&self) -> Result<(), String> {
        if self.lead_minutes > 1440
            || self.repeat_minutes > 1440
            || !(1..=1440).contains(&self.snooze_minutes)
            || self.goals_at >= 1440
            || self.end_day_at >= 1440
            || self
                .quiet_hours
                .is_some_and(|(from, to)| from >= 1440 || to >= 1440 || from == to)
        {
            return Err("Проверь время и интервалы напоминаний".into());
        }
        Ok(())
    }

    pub fn quiet_at(&self, minute: u16) -> bool {
        self.quiet
            || self.quiet_hours.is_some_and(|(from, to)| {
                if from < to {
                    (from..to).contains(&minute)
                } else {
                    minute >= from || minute < to
                }
            })
    }

    fn delivery_sound(
        &self,
        kind: Kind,
        important: bool,
        minute: u16,
        auto_game: Option<&crate::activity::GameAlerts>,
    ) -> Option<bool> {
        let quiet = self.quiet_at(minute);
        if !self.notifications
            || !self.kinds.contains(&kind)
            || quiet && !(important && self.allow_important)
        {
            return None;
        }
        if let Some(allowed) = auto_game {
            return (allowed.kinds.contains(&kind) || important && allowed.important)
                .then_some(false);
        }
        (!self.game || important && self.allow_important)
            .then_some(self.sound && !quiet && !self.game)
    }
}

pub fn settings(db: &Connection) -> Result<Settings, String> {
    Ok(sql(db
        .query_row(
            "SELECT value_json FROM settings WHERE key='integrations.windows'",
            [],
            |r| crate::planner::json_column(r, 0),
        )
        .optional())?
    .unwrap_or_default())
}

pub fn write_settings(db: &Connection, value: &Settings) -> Result<(), String> {
    value.validate()?;
    let data = serde_json::to_string(value).map_err(|error| error.to_string())?;
    sql(db.execute(
        "INSERT INTO settings(key,value_json) VALUES('integrations.windows',?1)
        ON CONFLICT(key) DO UPDATE SET value_json=excluded.value_json",
        [data],
    ))?;
    Ok(())
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct PersonalReminder {
    pub id: Option<String>,
    pub title: String,
    pub date: String,
    pub minute: u16,
    pub weekdays: u8,
    pub important: bool,
    pub enabled: bool,
}

pub fn personal(db: &Connection) -> Result<Vec<PersonalReminder>, String> {
    rows(
        db,
        "SELECT id,title,date,minute,weekdays,important,enabled
      FROM personal_reminders ORDER BY date,minute,id",
        [],
        |r| {
            Ok(PersonalReminder {
                id: Some(r.get(0)?),
                title: r.get(1)?,
                date: r.get(2)?,
                minute: r.get(3)?,
                weekdays: r.get(4)?,
                important: r.get(5)?,
                enabled: r.get(6)?,
            })
        },
    )
}

pub fn save_personal(db: &Connection, mut draft: PersonalReminder) -> Result<String, String> {
    template::label(draft.title.trim())?;
    template::date(&draft.date)?;
    if draft.minute >= 1440 || draft.weekdays > 127 {
        return Err("Проверь дату, время и дни недели".into());
    }
    let id = draft.id.take().map_or_else(|| new_id(db, "reminder"), Ok)?;
    sql(db.execute(
        "INSERT INTO personal_reminders VALUES(?1,?2,?3,?4,?5,?6,?7)
       ON CONFLICT(id) DO UPDATE SET title=excluded.title,date=excluded.date,minute=excluded.minute,
         weekdays=excluded.weekdays,important=excluded.important,enabled=excluded.enabled",
        params![
            id,
            draft.title.trim(),
            draft.date,
            draft.minute,
            draft.weekdays,
            draft.important,
            draft.enabled
        ],
    ))?;
    Ok(id)
}

pub fn delete_personal(db: &Connection, id: &str) -> Result<(), String> {
    sql(db.execute("DELETE FROM personal_reminders WHERE id=?1", [id]))?;
    Ok(())
}
