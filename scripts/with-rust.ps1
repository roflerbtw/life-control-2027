param([Parameter(ValueFromRemainingArguments=$true)][string[]]$CargoArgs)
$ErrorActionPreference = 'Stop'
& cargo @CargoArgs
exit $LASTEXITCODE
