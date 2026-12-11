#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod desktop;
use life_control_core::{
    guide, integrations,
    planner::{self, study},
    preferences::PerformanceMode,
    startup_mark,
};
use rusqlite::Connection;
use serde::Serialize;
use std::{
    sync::{mpsc, Arc, Mutex, OnceLock},
    time::{Duration, Instant, SystemTime},
};
use tauri::{Emitter, Manager};
struct AppDatabase(Arc<Mutex<Connection>>);
#[derive(Default)]
struct StudyWorker(OnceLock<mpsc::Sender<()>>);
#[derive(Serialize)]
struct AppState {
    app_version: &'static str,
    guide: guide::Progress,
    sqlite_version: String,
    theme: String,
    reduced_motion: bool,
    performance_mode: PerformanceMode,
    onboarding: bool,
    game_mode: bool,
    window_route: String,
    recorded_days: i64,
}
#[tauri::command]
fn get_app_state(db: tauri::State<AppDatabase>, app: tauri::AppHandle) -> Result<AppState, String> {
    startup_mark!("app_state_begin");
    let d = db.0.lock().map_err(|_| "Database lock unavailable")?;
    let sqlite_version = d
        .query_row("SELECT sqlite_version()", [], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    startup_mark!("preferences_read_begin");
    let prefs = life_control_core::preferences::read(&d)?;
    let onboarding = d
        .query_row(
            "SELECT value_json FROM settings WHERE key='onboarding.completed'",
            [],
            |r| r.get::<_, String>(0),
        )
        .map_err(|e| e.to_string())?
        == "true";
    startup_mark!("preferences_read_end");
    let state = AppState {
        app_version: env!("CARGO_PKG_VERSION"),
        guide: guide::read(&d)?,
        sqlite_version,
        theme: prefs.theme,
        reduced_motion: prefs.reduced_motion,
        performance_mode: prefs.performance_mode.unwrap_or_default(),
        onboarding,
        game_mode: desktop::game_mode(&app, integrations::settings(&d)?.game),
        window_route: desktop::route(&app),
        recorded_days: d
            .query_row("SELECT count(*) FROM days", [], |r| r.get(0))
            .map_err(|e| e.to_string())?,
    };
    startup_mark!("app_state_end");
    Ok(state)
}
#[tauri::command]
fn guide_change(
    db: tauri::State<AppDatabase>,
    action: guide::Action,
) -> Result<guide::Progress, String> {
    let db = db.0.lock().map_err(|_| "База данных недоступна")?;
    guide::change(&db, action)
}
#[tauri::command]
fn save_preferences(
    db: tauri::State<AppDatabase>,
    preferences: life_control_core::preferences::Preferences,
) -> Result<(), String> {
    let mut d = db.0.lock().map_err(|_| "Database lock unavailable")?;
    life_control_core::preferences::save(&mut d, &preferences)
}
#[tauri::command]
fn complete_onboarding(db: tauri::State<AppDatabase>) -> Result<(), String> {
    let d = db.0.lock().map_err(|_| "Database lock unavailable")?;
    d.execute(
        "UPDATE settings SET value_json='true' WHERE key='onboarding.completed'",
        [],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}
#[tauri::command]
fn import_template(db: tauri::State<AppDatabase>, input: String) -> Result<(), String> {
    let mut d = db.0.lock().map_err(|_| "Database lock unavailable")?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_nanos();
    life_control_core::template::import(&mut d, &input, &format!("import-{stamp}"))
}
fn unix_now() -> Result<i64, String> {
    let elapsed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|error| error.to_string())?;
    i64::try_from(elapsed.as_secs()).map_err(|error| error.to_string())
}
#[tauri::command]
async fn planner_catalog(db: tauri::State<'_, AppDatabase>) -> Result<planner::Catalog, String> {
    let db = db.0.lock().map_err(|_| "База данных недоступна")?;
    planner::catalog(&db)
}
#[tauri::command]
async fn planner_tasks(
    db: tauri::State<'_, AppDatabase>,
    schedule: String,
) -> Result<Vec<life_control_core::template::Task>, String> {
    let db = db.0.lock().map_err(|_| "База данных недоступна")?;
    planner::schedule_tasks(&db, &schedule)
}
#[tauri::command]
async fn planner_day(
    db: tauri::State<'_, AppDatabase>,
    timezone: String,
    preview: Option<bool>,
) -> Result<planner::DayView, String> {
    let mut db = db.0.lock().map_err(|_| "База данных недоступна")?;
    let now = unix_now()?;
    if preview.unwrap_or(false) {
        planner::preview_day(&db, &timezone, now)
    } else {
        planner::current_day(&mut db, &timezone, now)
    }
}
#[tauri::command]
async fn planner_change(
    app: tauri::AppHandle,
    db: tauri::State<'_, AppDatabase>,
    change: planner::Change,
    timezone: String,
) -> Result<Option<String>, String> {
    let mut db = db.0.lock().map_err(|_| "База данных недоступна")?;
    let result = planner::change(&mut db, change, &timezone, unix_now()?)?;
    desktop::wake(&app);
    Ok(result)
}
#[tauri::command]
async fn planner_preview(input: String) -> Result<serde_json::Value, String> {
    let template = life_control_core::template::parse(&input)?;
    Ok(serde_json::json!({
        "name": template.name, "version": template.version, "schedules": template.schedules.len(),
        "tasks": template.schedules.iter().map(|schedule| schedule.tasks.len()).sum::<usize>(),
        "categories": template.categories.len(), "goals": template.goals.len(),
        "books": template.books.len(), "learning": template.learning.len(), "marathons": template.marathons.len()
    }))
}
#[tauri::command]
async fn planner_export(
    db: tauri::State<'_, AppDatabase>,
    schedule: Option<String>,
) -> Result<String, String> {
    let db = db.0.lock().map_err(|_| "База данных недоступна")?;
    planner::export(&db, schedule.as_deref())
}
#[tauri::command]
async fn history_month(
    db: tauri::State<'_, AppDatabase>,
    year: i32,
    month: u32,
) -> Result<Vec<planner::history::CalendarDay>, String> {
    let db = db.0.lock().map_err(|_| "База данных недоступна")?;
    planner::history::month(&db, year, month)
}
#[tauri::command]
async fn history_detail(
    db: tauri::State<'_, AppDatabase>,
    date: String,
) -> Result<Option<planner::history::Detail>, String> {
    let db = db.0.lock().map_err(|_| "База данных недоступна")?;
    planner::history::detail(&db, &date)
}
#[tauri::command]
async fn history_audit(
    db: tauri::State<'_, AppDatabase>,
    date: String,
    before: Option<i64>,
) -> Result<Vec<planner::history::AuditEntry>, String> {
    let db = db.0.lock().map_err(|_| "База данных недоступна")?;
    planner::history::audit_page(&db, &date, before)
}
#[tauri::command]
async fn history_change(
    app: tauri::AppHandle,
    db: tauri::State<'_, AppDatabase>,
    command: planner::history::Command,
    timezone: String,
) -> Result<(), String> {
    let mut db = db.0.lock().map_err(|_| "База данных недоступна")?;
    planner::history::change(&mut db, command, &timezone, unix_now()?)?;
    desktop::wake(&app);
    Ok(())
}
#[tauri::command]
async fn analytics_report(
    db: tauri::State<'_, AppDatabase>,
    period: planner::analytics::Period,
    timezone: String,
) -> Result<planner::analytics::Report, String> {
    let db = db.0.lock().map_err(|_| "База данных недоступна")?;
    planner::analytics::report(&db, period, &timezone, unix_now()?)
}
#[tauri::command]
async fn analytics_achievements(
    db: tauri::State<'_, AppDatabase>,
    timezone: String,
) -> Result<Vec<planner::analytics::Achievement>, String> {
    let mut db = db.0.lock().map_err(|_| "База данных недоступна")?;
    planner::analytics::achievements(&mut db, &timezone, unix_now()?)
}
#[tauri::command]
async fn analytics_habit_trend(
    db: tauri::State<'_, AppDatabase>,
    from: String,
    to: String,
    key: String,
    kind: String,
) -> Result<Vec<planner::analytics::Bucket>, String> {
    let db = db.0.lock().map_err(|_| "База данных недоступна")?;
    planner::analytics::habit_trend(&db, &from, &to, &key, &kind)
}
#[tauri::command]
async fn marathon_plans(
    db: tauri::State<'_, AppDatabase>,
) -> Result<Vec<planner::marathons::Plan>, String> {
    let db = db.0.lock().map_err(|_| "База данных недоступна")?;
    planner::marathons::plans(&db)
}
#[tauri::command]
async fn marathon_view(
    db: tauri::State<'_, AppDatabase>,
    id: String,
    timezone: String,
) -> Result<planner::marathons::View, String> {
    let db = db.0.lock().map_err(|_| "База данных недоступна")?;
    planner::marathons::view(&db, &id, &timezone, unix_now()?)
}
#[tauri::command]
async fn marathon_change(
    db: tauri::State<'_, AppDatabase>,
    command: planner::marathons::Command,
    timezone: String,
) -> Result<String, String> {
    let mut db = db.0.lock().map_err(|_| "База данных недоступна")?;
    planner::marathons::change(&mut db, command, &timezone, unix_now()?)
}

fn sample() -> Result<study::Sample<'static>, String> {
    static PROCESS: OnceLock<(Instant, String)> = OnceLock::new();
    let (begin, token) = PROCESS.get_or_init(|| {
        let stamp = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap_or_default();
        (
            Instant::now(),
            format!("{}-{}", std::process::id(), stamp.as_nanos()),
        )
    });
    Ok(study::Sample {
        process: token,
        tick: begin.elapsed().as_secs() as i64,
        wall: unix_now()?,
    })
}

fn study_worker(db: Arc<Mutex<Connection>>, requests: mpsc::Receiver<()>, app: tauri::AppHandle) {
    let mut running = false;
    loop {
        let due = if running {
            match requests.recv_timeout(Duration::from_secs(15)) {
                Ok(()) => false,
                Err(mpsc::RecvTimeoutError::Timeout) => true,
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        } else if requests.recv().is_ok() {
            false
        } else {
            break;
        };
        let Ok(mut db) = db.lock() else { break };
        let result = sample().and_then(|now| {
            if due {
                let timer = study::checkpoint(&mut db, &now)?;
                if let Some(t) = timer.as_ref().filter(|t| !t.running()) {
                    if let Some(focus) = t.focus {
                        let limit = if t.rest {
                            focus.rest_seconds
                        } else {
                            focus.work_seconds
                        };
                        if t.phase_seconds >= limit && integrations::settings(&db)?.notifications {
                            integrations::enqueue_focus(&db, &t.id, now.wall, t.rest)?;
                            desktop::wake(&app);
                        }
                    }
                }
                Ok(timer)
            } else {
                study::current_timer(&db, &now)
            }
        });
        if let Ok(timer) = result {
            running = timer.is_some_and(|t| t.running());
        }
    }
}

fn wake_study(app: &tauri::AppHandle) {
    let state = app.state::<AppDatabase>();
    let worker = app.state::<StudyWorker>();
    let sender = worker.0.get_or_init(|| {
        let (sender, receiver) = mpsc::channel();
        let db = Arc::clone(&state.0);
        let app = app.clone();
        std::thread::spawn(move || study_worker(db, receiver, app));
        sender
    });
    let _ = sender.send(());
}

#[tauri::command]
async fn study_catalog(db: tauri::State<'_, AppDatabase>) -> Result<study::Catalog, String> {
    let db = db.0.lock().map_err(|_| "База данных недоступна")?;
    study::catalog(&db)
}

#[tauri::command]
async fn study_cover(
    db: tauri::State<'_, AppDatabase>,
    id: String,
) -> Result<Option<study::Cover>, String> {
    let db = db.0.lock().map_err(|_| "База данных недоступна")?;
    study::cover(&db, &id)
}

#[tauri::command]
async fn study_timer(db: tauri::State<'_, AppDatabase>) -> Result<Option<study::Timer>, String> {
    let db = db.0.lock().map_err(|_| "База данных недоступна")?;
    study::current_timer(&db, &sample()?)
}

#[tauri::command]
async fn study_history(
    db: tauri::State<'_, AppDatabase>,
    subject: study::Subject,
    offset: u64,
) -> Result<study::HistoryPage, String> {
    let db = db.0.lock().map_err(|_| "База данных недоступна")?;
    study::history(&db, &subject, offset)
}

#[tauri::command]
async fn study_tasks(
    db: tauri::State<'_, AppDatabase>,
    date: String,
) -> Result<Vec<study::TaskChoice>, String> {
    let db = db.0.lock().map_err(|_| "База данных недоступна")?;
    study::tasks(&db, &date)
}

#[tauri::command]
async fn study_link(
    db: tauri::State<'_, AppDatabase>,
    id: String,
    template: bool,
) -> Result<Option<study::ScheduleLink>, String> {
    let db = db.0.lock().map_err(|_| "База данных недоступна")?;
    study::schedule_link(&db, &id, template)
}

#[tauri::command]
async fn study_change(
    app: tauri::AppHandle,
    db: tauri::State<'_, AppDatabase>,
    command: study::Command,
    timezone: String,
) -> Result<study::Change, String> {
    let timer_command = matches!(
        command,
        study::Command::Start { .. }
            | study::Command::Control { .. }
            | study::Command::Finish { .. }
    );
    let result = {
        let mut connection = db.0.lock().map_err(|_| "База данных недоступна")?;
        study::change(&mut connection, command, &timezone, &sample()?)?
    };
    if timer_command {
        wake_study(&app);
    }
    Ok(result)
}

fn main() {
    startup_mark!("rust_main");
    let context = tauri::generate_context!();
    let identifier = &context.config().identifier;
    let dir = desktop::windows::profile(identifier)
        .and_then(|path| std::path::absolute(path).map_err(|error| error.to_string()))
        .expect("LIFE CONTROL profile unavailable");
    let mut args = std::env::args().skip(1);
    let arg = args.next();
    let background = arg.as_deref() == Some("--startup");
    let activation =
        arg.filter(|arg| desktop::windows::parse_activation(identifier, arg).is_some());
    let Some(instance) =
        desktop::windows::Instance::acquire(&dir, activation.as_deref(), background)
            .expect("LIFE CONTROL instance unavailable")
    else {
        return;
    };
    let _ = desktop::windows::set_identity(identifier);
    let unattended = desktop::unattended(identifier);
    let builder = tauri::Builder::default().on_page_load(|_, payload| match payload.event() {
        tauri::webview::PageLoadEvent::Started => startup_mark!("tauri_content_loading"),
        tauri::webview::PageLoadEvent::Finished => startup_mark!("tauri_navigation_finished"),
    });
    startup_mark!("tauri_builder_ready");
    let built = builder
        .setup(move |app| {
            startup_mark!("tauri_app_setup_begin");
            std::fs::create_dir_all(&dir)?;
            let path = dir.join("life-control.sqlite3");
            let db = if unattended {
                life_control_core::open_database(&path).map_err(|error| error.to_string())
            } else {
                desktop::data::open_profile(&path)
            }
            .map_err(std::io::Error::other)?;
            app.manage(AppDatabase(Arc::new(Mutex::new(db))));
            app.manage(StudyWorker::default());
            app.manage(desktop::data::Store::new(dir.clone()));
            desktop::setup(app.handle(), instance, background, activation)
                .map_err(std::io::Error::other)?;
            desktop::data::ready(app.handle());
            if app
                .state::<AppDatabase>()
                .0
                .lock()
                .ok()
                .and_then(|db| {
                    sample()
                        .ok()
                        .and_then(|now| study::current_timer(&db, &now).ok().flatten())
                })
                .is_some_and(|timer| timer.running())
            {
                wake_study(app.handle());
            }
            startup_mark!("tauri_app_setup_end");
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                desktop::closing(window, api);
            }
            if matches!(
                event,
                tauri::WindowEvent::Resized(_) | tauri::WindowEvent::Focused(_)
            ) {
                let visible =
                    window.is_visible().unwrap_or(true) && !window.is_minimized().unwrap_or(false);
                let _ = window.emit("app-visibility", visible);
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_app_state,
            save_preferences,
            guide_change,
            complete_onboarding,
            import_template,
            planner_catalog,
            planner_tasks,
            planner_day,
            planner_change,
            planner_preview,
            planner_export,
            history_month,
            history_detail,
            history_audit,
            history_change,
            analytics_report,
            analytics_achievements,
            analytics_habit_trend,
            marathon_plans,
            marathon_view,
            marathon_change,
            study_catalog,
            study_cover,
            study_timer,
            study_history,
            study_tasks,
            study_link,
            study_change,
            desktop::system_state,
            desktop::system_save,
            desktop::system_personal,
            desktop::system_test,
            desktop::system_take_target,
            desktop::system_route,
            desktop::system_tray_status,
            desktop::system_toast_history,
            desktop::activity::activity_state,
            desktop::activity::activity_save,
            desktop::activity::activity_report,
            desktop::activity::activity_delete_history,
            desktop::activity::activity_pick,
            desktop::data::data_status,
            desktop::data::data_choose,
            desktop::data::data_save_settings,
            desktop::data::data_backup,
            desktop::data::data_preview,
            desktop::data::data_restore,
            desktop::data::data_reset,
            desktop::data::data_export,
            desktop::data::data_delete,
            desktop::support::support_diagnostics,
            desktop::support::support_export,
            desktop::data::data_reset_section
        ])
        .build(context);
    let app = match built {
        Ok(app) => app,
        Err(error) => {
            if unattended {
                eprintln!("{error}");
            } else {
                desktop::files::show_error(&error.to_string());
            }
            return;
        }
    };
    startup_mark!("tauri_build_end");
    app.run(|app, event| {
        if let tauri::RunEvent::ExitRequested {
            api, code: None, ..
        } = &event
        {
            if !app
                .state::<desktop::Desktop>()
                .quitting
                .load(std::sync::atomic::Ordering::Relaxed)
            {
                api.prevent_exit();
            }
        }
        if matches!(event, tauri::RunEvent::Ready) {
            startup_mark!("tauri_ready");
        }
        if matches!(event, tauri::RunEvent::Exit) {
            desktop::activity::finish(app);
        }
        if matches!(event, tauri::RunEvent::Exit) && app.state::<StudyWorker>().0.get().is_some() {
            let state = app.state::<AppDatabase>();
            if let Ok(now) = sample() {
                if let Ok(mut db) = state.0.lock() {
                    let _ = study::checkpoint(&mut db, &now);
                }
            }
        }
    });
}
