$ErrorActionPreference = "Stop"
Set-Location (Join-Path $PSScriptRoot "..")
function Invoke-CheckedCommand {
    param([string]$Program, [string[]]$Arguments)
    & $Program @Arguments
    if ($LASTEXITCODE -ne 0) { throw "$Program failed with exit code $LASTEXITCODE" }
}
Invoke-CheckedCommand "cargo" @("clippy","--locked","--all-targets","--","-D","warnings")
Invoke-CheckedCommand "cargo" @("test","--release","--locked","--no-fail-fast")
Invoke-CheckedCommand "cargo" @("build","--release","--locked")
Invoke-CheckedCommand "python" @("scripts/smoke.py","target/release/spirelens.exe")
if (Get-Command -Name node -ErrorAction SilentlyContinue) {
    Invoke-CheckedCommand "node" @("--check","web/app.js")
    Invoke-CheckedCommand "node" @("tests/matches.cjs")
    Invoke-CheckedCommand "node" @("tests/history.cjs")
}
