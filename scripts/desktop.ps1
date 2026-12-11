param([Parameter(ValueFromRemainingArguments=$true)][string[]]$TauriArgs)
$ErrorActionPreference = 'Stop'
$project = Split-Path $PSScriptRoot -Parent
& node (Join-Path $project 'node_modules/@tauri-apps/cli/tauri.js') @TauriArgs
exit $LASTEXITCODE
