!define LIFE_CONTROL_WEBVIEW2_KEY "SOFTWARE\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"

!macro NSIS_HOOK_PREINSTALL
  Push $R0
  SetRegView 32
  ReadRegStr $R0 HKLM "${LIFE_CONTROL_WEBVIEW2_KEY}" "pv"
  ${If} $R0 == ""
  ${OrIf} $R0 == "0.0.0.0"
    ReadRegStr $R0 HKCU "${LIFE_CONTROL_WEBVIEW2_KEY}" "pv"
  ${EndIf}
  SetRegView lastused
  ${If} $R0 == ""
  ${OrIf} $R0 == "0.0.0.0"
    Pop $R0
    MessageBox MB_OK|MB_ICONSTOP "Microsoft Edge WebView2 Runtime is required.$\r$\nУстановите Microsoft Edge WebView2 Runtime из официального источника и запустите установщик снова." /SD IDOK
    SetErrorLevel 1
    Abort
  ${EndIf}
  Pop $R0
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "${BUNDLEID}"
  ${EndIf}
!macroend
