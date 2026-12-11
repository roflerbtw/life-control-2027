# LIFE CONTROL 2027

**Schedules, habits and goals in one local app.**

`0.1.0 Beta` · `Windows x64` · `MIT` · [Русский](README.md)

[Installation](INSTALL.en.md) · [Changelog (RU)](CHANGELOG.md) · [Known limitations](KNOWN-LIMITATIONS.en.md)

![My Day in dark theme showing today's schedule, tasks and preliminary discipline score](docs/screenshots/my-day-dark.webp)

## What you can do

| | Features |
|---|---|
| **Plan your day** | Weekly templates, one-time and recurring tasks with minute-level scheduling, custom categories, subtasks and JSON template exchange. |
| **Track progress** | Habits, multi-part goals, marathons, daily history and discipline statistics. |
| **Study and read** | Study topics, a book library, timers, focus mode and page tracking. |
| **Make it yours** | Light and dark themes, AUTO, PREMIUM and LITE, reminders, guided onboarding and offline help. |
| **Manage your data** | Local SQLite storage, backups, restore and export. Activity tracking is optional. |

## Screenshots

Screenshots show the app in Russian with an anonymized test profile.

| Planner · light LITE | Statistics · light LITE | Help · light LITE |
|---|---|---|
| ![Weekly templates with import and export controls](docs/screenshots/planner-light-lite.webp) | ![Reporting periods and discipline overview](docs/screenshots/statistics-light-lite.webp) | ![Searchable help topics and onboarding control](docs/screenshots/help-light-lite.webp) |

## Install

1. Install a supported WebView2 Evergreen Runtime if needed.
2. Compare the NSIS installer with the [SHA-256 checksum](SHA256SUMS.txt).
3. Run the verified installer for your Windows user account. [Installation guide](INSTALL.en.md).

Clean installation and offline use were verified in Windows Sandbox x64, build 26100, with WebView2 158.0.4370.61. Minimum requirements are unverified. The installer is unsigned. [Compatibility and limitations](KNOWN-LIMITATIONS.en.md).

## Build from source

You need Node.js with npm, the Rust MSVC x64 toolchain pinned in `rust-toolchain.toml`, C++ Build Tools, a Windows SDK and WebView2 Runtime. The initial dependency download requires internet access.

```powershell
npm ci
npm run desktop:dev
npm run desktop:installer
```

Tauri 2 · React · TypeScript · Rust · SQLite

[JSON format (RU)](docs/JSON-FORMAT.md) · [Dependency licenses](docs/DEPENDENCY-LICENSES.md) · [MIT license](LICENSE)
