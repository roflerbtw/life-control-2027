# Known limitations in 0.1.0 Beta

[Русский](KNOWN-LIMITATIONS.md)

This beta targets Windows x64. Clean installation, offline launch, scheduling, task completion, persistence across restart and uninstall with data retention were verified in Windows Sandbox x64, build 26100, with WebView2 158.0.4370.61. Separate functional and resource checks ran on Windows 11 Pro x64, build 26300. Minimum requirements remain unverified.

| Area | Limitations |
|---|---|
| Installation | The NSIS installer is unsigned and needs an installed, supported WebView2 Evergreen Runtime. Upgrade from an actual previous installer and bit-for-bit build reproducibility are **NOT TESTED**. |
| Compatibility | Windows 10, x86, old CPUs and graphics drivers, operation on older x64 hardware without AVX/AVX2, 2/4/8 GB configurations, and the remaining native checks on the modern physical test PC are **NOT TESTED**. |
| Resources | The visible test window peaked at 331.30 MiB against a 350 MiB limit. The 300 MiB optimization target is **FAIL**. The 24-hour hidden QA run peaked at 291.07 MiB resident memory. The cause of private memory growth and long recovery with a visible window are **NOT TESTED**. |
| Startup and games | Startup after a cold physical OS boot, start time on a physical PC with networking disconnected, extended WPR tracing and gaming FPS impact are **NOT TESTED**. |
| Interface | Exhaustive UI and error-state coverage, separate keyboard and touch audits, native DPI at 125–200%, resize by dragging the frame, physical first-frame presentation and operation at 60 Hz remain **NOT TESTED** in the outstanding scope. |
| Windows integrations | Native monitoring accuracy across focus changes, manual tray/audio/notification checks, startup at real Windows sign-in, sleep, hibernation, system clock changes, native minimization, physical power loss and disk exhaustion, the folder picker and system clipboard remain **NOT TESTED** in the outstanding scope. |
| Privacy and feedback | Diagnostics are local. Sending feedback through an approved channel is **NOT TESTED**. Official contacts are pending approval. This repository starts from a reviewed source snapshot. Earlier Git history is excluded and remains **NOT TESTED**. |
| Dependencies | Maintenance notices were recorded for `chrono` and `chrono-tz`. [Dependency licenses](docs/DEPENDENCY-LICENSES.md). |

Historical **FAIL** results remain in the project records. They include startup, CPU and memory overruns, early WebView2 retention in the tray, the initial notification metadata check, the first P10 visual sweep, activity test setup, early installer checks and the interrupted first endurance run. The corrected 24-hour run independently passed. Measurements from isolated QA profiles apply to the stated test conditions.

[Installation](INSTALL.en.md) · [Changelog (RU)](CHANGELOG.md)
