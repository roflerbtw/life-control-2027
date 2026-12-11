use life_control_core::activity::{executable, Sample};
use std::{
    mem::size_of,
    time::{SystemTime, UNIX_EPOCH},
};
use windows::{
    core::{PCWSTR, PWSTR},
    Win32::{
        Foundation::{CloseHandle, HANDLE, HWND},
        System::{
            Diagnostics::ToolHelp::{
                CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
                TH32CS_SNAPPROCESS,
            },
            RemoteDesktop::ProcessIdToSessionId,
            SystemInformation::GetTickCount64,
            Threading::{
                OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
                PROCESS_QUERY_LIMITED_INFORMATION,
            },
        },
        UI::{
            Controls::Dialogs::{
                CommDlgExtendedError, GetOpenFileNameW, OFN_EXPLORER, OFN_FILEMUSTEXIST,
                OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST, OPENFILENAMEW,
            },
            Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO},
            WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId},
        },
    },
};

struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

fn basename(path: &[u16]) -> Option<String> {
    let tail = path.rsplit(|c| matches!(*c, 47 | 92)).next()?;
    executable(&String::from_utf16_lossy(tail))
}

fn image(pid: u32) -> Option<String> {
    let process =
        Handle(unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?);
    let mut buffer = [0u16; 2048];
    let mut length = buffer.len() as u32;
    unsafe {
        QueryFullProcessImageNameW(
            process.0,
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &mut length,
        )
    }
    .ok()?;
    basename(buffer.get(..length as usize)?)
}

#[derive(Default)]
pub(super) struct Probe {
    foreground: Option<(u32, u64, Option<String>)>,
}

impl Probe {
    pub fn sample(&mut self, identify: bool) -> Option<Sample> {
        let tick = unsafe { GetTickCount64() };
        let mut last = LASTINPUTINFO {
            cbSize: size_of::<LASTINPUTINFO>() as u32,
            dwTime: 0,
        };
        if !unsafe { GetLastInputInfo(&mut last) }.as_bool() {
            return None;
        }
        let window = unsafe { GetForegroundWindow() };
        let mut pid = 0;
        if !window.0.is_null() {
            unsafe { GetWindowThreadProcessId(window, Some(&mut pid)) };
        }
        if !identify || pid == 0 {
            self.foreground = None;
        } else if self
            .foreground
            .as_ref()
            .is_none_or(|(last_pid, at, _)| *last_pid != pid || tick.saturating_sub(*at) >= 20_000)
        {
            self.foreground = Some((pid, tick, image(pid)));
        }
        Some(Sample {
            at_ms: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .ok()?
                .as_millis()
                .try_into()
                .ok()?,
            tick_ms: tick,
            idle_ms: i64::from((tick as u32).wrapping_sub(last.dwTime)),
            foreground: pid != 0,
            executable: self
                .foreground
                .as_ref()
                .and_then(|(_, _, name)| name.clone()),
        })
    }
}

pub(super) fn running(names: &[&str], first_only: bool) -> std::collections::BTreeSet<String> {
    let mut matched = std::collections::BTreeSet::new();
    if names.is_empty() {
        return matched;
    }
    let mut own_session = 0;
    if unsafe { ProcessIdToSessionId(std::process::id(), &mut own_session) }.is_err() {
        return matched;
    }
    let Ok(value) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }) else {
        return matched;
    };
    let snapshot = Handle(value);
    let mut item = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut next = unsafe { Process32FirstW(snapshot.0, &mut item) };
    while next.is_ok() {
        let exe = item.szExeFile.split(|c| *c == 0).next().and_then(basename);
        if let Some(name) = exe.filter(|name| names.contains(&name.as_str())) {
            let mut session = 0;
            if unsafe { ProcessIdToSessionId(item.th32ProcessID, &mut session) }.is_ok()
                && session == own_session
            {
                matched.insert(name);
                if first_only || matched.len() == names.len() {
                    break;
                }
            }
        }
        next = unsafe { Process32NextW(snapshot.0, &mut item) };
    }
    matched
}

pub(super) fn pick_executable(owner: HWND) -> Result<Option<String>, String> {
    let filter: Vec<u16> = "Приложения Windows\0*.exe\0\0".encode_utf16().collect();
    let mut path = vec![0u16; 32_768];
    let mut dialog = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner,
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: PWSTR(path.as_mut_ptr()),
        nMaxFile: path.len() as u32,
        Flags: OFN_EXPLORER | OFN_NOCHANGEDIR | OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST,
        ..Default::default()
    };
    if !unsafe { GetOpenFileNameW(&mut dialog) }.as_bool() {
        let error = unsafe { CommDlgExtendedError() };
        return if error.0 == 0 {
            Ok(None)
        } else {
            Err("Windows не открыла выбор приложения".into())
        };
    }
    let name = path.split(|c| *c == 0).next().and_then(basename);
    name.map(Some)
        .ok_or_else(|| "Выбери исполняемый файл .exe".into())
}
