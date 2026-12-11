use std::{
    ffi::OsString,
    mem::size_of,
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::{Component, Path, PathBuf, Prefix},
};
use windows::{
    core::{PCWSTR, PWSTR},
    Win32::{
        Foundation::HWND,
        Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW},
        System::Com::{
            CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER,
            COINIT_APARTMENTTHREADED,
        },
        UI::{
            Controls::Dialogs::{
                CommDlgExtendedError, GetOpenFileNameW, OFN_EXPLORER, OFN_FILEMUSTEXIST,
                OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST, OPENFILENAMEW,
            },
            Shell::{
                FileOpenDialog, IFileOpenDialog, FOS_FORCEFILESYSTEM, FOS_NOCHANGEDIR,
                FOS_PATHMUSTEXIST, FOS_PICKFOLDERS, SIGDN_FILESYSPATH,
            },
            WindowsAndMessaging::{
                MessageBoxW, IDYES, MB_DEFBUTTON2, MB_ICONERROR, MB_ICONWARNING, MB_OK, MB_YESNO,
            },
        },
    },
};

fn wide(text: &std::ffi::OsStr) -> Vec<u16> {
    text.encode_wide().chain([0]).collect()
}

fn local_drive(path: &Path) -> Result<(), String> {
    let drive = match path.components().next() {
        Some(Component::Prefix(prefix)) => match prefix.kind() {
            Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => letter,
            _ => return Err("Выбери папку или файл на локальном диске".into()),
        },
        _ => return Err("Выбери абсолютный путь на локальном диске".into()),
    };
    if !path.is_absolute() {
        return Err("Выбери абсолютный путь".into());
    }
    let root = [u16::from(drive), 58, 92, 0];
    if !matches!(
        unsafe { GetDriveTypeW(PCWSTR(root.as_ptr())) },
        2 | 3 | 5 | 6
    ) {
        return Err("Для копий и экспорта нужен доступный локальный диск".into());
    }
    Ok(())
}

pub fn local(path: &Path) -> Result<PathBuf, String> {
    local_drive(path)?;
    let resolved = path.canonicalize().map_err(super::string_error)?;
    local_drive(&resolved)?;
    Ok(resolved)
}

pub fn capacity(directory: &Path, required: u64) -> Result<(), String> {
    let directory = local(directory)?;
    let text = wide(directory.as_os_str());
    let mut free = 0;
    unsafe { GetDiskFreeSpaceExW(PCWSTR(text.as_ptr()), Some(&mut free), None, None) }
        .map_err(super::string_error)?;
    life_control_core::data::ensure_space(free, required)
}

pub fn choose_archive(owner: HWND) -> Result<Option<PathBuf>, String> {
    let filter: Vec<u16> = "Копия LIFE CONTROL\0*.lcbackup\0\0"
        .encode_utf16()
        .collect();
    let mut path = vec![0u16; 32768];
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
        return if unsafe { CommDlgExtendedError() }.0 == 0 {
            Ok(None)
        } else {
            Err("Windows не открыла выбор копии".into())
        };
    }
    let length = path.iter().position(|v| *v == 0).unwrap_or(path.len());
    local(Path::new(&OsString::from_wide(&path[..length]))).map(Some)
}

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}

pub fn choose_folder(owner: HWND) -> Result<Option<PathBuf>, String> {
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }
        .ok()
        .map_err(super::string_error)?;
    let _apartment = Apartment;
    unsafe {
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)
            .map_err(super::string_error)?;
        dialog
            .SetOptions(FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_NOCHANGEDIR | FOS_PATHMUSTEXIST)
            .map_err(super::string_error)?;
        if let Err(error) = dialog.Show(Some(owner)) {
            return if error.code().0 as u32 == 0x800704c7 {
                Ok(None)
            } else {
                Err(error.to_string())
            };
        }
        let selected = dialog.GetResult().map_err(super::string_error)?;
        let name = selected
            .GetDisplayName(SIGDN_FILESYSPATH)
            .map_err(super::string_error)?;
        let path = PathBuf::from(OsString::from_wide(name.as_wide()));
        CoTaskMemFree(Some(name.0.cast()));
        local(&path).map(Some)
    }
}

pub fn confirm(text: &str) -> bool {
    let caption = wide("Восстановление LIFE CONTROL".as_ref());
    let message = wide(text.as_ref());
    (unsafe {
        MessageBoxW(
            None,
            PCWSTR(message.as_ptr()),
            PCWSTR(caption.as_ptr()),
            MB_YESNO | MB_DEFBUTTON2 | MB_ICONWARNING,
        )
    }) == IDYES
}

pub fn show_error(text: &str) {
    let caption = wide("LIFE CONTROL 2027".as_ref());
    let message = wide(text.as_ref());
    unsafe {
        MessageBoxW(
            None,
            PCWSTR(message.as_ptr()),
            PCWSTR(caption.as_ptr()),
            MB_OK | MB_ICONERROR,
        )
    };
}
