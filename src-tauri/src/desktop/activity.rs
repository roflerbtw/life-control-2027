use super::{activity_windows, database, report_error, string_error, Desktop};
use life_control_core::activity::{self, ActivityReport, Config, GameAlerts, Recorder};
use serde::Serialize;
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender},
        Mutex, OnceLock,
    },
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Manager};

const SAMPLE: Duration = Duration::from_secs(1);
const FLUSH: Duration = Duration::from_secs(30);
const GAMES: Duration = Duration::from_secs(10);
const GAME_SAMPLE: Duration = Duration::from_secs(2);
const GAME_FLUSH: Duration = Duration::from_secs(60);

pub(super) struct Controller {
    runtime: Mutex<Runtime>,
    worker: OnceLock<SyncSender<()>>,
    automatic: AtomicBool,
}

struct Runtime {
    config: Config,
    recorder: Recorder,
    probe: activity_windows::Probe,
    last_write: Instant,
    games_checked: Option<Instant>,
}

impl Controller {
    pub fn new(config: Config) -> Self {
        Self {
            runtime: Mutex::new(Runtime {
                config,
                recorder: Recorder::default(),
                probe: activity_windows::Probe::default(),
                last_write: Instant::now(),
                games_checked: None,
            }),
            worker: OnceLock::new(),
            automatic: AtomicBool::new(false),
        }
    }

    fn ready(&self, app: &AppHandle) {
        let enabled = self
            .runtime
            .lock()
            .is_ok_and(|runtime| runtime.config.enabled);
        if enabled {
            self.worker.get_or_init(|| {
                let (sender, receiver) = mpsc::sync_channel(1);
                let handle = app.clone();
                std::thread::spawn(move || worker(handle, receiver));
                sender
            });
        }
        if let Some(worker) = self.worker.get() {
            let _ = worker.try_send(());
        }
    }
}

fn announce_activity(app: &AppHandle, enabled: bool) {
    if let Some(tray) = app.tray_by_id("life-control") {
        let text = if enabled {
            "LIFE CONTROL 2027 · Мониторинг включён"
        } else {
            "LIFE CONTROL 2027"
        };
        let _ = tray.set_tooltip(Some(text));
    }
    let _ = app.emit("activity-enabled", enabled);
}

pub(super) fn ready(app: &AppHandle, enabled: bool) {
    app.state::<Desktop>().activity.ready(app);
    if enabled {
        announce_activity(app, true);
    }
}

fn step(app: &AppHandle, controller: &Controller) -> Result<(bool, bool), String> {
    let mut runtime = controller.runtime.lock().map_err(string_error)?;
    let Runtime {
        config,
        recorder,
        probe,
        last_write,
        games_checked,
    } = &mut *runtime;
    if !config.enabled {
        return Ok((false, false));
    }
    if let Some(sample) = probe.sample(!config.apps.is_empty() || !config.exclusions.is_empty()) {
        recorder.observe(config, sample);
    } else {
        recorder.break_interval();
    }
    let mut changed = false;
    if games_checked.is_none_or(|last| last.elapsed() >= GAMES) {
        let games: Vec<_> = config.games().collect();
        let active = !activity_windows::running(&games, true).is_empty();
        changed = controller.automatic.swap(active, Ordering::Relaxed) != active;
        *games_checked = Some(Instant::now());
    }
    let write_every = if controller.automatic.load(Ordering::Relaxed) {
        GAME_FLUSH
    } else {
        FLUSH
    };
    if last_write.elapsed() >= write_every {
        *last_write = Instant::now();
        if recorder.has_pending() {
            database(app, |db| recorder.flush(db))?;
        }
    }
    Ok((true, changed))
}

fn worker(app: AppHandle, signals: Receiver<()>) {
    loop {
        let state = app.state::<Desktop>();
        let enabled = match step(&app, &state.activity) {
            Ok((enabled, changed)) => {
                if changed {
                    super::announce_game(&app);
                }
                enabled
            }
            Err(error) => {
                report_error(&app, error);
                true
            }
        };
        if enabled {
            let delay = if state.activity.automatic.load(Ordering::Relaxed) {
                GAME_SAMPLE
            } else {
                SAMPLE
            };
            if matches!(
                signals.recv_timeout(delay),
                Err(mpsc::RecvTimeoutError::Disconnected)
            ) {
                break;
            }
        } else if signals.recv().is_err() {
            break;
        }
    }
}

pub(super) fn automatic(app: &AppHandle) -> bool {
    app.try_state::<Desktop>()
        .is_some_and(|state| state.activity.automatic.load(Ordering::Relaxed))
}

pub(super) fn game_alerts(app: &AppHandle) -> Option<GameAlerts> {
    if !automatic(app) {
        return None;
    }
    let state = app.state::<Desktop>();
    let runtime = state.activity.runtime.lock().ok()?;
    if runtime.config.enabled && state.activity.automatic.load(Ordering::Relaxed) {
        Some(runtime.config.game_alerts.clone())
    } else {
        None
    }
}

pub fn finish(app: &AppHandle) {
    let state = app.state::<Desktop>();
    let Ok(mut runtime) = state.activity.runtime.lock() else {
        return;
    };
    runtime.config.enabled = false;
    let _ = database(app, |db| runtime.recorder.flush(db));
}

pub(super) fn flush_live(app: &AppHandle) -> Result<(), String> {
    let state = app.state::<Desktop>();
    let mut runtime = state.activity.runtime.lock().map_err(string_error)?;
    database(app, |db| {
        runtime.recorder.flush(db)?;
        life_control_core::planner::study::checkpoint(db, &crate::sample()?)?;
        Ok(())
    })
}

pub(super) fn replace_live<T>(
    app: &AppHandle,
    change: impl FnOnce(&mut rusqlite::Connection) -> Result<T, String>,
) -> Result<T, String> {
    let state = app.state::<Desktop>();
    let (result, enabled) = {
        let mut runtime = state.activity.runtime.lock().map_err(string_error)?;
        let (value, config) = database(app, |db| {
            runtime.recorder.flush(db)?;
            life_control_core::planner::study::checkpoint(db, &crate::sample()?)?;
            let value = change(db)?;
            Ok((value, activity::read_config(db)?))
        })?;
        let enabled = config.enabled;
        runtime.config = config;
        runtime.recorder.reset();
        runtime.probe = Default::default();
        runtime.games_checked = None;
        state.activity.automatic.store(false, Ordering::Relaxed);
        (value, enabled)
    };
    announce_activity(app, enabled);
    state.activity.ready(app);
    Ok(result)
}

pub(super) fn delete_live(
    app: &AppHandle,
    delete: impl FnOnce(&mut rusqlite::Connection) -> Result<(), String>,
) -> Result<(), String> {
    let state = app.state::<Desktop>();
    let mut runtime = state.activity.runtime.lock().map_err(string_error)?;
    database(app, delete)?;
    runtime.recorder.reset();
    Ok(())
}

#[derive(Serialize)]
pub struct ActivityState {
    config: Config,
    automatic_game_active: bool,
    applications: Vec<LiveApp>,
}

#[derive(Serialize)]
struct LiveApp {
    executable: String,
    state: &'static str,
}

#[tauri::command]
pub async fn activity_state(app: AppHandle) -> Result<ActivityState, String> {
    let state = app.state::<Desktop>();
    let config = state
        .activity
        .runtime
        .lock()
        .map_err(string_error)?
        .config
        .clone();
    let mut applications = Vec::new();
    if config.enabled {
        let names: Vec<_> = config
            .apps
            .iter()
            .filter(|item| !config.exclusions.contains(&item.executable))
            .map(|item| item.executable.as_str())
            .collect();
        let running = activity_windows::running(&names, false);
        let sample = activity_windows::Probe::default().sample(!names.is_empty());
        for name in names {
            let current = sample
                .as_ref()
                .filter(|sample| sample.executable.as_deref() == Some(name));
            let status = match current {
                Some(sample) if sample.idle_ms >= i64::from(config.idle_seconds) * 1000 => "idle",
                Some(_) => "active",
                None if running.contains(name) => "background",
                None => "closed",
            };
            applications.push(LiveApp {
                executable: name.into(),
                state: status,
            });
        }
    }
    Ok(ActivityState {
        config,
        automatic_game_active: state.activity.automatic.load(Ordering::Relaxed),
        applications,
    })
}

#[tauri::command]
pub async fn activity_save(app: AppHandle, config: Config) -> Result<ActivityState, String> {
    let config = config.validate()?;
    let enabled = config.enabled;
    let state = app.state::<Desktop>();
    {
        let mut runtime = state.activity.runtime.lock().map_err(string_error)?;
        database(&app, |db| {
            runtime.recorder.flush(db)?;
            activity::write_config(db, &config)
        })?;
        runtime.config = config;
        runtime.recorder.reset();
        runtime.probe = Default::default();
        runtime.games_checked = None;
        state.activity.automatic.store(false, Ordering::Relaxed);
    }
    announce_activity(&app, enabled);
    super::announce_game(&app);
    state.activity.ready(&app);
    activity_state(app.clone()).await
}

#[tauri::command]
pub async fn activity_delete_history(app: AppHandle) -> Result<(), String> {
    delete_live(&app, |db| activity::delete_history(db))
}

#[tauri::command]
pub async fn activity_report(
    app: AppHandle,
    zone: String,
    from: String,
    to: String,
    before: Option<i64>,
) -> Result<ActivityReport, String> {
    database(&app, |db| activity::report(db, &zone, &from, &to, before))
}

#[tauri::command]
pub fn activity_pick(window: tauri::Window) -> Result<Option<String>, String> {
    activity_windows::pick_executable(window.hwnd().map_err(string_error)?)
}
