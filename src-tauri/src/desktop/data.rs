use super::{database, files, string_error};
use life_control_core::{
    activity,
    data::{self, Archive, Export, Kind, Manifest, Preview},
    integrations,
};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        mpsc::{self, Receiver, SyncSender},
        Mutex, OnceLock,
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tauri::{AppHandle, Emitter, Manager};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const DB: &str = "life-control.sqlite3";

#[derive(Clone, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    automatic: bool,
    every_hours: u16,
    retain_days: u16,
    folder: Option<PathBuf>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            automatic: false,
            every_hours: 24,
            retain_days: 30,
            folder: None,
        }
    }
}

impl Settings {
    fn validate(mut self) -> Result<Self, String> {
        if self.every_hours == 0 {
            return Err("Интервал автокопирования должен быть не меньше часа".into());
        }
        if let Some(path) = &self.folder {
            let path = files::local(path)?;
            if !path.is_dir() {
                return Err("Папка для копий недоступна".into());
            }
            self.folder = Some(path);
        }
        Ok(self)
    }
}

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
struct Schedule {
    settings: Settings,
    last_success: Option<i64>,
}

pub struct Store {
    root: PathBuf,
    operation: Mutex<()>,
    schedule: Mutex<Schedule>,
    last_error: Mutex<Option<String>>,
    worker: OnceLock<SyncSender<()>>,
}

fn unix() -> Result<i64, String> {
    Ok(SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(string_error)?
        .as_secs() as i64)
}

impl Store {
    pub fn new(root: PathBuf) -> Self {
        let configuration = root.join("backup-settings.json");
        use std::io::Read;
        let loaded = fs::File::open(&configuration).and_then(|file| {
            let mut data = Vec::new();
            file.take(16 * 1024 + 1).read_to_end(&mut data)?;
            Ok(data)
        });
        let (schedule, error) = match loaded {
            Ok(data) if data.len() <= 16 * 1024 => {
                match serde_json::from_slice::<Schedule>(&data) {
                    Ok(mut schedule) => match schedule.settings.validate() {
                        Ok(valid) => {
                            schedule.settings = valid;
                            (schedule, None)
                        }
                        Err(error) => (Schedule::default(), Some(error)),
                    },
                    Err(error) => (Schedule::default(), Some(error.to_string())),
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                (Schedule::default(), None)
            }
            _ => (
                Schedule::default(),
                Some("Файл настроек копирования не удалось прочитать".into()),
            ),
        };
        Self {
            root,
            operation: Mutex::new(()),
            schedule: Mutex::new(schedule),
            last_error: Mutex::new(error),
            worker: OnceLock::new(),
        }
    }
    fn snapshot(&self) -> Result<Schedule, String> {
        self.schedule
            .lock()
            .map_err(string_error)
            .map(|config| config.clone())
    }
    fn write(&self, config: Schedule) -> Result<(), String> {
        use std::io::Write;
        let mut target = tempfile::NamedTempFile::new_in(&self.root).map_err(string_error)?;
        target
            .write_all(&serde_json::to_vec(&config).map_err(string_error)?)
            .map_err(string_error)?;
        target.as_file().sync_all().map_err(string_error)?;
        target
            .persist(self.root.join("backup-settings.json"))
            .map_err(string_error)?;
        *self.schedule.lock().map_err(string_error)? = config;
        Ok(())
    }
    fn folder(&self, settings: &Settings) -> PathBuf {
        settings
            .folder
            .clone()
            .unwrap_or_else(|| self.root.join("backups"))
    }
    fn safety(&self) -> PathBuf {
        self.root.join("backup-safety")
    }
    fn source(&self) -> PathBuf {
        self.root.join(DB)
    }
    fn wake(&self, app: &AppHandle) {
        if self.snapshot().is_ok_and(|value| value.settings.automatic) {
            self.worker.get_or_init(|| {
                let (send, recv) = mpsc::sync_channel(1);
                let app = app.clone();
                std::thread::spawn(move || automatic(app, recv));
                send
            });
        }
        if let Some(send) = self.worker.get() {
            let _ = send.try_send(());
        }
    }
}

fn pending(schedule: &Schedule, now: i64) -> Option<Duration> {
    schedule.settings.automatic.then(|| {
        let due = schedule.last_success.map_or(now, |at| {
            at.saturating_add(i64::from(schedule.settings.every_hours) * 3600)
        });
        Duration::from_secs(due.saturating_sub(now).max(0) as u64)
    })
}

fn automatic(app: AppHandle, rx: Receiver<()>) {
    let store = app.state::<Store>();
    while let Ok(schedule) = store.snapshot() {
        let Some(delay) = unix().ok().and_then(|now| pending(&schedule, now)) else {
            if rx.recv().is_err() {
                break;
            }
            continue;
        };
        match rx.recv_timeout(delay.min(Duration::from_secs(3600))) {
            Ok(()) => continue,
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) if delay > Duration::from_secs(3600) => continue,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        let result = store
            .operation
            .lock()
            .map_err(string_error)
            .and_then(|_operation| {
                let current = store.snapshot()?;
                if pending(&current, unix()?) == Some(Duration::ZERO) {
                    create_backup(&app, &store, Kind::Automatic)?;
                }
                Ok(())
            });
        if let Err(error) = result {
            if let Ok(mut last) = store.last_error.lock() {
                *last = Some(error);
            }
            if matches!(
                rx.recv_timeout(Duration::from_secs(300)),
                Err(mpsc::RecvTimeoutError::Disconnected)
            ) {
                break;
            }
        }
    }
}

fn db_size(db: &Connection) -> Result<u64, String> {
    let pages: u64 = db
        .pragma_query_value(None, "page_count", |row| row.get(0))
        .map_err(string_error)?;
    let size: u64 = db
        .pragma_query_value(None, "page_size", |row| row.get(0))
        .map_err(string_error)?;
    Ok(pages.saturating_mul(size))
}

fn check_directory(directory: &Path) -> Result<PathBuf, String> {
    fs::create_dir_all(directory).map_err(string_error)?;
    let directory = files::local(directory)?;
    if !directory.is_dir() {
        return Err("Папка для копий недоступна".into());
    }
    Ok(directory)
}

fn entries(directory: &Path) -> Result<Vec<Entry>, String> {
    let listing = match fs::read_dir(directory) {
        Ok(value) => value,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error.to_string()),
    };
    let mut list = Vec::new();
    for item in listing {
        let item = item.map_err(string_error)?;
        let path = item.path();
        if path.extension().and_then(|value| value.to_str()) != Some("lcbackup")
            || !item.file_type().map_err(string_error)?.is_file()
        {
            continue;
        }
        let metadata = item.metadata().map_err(string_error)?;
        let manifest = data::header(&path).ok();
        let created = manifest
            .as_ref()
            .map(|value| value.created)
            .or_else(|| {
                metadata
                    .modified()
                    .ok()?
                    .duration_since(UNIX_EPOCH)
                    .ok()
                    .map(|time| time.as_secs() as i64)
            })
            .unwrap_or(0);
        list.push(Entry {
            path,
            size: metadata.len(),
            created,
            manifest,
        });
    }
    list.sort_unstable_by(|a, b| b.created.cmp(&a.created).then_with(|| b.path.cmp(&a.path)));
    Ok(list)
}

fn rotate(directory: &Path, now: i64, days: u16) -> Result<(), String> {
    if days == 0 {
        return Ok(());
    }
    let cutoff = now - i64::from(days) * 86400;
    for entry in entries(directory)? {
        if entry.created < cutoff
            && entry.manifest.is_some_and(|m| m.kind == Kind::Automatic)
            && entry
                .path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("lifecontrol-auto-"))
        {
            fs::remove_file(entry.path).map_err(string_error)?;
        }
    }
    Ok(())
}

fn create_backup(app: &AppHandle, store: &Store, kind: Kind) -> Result<Archive, String> {
    super::activity::flush_live(app)?;
    let mut config = store.snapshot()?;
    let directory = check_directory(&store.folder(&config.settings))?;
    let source = data::sqlite_read_only(&store.source())?;
    files::capacity(
        &directory,
        db_size(&source)?.saturating_mul(2).saturating_add(4096),
    )?;
    let now = unix()?;
    let archive = data::create(&source, &directory, kind, now, VERSION)?;
    config.last_success = Some(now);
    let tracked = store.write(config.clone());
    if tracked.is_err() {
        if let Ok(mut live) = store.schedule.lock() {
            live.last_success = Some(now);
        }
    }
    if let Err(error) = tracked.and_then(|_| rotate(&directory, now, config.settings.retain_days)) {
        if let Ok(mut last) = store.last_error.lock() {
            *last = Some(error);
        }
    } else if let Ok(mut last) = store.last_error.lock() {
        *last = None;
    }
    let _ = app.emit("backups-changed", ());
    Ok(archive)
}

#[derive(Serialize)]
pub struct Entry {
    path: PathBuf,
    size: u64,
    created: i64,
    manifest: Option<Manifest>,
}

#[derive(Serialize)]
pub struct Status {
    database: PathBuf,
    database_bytes: u64,
    journal_bytes: u64,
    folder: PathBuf,
    settings: Settings,
    last_success: Option<i64>,
    last_error: Option<String>,
    copies: Vec<Entry>,
}

async fn block<T: Send + 'static>(
    action: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(action)
        .await
        .map_err(string_error)?
}

#[tauri::command]
pub async fn data_status(app: AppHandle) -> Result<Status, String> {
    block(move || {
        let store = app.state::<Store>();
        let config = store.snapshot()?;
        let folder = store.folder(&config.settings);
        let safety = store.safety();
        let mut last_error = store.last_error.lock().map_err(string_error)?.clone();
        let mut copies = Vec::new();
        for directory in std::iter::once(&folder).chain((safety != folder).then_some(&safety)) {
            match entries(directory) {
                Ok(entries) => copies.extend(entries),
                Err(error) => {
                    last_error.get_or_insert_with(|| {
                        format!("Не удалось прочитать папку резервных копий: {error}")
                    });
                }
            }
        }
        copies.sort_unstable_by(|a, b| b.created.cmp(&a.created).then_with(|| b.path.cmp(&a.path)));
        let database = store.source();
        Ok(Status {
            database_bytes: fs::metadata(&database).map_err(string_error)?.len(),
            journal_bytes: fs::metadata(store.root.join(format!("{DB}-wal")))
                .map_or(0, |value| value.len()),
            database,
            folder,
            settings: config.settings,
            last_success: config.last_success,
            last_error,
            copies,
        })
    })
    .await
}

#[tauri::command]
pub fn data_choose(window: tauri::Window, archive: bool) -> Result<Option<PathBuf>, String> {
    let owner = window.hwnd().map_err(string_error)?;
    if archive {
        files::choose_archive(owner)
    } else {
        files::choose_folder(owner)
    }
}

#[tauri::command]
pub async fn data_save_settings(app: AppHandle, settings: Settings) -> Result<(), String> {
    block(move || {
        let store = app.state::<Store>();
        let _operation = store.operation.lock().map_err(string_error)?;
        let mut config = store.snapshot()?;
        let settings = settings.validate()?;
        if config.settings.folder != settings.folder {
            config.last_success = None;
        }
        config.settings = settings;
        store.write(config)?;
        *store.last_error.lock().map_err(string_error)? = None;
        store.wake(&app);
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn data_backup(app: AppHandle) -> Result<Archive, String> {
    block(move || {
        let store = app.state::<Store>();
        let _operation = store.operation.lock().map_err(string_error)?;
        create_backup(&app, &store, Kind::Manual)
    })
    .await
}

#[tauri::command]
pub async fn data_preview(app: AppHandle, path: PathBuf) -> Result<Preview, String> {
    block(move || {
        let store = app.state::<Store>();
        let _operation = store.operation.lock().map_err(string_error)?;
        let path = files::local(&path)?;
        files::capacity(&store.root, data::header(&path)?.bytes)?;
        Ok(data::prepare(&path, &store.root, None)?.preview)
    })
    .await
}

#[derive(Serialize)]
pub struct RestoreResult {
    before: Archive,
    warning: Option<String>,
}

#[tauri::command]
pub async fn data_restore(
    app: AppHandle,
    path: PathBuf,
    sha256: String,
) -> Result<RestoreResult, String> {
    block(move || {
        let store = app.state::<Store>();
        let _operation = store.operation.lock().map_err(string_error)?;
        let path = files::local(&path)?;
        files::capacity(&store.root, data::header(&path)?.bytes)?;
        let candidate = data::prepare(&path, &store.root, Some(&sha256))?;
        let safety = check_directory(&store.safety())?;
        let before = super::activity::replace_live(&app, |db| {
            let bytes = db_size(db)?;
            files::capacity(
                &store.root,
                bytes
                    .saturating_mul(3)
                    .saturating_add(candidate.preview.manifest.bytes)
                    .saturating_add(4096),
            )?;
            data::apply(db, Some(&candidate), &safety, &store.root, unix()?, VERSION)
        })?;
        let warning = sync_windows(&app);
        Ok(RestoreResult { before, warning })
    })
    .await
}

fn sync_windows(app: &AppHandle) -> Option<String> {
    let restore = database(app, |db| integrations::settings(db)).and_then(|settings| {
        let identity = &app.config().identifier;
        if settings.notifications {
            super::windows::register_notifications(identity)?;
        }
        // A restored file cannot enrol the current Windows account in startup.
        if !settings.autostart && super::windows::autostart(identity)? {
            super::windows::set_autostart(identity, false)?;
        }
        Ok(())
    });
    super::announce_game(app);
    crate::wake_study(app);
    restore.err()
}

#[tauri::command]
pub async fn data_reset(app: AppHandle, confirmation: String) -> Result<RestoreResult, String> {
    if confirmation.trim() != "СБРОС" {
        return Err("Для сброса введи СБРОС".into());
    }
    block(move || {
        let store = app.state::<Store>();
        let _operation = store.operation.lock().map_err(string_error)?;
        let safety = check_directory(&store.safety())?;
        let before = super::activity::replace_live(&app, |db| {
            files::capacity(
                &store.root,
                db_size(db)?.saturating_mul(3).saturating_add(4096),
            )?;
            data::apply(db, None, &safety, &store.root, unix()?, VERSION)
        })?;
        let schedule = store.write(Schedule::default());
        store.wake(&app);
        let warning = sync_windows(&app).or_else(|| schedule.err());
        Ok(RestoreResult { before, warning })
    })
    .await
}

#[tauri::command]
pub async fn data_export(app: AppHandle, folder: PathBuf, kind: Export) -> Result<PathBuf, String> {
    block(move || {
        let store = app.state::<Store>();
        let _operation = store.operation.lock().map_err(string_error)?;
        let folder = files::local(&folder)?;
        if !folder.is_dir() {
            return Err("Выбери папку для экспорта".into());
        }
        super::activity::flush_live(&app)?;
        let now = unix()?;
        let filename = format!(
            "{}-{}.{}",
            kind.base(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_err(string_error)?
                .as_nanos(),
            kind.extension()
        );
        let target = folder.join(filename);
        data::export(
            &data::sqlite_read_only(&store.source())?,
            &target,
            kind,
            &super::windows::timezone()?,
            now,
        )?;
        Ok(target)
    })
    .await
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Removal {
    Activity,
    Reminders,
    Covers,
}

#[tauri::command]
pub async fn data_delete(app: AppHandle, items: Vec<Removal>) -> Result<(), String> {
    if items.is_empty() {
        return Err("Выбери данные для удаления".into());
    }
    let activity_selected = items.contains(&Removal::Activity);
    let remove = |db: &mut Connection| {
        let tx = db.transaction().map_err(string_error)?;
        if activity_selected {
            activity::delete_history(&tx)?;
        }
        if items.contains(&Removal::Reminders) {
            tx.execute("DELETE FROM personal_reminders", [])
                .map_err(string_error)?;
            tx.execute(
                "DELETE FROM reminder_events WHERE state='queued' AND kind='\"custom\"'",
                [],
            )
            .map_err(string_error)?;
        }
        if items.contains(&Removal::Covers) {
            tx.execute("DELETE FROM study_book_covers", [])
                .map_err(string_error)?;
        }
        tx.commit().map_err(string_error)
    };
    if activity_selected {
        super::activity::delete_live(&app, remove)?;
    } else {
        database(&app, remove)?;
    }
    super::wake(&app);
    Ok(())
}

#[tauri::command]
pub async fn data_reset_section(app: AppHandle, section: String) -> Result<(), String> {
    match section.as_str() {
        "notifications" => super::system_save(app, integrations::Settings::default()).await,
        "activity" => {
            let mut config = database(&app, |db| activity::read_config(db))?;
            let defaults = activity::Config::default();
            config.enabled = defaults.enabled;
            config.idle_seconds = defaults.idle_seconds;
            config.auto_game = defaults.auto_game;
            config.game_alerts = defaults.game_alerts;
            super::activity::activity_save(app, config)
                .await
                .map(|_| ())
        }
        "backups" => data_save_settings(app, Settings::default()).await,
        _ => Err("Этот раздел не поддерживает сброс настроек".into()),
    }
}

pub fn ready(app: &AppHandle) {
    app.state::<Store>().wake(app);
}

pub fn open_profile(path: &Path) -> Result<Connection, String> {
    data::recovery::resume(path)?;
    match data::recovery::open_checked(path) {
        Ok(db) => Ok(db),
        Err(cause) => {
            if !files::confirm(&format!("Не удалось открыть рабочую базу. {cause}\n\nВыбрать резервную копию для восстановления? Оригинальные файлы будут сохранены.")){
                return Err(cause.to_string());
            }
            let archive =
                files::choose_archive(Default::default())?.ok_or("Восстановление отменено")?;
            let root = path.parent().ok_or("Папка профиля недоступна")?;
            files::capacity(
                root,
                data::header(&archive)?
                    .bytes
                    .saturating_mul(3)
                    .saturating_add(fs::metadata(path).map_or(0, |m| m.len())),
            )?;
            let candidate = data::prepare(&archive, root, None)?;
            let info = &candidate.preview;
            if !files::confirm(&format!("Восстановить проверенную копию?\n\nВерсия базы {}\nЗадачи {}\nДни {}\nКниги {}\nЗанятия {}",info.manifest.schema,info.tasks,info.days,info.books,info.sessions)){
                return Err("Восстановление отменено".into());
            }
            data::recovery::stage(path, &candidate)?;
            data::recovery::resume(path)?;
            life_control_core::open_database(path).map_err(string_error)
        }
    }
}
