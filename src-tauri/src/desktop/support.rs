use super::{database, files, string_error};
use life_control_core::preferences::{self, PerformanceMode};
use serde::{Deserialize, Serialize};
use std::{io::Write, path::PathBuf};
use tauri::AppHandle;
use windows::{
    Wdk::System::SystemServices::RtlGetVersion,
    Win32::System::SystemInformation::{
        GetNativeSystemInfo, OSVERSIONINFOW, PROCESSOR_ARCHITECTURE_AMD64,
        PROCESSOR_ARCHITECTURE_ARM, PROCESSOR_ARCHITECTURE_ARM64, PROCESSOR_ARCHITECTURE_INTEL,
        SYSTEM_INFO,
    },
};

#[derive(Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Diagnostic {
    format_version: u8,
    app_version: String,
    windows_version: [u32; 3],
    architecture: String,
    performance_mode: PerformanceMode,
    effective_mode: EffectiveMode,
    sqlite_schema: u32,
}

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum EffectiveMode {
    Premium,
    Lite,
}

fn collect(app: &AppHandle, effective_mode: EffectiveMode) -> Result<Diagnostic, String> {
    let mut os = OSVERSIONINFOW {
        dwOSVersionInfoSize: std::mem::size_of::<OSVERSIONINFOW>() as u32,
        ..Default::default()
    };
    let mut machine = SYSTEM_INFO::default();
    // Both calls write into the supplied structures and require no system privileges.
    let architecture = unsafe {
        if RtlGetVersion(&mut os).0 < 0 {
            return Err("Не удалось определить версию Windows".into());
        }
        GetNativeSystemInfo(&mut machine);
        machine.Anonymous.Anonymous.wProcessorArchitecture
    };
    let architecture = match architecture {
        PROCESSOR_ARCHITECTURE_AMD64 => "x64",
        PROCESSOR_ARCHITECTURE_ARM64 => "arm64",
        PROCESSOR_ARCHITECTURE_ARM => "arm",
        PROCESSOR_ARCHITECTURE_INTEL => "x86",
        _ => "unknown",
    };
    let (mode, sqlite_schema) = database(app, |db| {
        let prefs = preferences::read(db)?;
        let schema = db
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .map_err(string_error)?;
        Ok((prefs.performance_mode.unwrap_or_default(), schema))
    })?;
    Ok(Diagnostic {
        format_version: 1,
        app_version: env!("CARGO_PKG_VERSION").into(),
        windows_version: [os.dwMajorVersion, os.dwMinorVersion, os.dwBuildNumber],
        architecture: architecture.into(),
        performance_mode: mode,
        effective_mode,
        sqlite_schema,
    })
}

#[tauri::command]
pub async fn support_diagnostics(
    app: AppHandle,
    effective_mode: EffectiveMode,
) -> Result<Diagnostic, String> {
    collect(&app, effective_mode)
}

#[tauri::command]
pub async fn support_export(
    app: AppHandle,
    folder: PathBuf,
    preview: Diagnostic,
) -> Result<PathBuf, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let report = collect(&app, preview.effective_mode)?;
        if report != preview {
            return Err("Диагностика изменилась. Сформируйте новый предпросмотр".into());
        }
        let folder = files::local(&folder)?;
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(string_error)?
            .as_nanos();
        let path = folder.join(format!("lifecontrol-diagnostic-{stamp}.json"));
        let mut file = tempfile::Builder::new()
            .prefix(".lifecontrol-diagnostic-")
            .suffix(".part")
            .tempfile_in(folder)
            .map_err(string_error)?;
        serde_json::to_writer_pretty(&mut file, &report).map_err(string_error)?;
        file.write_all(b"\n").map_err(string_error)?;
        file.as_file().sync_all().map_err(string_error)?;
        file.persist_noclobber(&path).map_err(string_error)?;
        Ok(path)
    })
    .await
    .map_err(string_error)?
}
