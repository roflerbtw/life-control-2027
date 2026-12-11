pub mod activity;
mod activity_windows;
pub mod data;
pub mod files;
pub mod support;
pub mod windows;

use super::{sample, unix_now, AppDatabase};
use life_control_core::{
    integrations::{self, Action, CloseBehavior, Kind, PersonalReminder, Settings},
    planner::study,
    startup_mark,
};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::{
    sync::{
        mpsc::{self, Receiver, Sender},
        Arc, Mutex,
    },
    time::Duration,
};
use tauri::{
    menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewWindow,
    WebviewWindowBuilder, Wry,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Retention {
    Destroy,
    Hidden,
    Suspend,
}

impl Retention {
    fn selected() -> Self {
        if cfg!(feature = "startup-diagnostics") {
            match std::env::var("LIFE_CONTROL_TEST_RETENTION").as_deref() {
                Ok("hide") => return Self::Hidden,
                Ok("suspend") => return Self::Suspend,
                _ => {}
            }
        }
        Self::Destroy
    }
}

struct Tray {
    current: MenuItem<Wry>,
    next: MenuItem<Wry>,
    timer: MenuItem<Wry>,
    quiet: CheckMenuItem<Wry>,
    game: CheckMenuItem<Wry>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Target {
    route: &'static str,
    task: Option<String>,
    confirm: bool,
}

impl Target {
    fn route(route: &'static str) -> Self {
        Self {
            route,
            task: None,
            confirm: false,
        }
    }
}

struct Geometry {
    size: PhysicalSize<u32>,
    position: PhysicalPosition<i32>,
    maximized: bool,
}

pub struct Desktop {
    pub quitting: std::sync::atomic::AtomicBool,
    retention: Retention,
    wake: Sender<()>,
    tray: Tray,
    target: Mutex<Option<Target>>,
    route: Mutex<String>,
    geometry: Mutex<Option<Geometry>>,
    last_error: Arc<Mutex<Option<String>>>,
    suspended: Arc<std::sync::atomic::AtomicBool>,
    activity: activity::Controller,
}

fn identifier(app: &AppHandle) -> &str {
    &app.config().identifier
}
pub fn unattended(identifier: &str) -> bool {
    cfg!(feature = "startup-diagnostics")
        && (identifier.starts_with("app.lifecontrol.p91qa")
            || identifier.starts_with("app.lifecontrol.p10qa"))
        && std::env::var("LIFE_CONTROL_TEST_HIDDEN").as_deref() == Ok("1")
}
fn string_error(error: impl std::fmt::Display) -> String {
    error.to_string()
}

fn database<T>(
    app: &AppHandle,
    action: impl FnOnce(&mut Connection) -> Result<T, String>,
) -> Result<T, String> {
    let state = app.state::<AppDatabase>();
    let mut db = state.0.lock().map_err(|_| "База данных недоступна")?;
    action(&mut db)
}

fn show(app: &AppHandle, target: Option<Target>) -> Result<(), String> {
    let state = app.state::<Desktop>();
    let hidden = unattended(identifier(app));
    if let Some(target) = target {
        *state.target.lock().map_err(string_error)? = Some(target);
    }
    if let Some(window) = app.get_webview_window("main") {
        if state.retention == Retention::Suspend {
            windows::resume(&window);
        }
        if !hidden {
            window.show().map_err(string_error)?;
            let _ = window.unminimize();
            let _ = window.set_focus();
            let _ = window.emit("app-visibility", true);
        }
        let _ = window.emit("system-open", ());
        return Ok(());
    }
    state
        .suspended
        .store(false, std::sync::atomic::Ordering::Relaxed);
    let config = app
        .config()
        .app
        .windows
        .iter()
        .find(|item| item.label == "main")
        .ok_or("Нет конфигурации окна")?;
    let builder = WebviewWindowBuilder::from_config(app, config).map_err(string_error)?;
    let builder = if hidden {
        builder.visible(false).focused(false).skip_taskbar(true)
    } else {
        builder
    };
    let window = builder.build().map_err(string_error)?;
    if let Some(geometry) = state.geometry.lock().map_err(string_error)?.as_ref() {
        let _ = window.set_size(geometry.size);
        let _ = window.set_position(geometry.position);
        if geometry.maximized {
            let _ = window.maximize();
        }
    }
    if !hidden {
        let _ = window.set_focus();
    }
    Ok(())
}

pub fn open(app: &AppHandle, target: Option<Target>) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Err(message) = show(&handle, target) {
            report_error(&handle, message);
        }
    });
}

fn report_error(app: &AppHandle, error: String) {
    if let Some(state) = app.try_state::<Desktop>() {
        if let Ok(mut last) = state.last_error.lock() {
            *last = Some(error.clone());
        }
    }
    let _ = app.emit("system-error", error);
}

fn close_to_tray(app: &AppHandle, window: &WebviewWindow) -> Result<(), String> {
    let state = app.state::<Desktop>();
    let position = window.outer_position().ok();
    let size = window.inner_size().ok();
    if let Some((position, size)) = position.zip(size) {
        *state.geometry.lock().map_err(string_error)? = Some(Geometry {
            position,
            size,
            maximized: window.is_maximized().unwrap_or(false),
        });
    }
    let _ = window.emit("app-visibility", false);
    match state.retention {
        Retention::Destroy => window.destroy().map_err(string_error),
        Retention::Hidden => window.hide().map_err(string_error),
        Retention::Suspend => {
            window.hide().map_err(string_error)?;
            let suspended = Arc::clone(&state.suspended);
            windows::suspend(window, move |ok| {
                suspended.store(ok, std::sync::atomic::Ordering::Relaxed)
            })
        }
    }
}

pub fn closing(window: &tauri::Window, api: &tauri::CloseRequestApi) {
    let app = window.app_handle();
    let choice =
        match database(app, |db| integrations::settings(db)).map(|prefs| prefs.close_behavior) {
            Ok(CloseBehavior::Tray) => windows::CloseChoice::Tray,
            Ok(CloseBehavior::Exit) => windows::CloseChoice::Exit,
            Ok(CloseBehavior::Ask) => windows::ask_close(window),
            Err(error) => {
                api.prevent_close();
                report_error(app, error);
                return;
            }
        };
    api.prevent_close();
    match choice {
        windows::CloseChoice::Tray => {
            if let Some(window) = app.get_webview_window("main") {
                if let Err(error) = close_to_tray(app, &window) {
                    report_error(app, error);
                }
            }
        }
        windows::CloseChoice::Exit => quit(app),
        windows::CloseChoice::Cancel => {}
    }
}

fn quit(app: &AppHandle) {
    app.state::<Desktop>()
        .quitting
        .store(true, std::sync::atomic::Ordering::Relaxed);
    app.exit(0);
}

pub fn wake(app: &AppHandle) {
    if let Some(state) = app.try_state::<Desktop>() {
        let _ = state.wake.send(());
    }
}

pub fn game_mode(app: &AppHandle, manual: bool) -> bool {
    manual || activity::automatic(app)
}

fn announce_game(app: &AppHandle) {
    if let Ok(manual) = database(app, |db| Ok(integrations::settings(db)?.game)) {
        refresh_tray(app);
        wake(app);
        let _ = app.emit("desktop-game-mode", game_mode(app, manual));
        let _ = app.emit("activity-game", activity::automatic(app));
    }
}

fn scheduler(app: &AppHandle, signals: Receiver<()>) {
    let mut next = Some(Duration::ZERO);
    loop {
        if let Some(interval) = next {
            if matches!(
                signals.recv_timeout(interval),
                Err(mpsc::RecvTimeoutError::Disconnected)
            ) {
                break;
            }
        } else if signals.recv().is_err() {
            break;
        }
        while signals.try_recv().is_ok() {}
        let auto_game = activity::game_alerts(app);
        let result = database(app, |db| {
            let enabled = integrations::settings(db)?.notifications;
            if !enabled {
                return Ok(None);
            }
            let now = unix_now()?;
            let zone = windows::timezone()?;
            integrations::claim_due_with_game(db, &zone, now, auto_game.as_ref()).map(Some)
        });
        match result {
            Ok(Some(items)) => {
                next = Some(Duration::from_secs(30));
                for item in items {
                    let sent = windows::show_notification(identifier(app), &item);
                    let _ = database(app, |db| {
                        integrations::finish_delivery(db, &item.token, sent.is_ok())
                    });
                    if let Err(error) = sent {
                        report_error(app, error);
                    }
                }
            }
            Ok(None) => next = None,
            Err(error) => {
                next = Some(Duration::from_secs(60));
                report_error(app, error);
            }
        }
    }
}

type Headline = Option<(String, String)>;
fn headlines(app: &AppHandle) -> Result<(Headline, Headline, Option<String>), String> {
    let now = unix_now()?;
    database(app, |db| {
        use rusqlite::OptionalExtension;
        let state = "status IN ('pending','active','rescheduled')";
        let current = db
            .query_row(
                &format!(
                    "SELECT id,title FROM tasks WHERE {state} AND planned_start<=?1
                AND planned_end>?1 ORDER BY planned_start DESC LIMIT 1"
                ),
                [now],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(string_error)?;
        let next = db
            .query_row(
                &format!(
                    "SELECT id,title FROM tasks WHERE {state} AND planned_start>?1
                ORDER BY planned_start LIMIT 1"
                ),
                [now],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(string_error)?;
        Ok((
            current,
            next,
            study::current_timer(db, &sample()?)?.map(|t| t.title),
        ))
    })
}

fn refresh_tray(app: &AppHandle) {
    let ids = &app.state::<Desktop>().tray;
    if let Ok((current, next, timer)) = headlines(app) {
        let render = |name: &str, title: Option<&str>| {
            format!(
                "{name} · {}",
                title
                    .unwrap_or("—")
                    .chars()
                    .take(60)
                    .collect::<String>()
                    .replace('&', "&&")
            )
        };
        let _ = ids.current.set_text(render(
            "Текущая задача",
            current.as_ref().map(|(_, s)| s.as_str()),
        ));
        let _ = ids.next.set_text(render(
            "Следующая задача",
            next.as_ref().map(|(_, s)| s.as_str()),
        ));
        let _ = ids
            .timer
            .set_text(render("Активный таймер", timer.as_deref()));
    }
    if let Ok(prefs) = database(app, |db| integrations::settings(db)) {
        let _ = ids.quiet.set_checked(prefs.quiet);
        let _ = ids.game.set_checked(prefs.game);
        let game_text = if activity::automatic(app) {
            "Игровой режим · авто включён"
        } else {
            "Игровой режим"
        };
        let _ = ids.game.set_text(game_text);
    }
}

fn on_menu(app: &AppHandle, id: &str) {
    match id {
        "open" => open(app, None),
        "settings" => open(app, Some(Target::route("settings"))),
        "timer" => open(app, Some(Target::route("learning"))),
        "current" | "next" => {
            let task = headlines(app)
                .ok()
                .and_then(|(current, next, _)| if id == "current" { current } else { next })
                .map(|(id, _)| id);
            open(
                app,
                Some(Target {
                    route: "day",
                    task,
                    confirm: false,
                }),
            );
        }
        "quiet" | "game" => {
            let toggled = database(app, |db| {
                let mut prefs = integrations::settings(db)?;
                if id == "quiet" {
                    prefs.quiet = !prefs.quiet;
                } else {
                    prefs.game = !prefs.game;
                }
                integrations::write_settings(db, &prefs)?;
                Ok(prefs)
            });
            match toggled {
                Ok(prefs) => {
                    announce_game(app);
                    let _ = app.emit("system-settings", prefs);
                }
                Err(error) => report_error(app, error),
            }
        }
        "exit" => quit(app),
        _ => {}
    }
}

fn tray(app: &AppHandle, prefs: &Settings) -> tauri::Result<Tray> {
    let open_item = MenuItem::with_id(app, "open", "Открыть LIFE CONTROL", true, None::<&str>)?;
    let current = MenuItem::with_id(app, "current", "Текущая задача", true, None::<&str>)?;
    let next = MenuItem::with_id(app, "next", "Следующая задача", true, None::<&str>)?;
    let timer = MenuItem::with_id(app, "timer", "Активный таймер", true, None::<&str>)?;
    let quiet =
        CheckMenuItem::with_id(app, "quiet", "Тихий режим", true, prefs.quiet, None::<&str>)?;
    let game =
        CheckMenuItem::with_id(app, "game", "Игровой режим", true, prefs.game, None::<&str>)?;
    let settings = MenuItem::with_id(app, "settings", "Настройки", true, None::<&str>)?;
    let exit = MenuItem::with_id(app, "exit", "Выход", true, None::<&str>)?;
    let separator = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(
        app,
        &[
            &open_item, &current, &next, &timer, &separator, &quiet, &game, &settings, &exit,
        ],
    )?;
    let mut icon = TrayIconBuilder::with_id("life-control")
        .tooltip("LIFE CONTROL 2027")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| on_menu(app, event.id().as_ref()))
        .on_tray_icon_event(|icon, event| match event {
            TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } => open(icon.app_handle(), None),
            TrayIconEvent::Enter { .. } => refresh_tray(icon.app_handle()),
            _ => {}
        });
    if let Some(image) = app.default_window_icon() {
        icon = icon.icon(image.clone());
    }
    if !unattended(identifier(app)) {
        icon.build(app)?;
    }
    Ok(Tray {
        current,
        next,
        timer,
        quiet,
        game,
    })
}

fn accept_activation(app: &AppHandle, value: &str) {
    let Some((action, token)) = windows::parse_activation(identifier(app), value) else {
        return;
    };
    let received = unix_now()
        .and_then(|now| database(app, |db| integrations::interact(db, token, action, now)));
    match received {
        Ok(Some((kind, task))) => {
            if matches!(action, Action::Snooze) {
                wake(app);
                return;
            }
            let route = if task.is_none() && matches!(kind, Kind::Focus | Kind::Study) {
                "learning"
            } else {
                "day"
            };
            open(
                app,
                Some(Target {
                    route,
                    task,
                    confirm: matches!(action, Action::Done),
                }),
            );
        }
        Err(error) => report_error(app, error),
        _ => {}
    }
}

pub fn setup(
    app: &AppHandle,
    instance: Arc<windows::Instance>,
    autostart: bool,
    activation: Option<String>,
) -> Result<(), String> {
    let prefs = database(app, |db| integrations::settings(db))?;
    let monitor = database(app, |db| life_control_core::activity::read_config(db))?;
    let monitoring = monitor.enabled;
    let tray = tray(app, &prefs).map_err(string_error)?;
    let (wake, signals) = mpsc::channel();
    app.manage(Desktop {
        quitting: Default::default(),
        retention: Retention::selected(),
        wake,
        tray,
        target: Mutex::new(None),
        route: Mutex::new("day".into()),
        geometry: Mutex::new(None),
        last_error: Arc::new(Mutex::new(None)),
        suspended: Default::default(),
        activity: activity::Controller::new(monitor),
    });
    let handle = app.clone();
    std::thread::spawn(move || scheduler(&handle, signals));
    activity::ready(app, monitoring);
    let handle = app.clone();
    std::thread::spawn(move || {
        while instance.wait() {
            let requests = instance.requests();
            if requests.is_empty() {
                open(&handle, None);
            }
            for value in requests {
                accept_activation(&handle, &value);
            }
        }
    });
    refresh_tray(app);
    if !(autostart && prefs.autostart && prefs.autostart_tray) && activation.is_none() {
        startup_mark!("window_create_begin");
        show(app, None)?;
        startup_mark!("window_create_end");
    }
    if let Some(value) = activation {
        accept_activation(app, &value);
    }
    Ok(())
}

#[derive(Serialize)]
pub struct SystemState {
    settings: Settings,
    personal: Vec<PersonalReminder>,
    autostart_registered: bool,
    last_error: Option<String>,
}

#[tauri::command]
pub async fn system_state(app: AppHandle) -> Result<SystemState, String> {
    let (settings, personal) = database(&app, |db| {
        Ok((integrations::settings(db)?, integrations::personal(db)?))
    })?;
    let last_error = app
        .state::<Desktop>()
        .last_error
        .lock()
        .map_err(string_error)?
        .clone();
    Ok(SystemState {
        settings,
        personal,
        autostart_registered: windows::autostart(identifier(&app))?,
        last_error,
    })
}

#[tauri::command]
pub async fn system_save(app: AppHandle, settings: Settings) -> Result<(), String> {
    settings.validate()?;
    let name = identifier(&app);
    database(&app, |db| {
        let previous = integrations::settings(db)?;
        if settings.notifications && !previous.notifications {
            windows::register_notifications(name)?;
        }
        let registered = windows::autostart(name)?;
        if registered != settings.autostart {
            windows::set_autostart(name, settings.autostart)?;
        }
        if let Err(error) = integrations::write_settings(db, &settings) {
            if registered != settings.autostart {
                windows::set_autostart(name, registered)?;
            }
            return Err(error);
        }
        Ok(())
    })?;
    if let Ok(mut last) = app.state::<Desktop>().last_error.lock() {
        *last = None;
    }
    announce_game(&app);
    let _ = app.emit("system-settings", settings);
    Ok(())
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum PersonalAction {
    Save { draft: PersonalReminder },
    Delete { id: String },
}

#[tauri::command]
pub async fn system_personal(app: AppHandle, command: PersonalAction) -> Result<(), String> {
    database(&app, |db| match command {
        PersonalAction::Save { draft } => integrations::save_personal(db, draft).map(|_| ()),
        PersonalAction::Delete { id } => integrations::delete_personal(db, &id),
    })?;
    wake(&app);
    Ok(())
}

#[tauri::command]
pub async fn system_test(app: AppHandle) -> Result<(), String> {
    database(&app, |db| {
        if !integrations::settings(db)?.notifications {
            return Err("Сначала включи системные уведомления".into());
        }
        integrations::enqueue_test(db, unix_now()?)
    })?;
    wake(&app);
    Ok(())
}

#[tauri::command]
pub fn system_take_target(app: AppHandle) -> Result<Option<Target>, String> {
    app.state::<Desktop>()
        .target
        .lock()
        .map(|mut target| target.take())
        .map_err(string_error)
}

pub fn route(app: &AppHandle) -> String {
    app.try_state::<Desktop>()
        .and_then(|state| state.route.lock().ok().map(|value| value.clone()))
        .unwrap_or_else(|| "day".into())
}

#[tauri::command]
pub fn system_route(app: AppHandle, route: String) -> Result<(), String> {
    if !matches!(
        route.as_str(),
        "day"
            | "builder"
            | "history"
            | "statistics"
            | "marathons"
            | "learning"
            | "goals"
            | "settings"
            | "help"
    ) {
        return Err("Неизвестный раздел".into());
    }
    *app.state::<Desktop>().route.lock().map_err(string_error)? = route;
    Ok(())
}

#[tauri::command]
pub async fn system_tray_status(app: AppHandle) -> Result<bool, String> {
    if !cfg!(feature = "startup-diagnostics") {
        return Err("Доступно только в диагностической сборке".into());
    }
    Ok(app
        .state::<Desktop>()
        .suspended
        .load(std::sync::atomic::Ordering::Relaxed))
}

#[tauri::command]
pub async fn system_toast_history(app: AppHandle, token: String) -> Result<bool, String> {
    if !cfg!(feature = "startup-diagnostics") {
        return Err("Доступно только в диагностической сборке".into());
    }
    windows::has_toast(identifier(&app), &token)
}
