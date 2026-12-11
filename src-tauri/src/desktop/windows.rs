//! Windows services used by the desktop host.
use life_control_core::integrations::{Action, Delivery};
use sha2::{Digest, Sha256};
use std::{
    ffi::OsStr,
    fs,
    mem::ManuallyDrop,
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
    sync::Arc,
    time::SystemTime,
};
use tauri::WebviewWindow;
use webview2_com::{Microsoft::Web::WebView2::Win32::ICoreWebView2_3, TrySuspendCompletedHandler};
use windows::{
    core::{Error, Interface, GUID, HSTRING, PCWSTR},
    Data::Xml::Dom::XmlDocument,
    Globalization::Calendar,
    Win32::{
        Foundation::{
            CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, ERROR_NOT_FOUND, HANDLE, PROPERTYKEY,
            WAIT_OBJECT_0,
        },
        System::{
            Com::{
                CoCreateInstance, CoTaskMemFree, IPersistFile,
                StructuredStorage::{
                    PROPVARIANT, PROPVARIANT_0, PROPVARIANT_0_0, PROPVARIANT_0_0_0,
                },
                CLSCTX_INPROC_SERVER,
            },
            Threading::{CreateEventW, CreateMutexW, SetEvent, WaitForSingleObject, INFINITE},
            Variant::VT_LPWSTR,
            WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED},
        },
        UI::{
            Shell::{
                FOLDERID_LocalAppData, FOLDERID_Programs, IShellLinkW,
                PropertiesSystem::IPropertyStore, SHChangeNotify, SHGetKnownFolderPath, SHStrDupW,
                SetCurrentProcessExplicitAppUserModelID, ShellLink, KNOWN_FOLDER_FLAG,
                SHCNE_UPDATEITEM, SHCNF_FLUSHNOWAIT, SHCNF_PATHW,
            },
            WindowsAndMessaging::{MessageBoxW, IDNO, IDYES, MB_ICONQUESTION, MB_YESNOCANCEL},
        },
    },
    UI::Notifications::{NotificationSetting, ToastNotification, ToastNotificationManager},
};
use winreg::{enums::HKEY_CURRENT_USER, RegKey};

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const APP_USER_MODEL_ID: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0x9f4c2855_9f79_4b39_a8d0_e1d42de1d5f3),
    pid: 5,
};

fn wide(text: impl AsRef<OsStr>) -> Vec<u16> {
    text.as_ref().encode_wide().chain([0]).collect()
}

fn windows_error(error: Error) -> String {
    error.to_string()
}

struct Runtime(bool);
impl Runtime {
    fn start() -> Result<Self, String> {
        let init = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
        match init {
            Ok(()) => Ok(Self(true)),
            // Tauri or the shell may already initialise this thread as STA.
            Err(error) if error.code().0 as u32 == 0x80010106 => Ok(Self(false)),
            Err(error) => Err(error.to_string()),
        }
    }
}
impl Drop for Runtime {
    fn drop(&mut self) {
        if self.0 {
            unsafe { RoUninitialize() };
        }
    }
}

fn folder(id: &GUID) -> Result<PathBuf, String> {
    let value =
        unsafe { SHGetKnownFolderPath(id, KNOWN_FOLDER_FLAG(0), None) }.map_err(windows_error)?;
    let path = unsafe { std::ffi::OsString::from_wide(value.as_wide()) };
    unsafe { CoTaskMemFree(Some(value.0.cast())) };
    Ok(PathBuf::from(path))
}

pub fn profile(identifier: &str) -> Result<PathBuf, String> {
    if cfg!(any(debug_assertions, feature = "startup-diagnostics")) {
        if let Some(path) = std::env::var_os("LIFE_CONTROL_TEST_DATA_DIR") {
            return Ok(PathBuf::from(path));
        }
    }
    Ok(folder(&FOLDERID_LocalAppData)?.join(identifier))
}

pub fn timezone() -> Result<String, String> {
    let _runtime = Runtime::start()?;
    Calendar::new()
        .and_then(|calendar| calendar.GetTimeZone())
        .map(|name| name.to_string())
        .map_err(windows_error)
}

pub fn autostart(identifier: &str) -> Result<bool, String> {
    let user = RegKey::predef(HKEY_CURRENT_USER);
    match user
        .open_subkey(RUN)
        .and_then(|key| key.get_value::<String, _>(identifier))
    {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error.to_string()),
    }
}

pub fn set_autostart(identifier: &str, enabled: bool) -> Result<(), String> {
    let user = RegKey::predef(HKEY_CURRENT_USER);
    let (key, _) = user.create_subkey(RUN).map_err(|error| error.to_string())?;
    if enabled {
        let exe = std::env::current_exe().map_err(|error| error.to_string())?;
        key.set_value(identifier, &format!("\"{}\" --startup", exe.display()))
            .map_err(|error| error.to_string())
    } else {
        match key.delete_value(identifier) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error.to_string()),
        }
    }
}

fn scheme(identifier: &str) -> String {
    identifier.replace('.', "-")
}

pub fn set_identity(identifier: &str) -> Result<(), String> {
    unsafe { SetCurrentProcessExplicitAppUserModelID(PCWSTR(wide(identifier).as_ptr())) }
        .map_err(windows_error)
}

pub fn register_notifications(identifier: &str) -> Result<(), String> {
    let _runtime = Runtime::start()?;
    let exe = std::env::current_exe().map_err(|error| error.to_string())?;
    let name = if identifier == "app.lifecontrol.desktop" {
        "LIFE CONTROL 2027.lnk".into()
    } else {
        format!("LIFE CONTROL 2027 ({identifier}).lnk")
    };
    let destination = folder(&FOLDERID_Programs)?.join(name);
    unsafe {
        let link: IShellLinkW =
            CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).map_err(windows_error)?;
        link.SetPath(PCWSTR(wide(exe.as_os_str()).as_ptr()))
            .map_err(windows_error)?;
        link.SetDescription(PCWSTR(wide("LIFE CONTROL 2027").as_ptr()))
            .map_err(windows_error)?;
        let properties: IPropertyStore = link.cast().map_err(windows_error)?;
        let app_id = SHStrDupW(PCWSTR(wide(identifier).as_ptr())).map_err(windows_error)?;
        let app_id = PROPVARIANT {
            Anonymous: PROPVARIANT_0 {
                Anonymous: ManuallyDrop::new(PROPVARIANT_0_0 {
                    vt: VT_LPWSTR,
                    wReserved1: 0,
                    wReserved2: 0,
                    wReserved3: 0,
                    Anonymous: PROPVARIANT_0_0_0 { pwszVal: app_id },
                }),
            },
        };
        properties
            .SetValue(&APP_USER_MODEL_ID, &app_id)
            .map_err(windows_error)?;
        properties.Commit().map_err(windows_error)?;
        let file: IPersistFile = link.cast().map_err(windows_error)?;
        file.Save(PCWSTR(wide(destination.as_os_str()).as_ptr()), true)
            .map_err(windows_error)?;
        SHChangeNotify(
            SHCNE_UPDATEITEM,
            SHCNF_PATHW | SHCNF_FLUSHNOWAIT,
            Some(wide(destination.as_os_str()).as_ptr().cast()),
            None,
        );
    }
    let user = RegKey::predef(HKEY_CURRENT_USER);
    let (app_id, _) = user
        .create_subkey(format!(r"Software\Classes\AppUserModelId\{identifier}"))
        .map_err(|error| error.to_string())?;
    app_id
        .set_value("DisplayName", &"LIFE CONTROL 2027")
        .map_err(|error| error.to_string())?;
    let prefix = format!(r"Software\Classes\{}", scheme(identifier));
    let (key, _) = user
        .create_subkey(&prefix)
        .map_err(|error| error.to_string())?;
    key.set_value("", &"URL:LIFE CONTROL 2027")
        .map_err(|error| error.to_string())?;
    key.set_value("URL Protocol", &"")
        .map_err(|error| error.to_string())?;
    let (command, _) = user
        .create_subkey(format!(r"{prefix}\shell\open\command"))
        .map_err(|error| error.to_string())?;
    command
        .set_value("", &format!("\"{}\" \"%1\"", exe.display()))
        .map_err(|error| error.to_string())
}

fn xml(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for symbol in text.chars() {
        match symbol {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&apos;"),
            c if !c.is_control() || matches!(c, '\n' | '\t') => escaped.push(c),
            _ => {}
        }
    }
    escaped
}

pub fn show_notification(identifier: &str, item: &Delivery) -> Result<(), String> {
    let _runtime = Runtime::start()?;
    let prefix = format!("{}://", scheme(identifier));
    let path = |action| format!("{prefix}{action}/{}", item.token);
    let open = if item.task_id.is_some() {
        "Открыть задачу"
    } else {
        "Открыть LIFE CONTROL"
    };
    let done = if item.task_id.is_some() && item.kind != life_control_core::integrations::Kind::Goal
    {
        format!(
            "<action content=\"Выполнено\" arguments=\"{}\" activationType=\"protocol\"/>",
            path("done")
        )
    } else {
        String::new()
    };
    let sound = if item.sound {
        ""
    } else {
        "<audio silent=\"true\"/>"
    };
    let document = XmlDocument::new().map_err(windows_error)?;
    document.LoadXml(&HSTRING::from(format!("<toast activationType=\"protocol\" launch=\"{}\">
      <visual><binding template=\"ToastGeneric\"><text>{}</text><text>{}</text></binding></visual>
      <actions><action content=\"{open}\" arguments=\"{}\" activationType=\"protocol\"/>
      <action content=\"Отложить\" arguments=\"{}\" activationType=\"protocol\"/>{done}</actions>{sound}</toast>",
      path("open"),xml(&item.title),xml(&item.body),path("open"),path("snooze")))).map_err(windows_error)?;
    let toast = ToastNotification::CreateToastNotification(&document).map_err(windows_error)?;
    toast
        .SetTag(&HSTRING::from(&item.token[6..18]))
        .map_err(windows_error)?;
    let notifier = ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(identifier))
        .map_err(|error| format!("Windows: идентификатор отправителя. {error}"))?;
    match notifier.Setting() {
        Ok(NotificationSetting::Enabled) => {}
        Ok(_) => return Err(
            "Windows отключила уведомления LIFE CONTROL. Проверь системные настройки уведомлений."
                .into(),
        ),
        // A newly registered sender may not have a settings record yet.
        // Show still applies the Windows notification policy.
        Err(error) if error.code() == ERROR_NOT_FOUND.to_hresult() => {}
        Err(error) => return Err(format!("Windows: настройки отправителя. {error}")),
    }
    notifier
        .Show(&toast)
        .map_err(|error| format!("Windows: доставка уведомления. {error}"))
}

pub fn has_toast(identifier: &str, token: &str) -> Result<bool, String> {
    let _runtime = Runtime::start()?;
    let tag = token
        .get(6..18)
        .ok_or("Недопустимый идентификатор уведомления")?;
    let toast = ToastNotificationManager::History()
        .and_then(|history| history.GetHistoryWithId(&HSTRING::from(identifier)))
        .map_err(windows_error)?;
    for index in 0..toast.Size().map_err(windows_error)? {
        let entry = toast.GetAt(index).map_err(windows_error)?;
        if entry.Tag().map_err(windows_error)? == tag {
            return Ok(true);
        }
    }
    Ok(false)
}

pub fn parse_activation<'a>(identifier: &str, value: &'a str) -> Option<(Action, &'a str)> {
    let prefix = format!("{}://", scheme(identifier));
    let (action, token) = value
        .strip_prefix(&prefix)?
        .trim_end_matches('/')
        .split_once('/')?;
    let hex = token.strip_prefix("event-")?;
    if hex.len() != 32 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let action = match action {
        "open" => Action::Open,
        "done" => Action::Done,
        "snooze" => Action::Snooze,
        _ => return None,
    };
    Some((action, token))
}

pub enum CloseChoice {
    Tray,
    Exit,
    Cancel,
}
pub fn ask_close(window: &tauri::Window) -> CloseChoice {
    let title = wide("Закрыть LIFE CONTROL");
    let text=wide("Оставить таймеры и напоминания в трее?\n\nДа — оставить в трее.\nНет — полностью завершить приложение.");
    let owner = window.hwnd().ok();
    let button = unsafe {
        MessageBoxW(
            owner,
            PCWSTR(text.as_ptr()),
            PCWSTR(title.as_ptr()),
            MB_YESNOCANCEL | MB_ICONQUESTION,
        )
    };
    match button {
        IDYES => CloseChoice::Tray,
        IDNO => CloseChoice::Exit,
        _ => CloseChoice::Cancel,
    }
}

pub fn suspend(
    window: &WebviewWindow,
    complete: impl FnOnce(bool) + Send + 'static,
) -> Result<(), String> {
    window
        .with_webview(move |webview| unsafe {
            let controller = webview.controller();
            let web = controller
                .CoreWebView2()
                .and_then(|w| w.cast::<ICoreWebView2_3>());
            if let Ok(web) = web {
                if controller.SetIsVisible(false).is_ok() {
                    let callback =
                        TrySuspendCompletedHandler::create(Box::new(move |result, success| {
                            complete(result.is_ok() && success);
                            Ok(())
                        }));
                    let _ = web.TrySuspend(&callback);
                }
            } else {
                complete(false);
            }
        })
        .map_err(|error| error.to_string())
}

pub fn resume(window: &WebviewWindow) {
    let _ = window.with_webview(|webview| unsafe {
        let controller = webview.controller();
        if let Ok(web) = controller
            .CoreWebView2()
            .and_then(|w| w.cast::<ICoreWebView2_3>())
        {
            let _ = web.Resume();
        }
        let _ = controller.SetIsVisible(true);
    });
}

struct Handle(usize);
impl Handle {
    fn raw(&self) -> HANDLE {
        HANDLE(self.0 as _)
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.raw()) };
    }
}

pub struct Instance {
    _lock: Handle,
    wake: Handle,
    inbox: PathBuf,
}

impl Instance {
    /// The kernel releases both handles on exit, including a forced exit.
    pub fn acquire(
        profile: &Path,
        activation: Option<&str>,
        background: bool,
    ) -> Result<Option<Arc<Self>>, String> {
        let digest = format!(
            "{:x}",
            Sha256::digest(profile.to_string_lossy().to_lowercase().as_bytes())
        );
        let base = format!(r"Local\LifeControl.{digest}");
        let name = wide(format!("{base}.lock"));
        let mutex =
            unsafe { CreateMutexW(None, false, PCWSTR(name.as_ptr())) }.map_err(windows_error)?;
        let exists = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
        let lock = Handle(mutex.0 as usize);
        let name = wide(format!("{base}.open"));
        let event = unsafe { CreateEventW(None, false, false, PCWSTR(name.as_ptr())) }
            .map_err(windows_error)?;
        let wake = Handle(event.0 as usize);
        let inbox = profile.join("activation");
        if exists {
            if let Some(uri) = activation {
                fs::create_dir_all(&inbox).map_err(|error| error.to_string())?;
                let stamp = SystemTime::now()
                    .duration_since(SystemTime::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_nanos();
                let key = format!("{}-{stamp}", std::process::id());
                let temporary = inbox.join(format!("{key}.tmp"));
                fs::write(&temporary, uri).map_err(|error| error.to_string())?;
                fs::rename(temporary, inbox.join(format!("{key}.request")))
                    .map_err(|error| error.to_string())?;
            }
            if !background || activation.is_some() {
                unsafe { SetEvent(wake.raw()) }.map_err(windows_error)?;
            }
            Ok(None)
        } else {
            Ok(Some(Arc::new(Self {
                _lock: lock,
                wake,
                inbox,
            })))
        }
    }

    pub fn wait(&self) -> bool {
        (unsafe { WaitForSingleObject(self.wake.raw(), INFINITE) }) == WAIT_OBJECT_0
    }
    pub fn requests(&self) -> Vec<String> {
        let Ok(entries) = fs::read_dir(&self.inbox) else {
            return Vec::new();
        };
        let mut requests = Vec::new();
        for item in entries.flatten().take(32) {
            let path = item.path();
            if path.extension().is_none_or(|value| value != "request")
                || !item.file_type().is_ok_and(|kind| kind.is_file())
            {
                continue;
            }
            if item.metadata().is_ok_and(|info| info.len() <= 256) {
                if let Ok(request) = fs::read_to_string(&path) {
                    requests.push(request);
                }
            }
            let _ = fs::remove_file(path);
        }
        requests
    }
}
