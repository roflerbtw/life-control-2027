# Installation on Windows x64

[Русский](INSTALL.md)

1. Install a supported [Microsoft Edge WebView2 Evergreen Runtime](https://developer.microsoft.com/microsoft-edge/webview2/) if needed. The app installer checks for an existing Runtime.
2. In PowerShell, open the directory containing the installer and compare the result below with [SHA256SUMS.txt](SHA256SUMS.txt).

   ```powershell
   Get-FileHash -Algorithm SHA256 -LiteralPath 'LIFE CONTROL 2027_0.1.0_x64-setup.exe'
   ```

3. Run the installer after verifying the checksum. It installs the app for the current Windows user. The beta installer is unsigned.
4. Before upgrading, create a backup from Settings and close the app. To uninstall and keep your data, leave the option to delete app data off. The local profile is stored under `%LOCALAPPDATA%\app.lifecontrol.desktop`.

Running the installed app requires no development tools. Clean installation and use with networking disabled were verified in Windows Sandbox x64 with WebView2 already present. [Known limitations](KNOWN-LIMITATIONS.en.md).
