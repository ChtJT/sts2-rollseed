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
Invoke-CheckedCommand "python" @("scripts/check-mcp.py","target/release/spirelens.exe")
Invoke-CheckedCommand "python" @("scripts/check-service.py","target/release/spirelens.exe","--proxy")
Invoke-CheckedCommand "python" @("scripts/check-cache.py","target/release/spirelens.exe")
if (Get-Command -Name node -ErrorAction SilentlyContinue) {
    Invoke-CheckedCommand "node" @("--check","web/app.js")
    Invoke-CheckedCommand "node" @("--check","web/effects.js")
    Invoke-CheckedCommand "node" @("--check","web/drill.js")
    Invoke-CheckedCommand "node" @("--check","web/path.js")
    Invoke-CheckedCommand "node" @("--check","web/map.js")
    Invoke-CheckedCommand "node" @("--check","web/spec.js")
    Invoke-CheckedCommand "node" @("--check","web/editor.js")
    Invoke-CheckedCommand "node" @("--check","web/search.js")
    Invoke-CheckedCommand "node" @("--check","web/route.js")
    Invoke-CheckedCommand "node" @("tests/route.cjs")
    Invoke-CheckedCommand "node" @("tests/search.cjs")
    Invoke-CheckedCommand "node" @("tests/task.cjs")
    Invoke-CheckedCommand "node" @("tests/spec.cjs")
    Invoke-CheckedCommand "node" @("tests/phase-b.cjs","target/release/spirelens.exe")
    Invoke-CheckedCommand "node" @("tests/phase-c.cjs","target/release/spirelens.exe")
    Invoke-CheckedCommand "node" @("tests/matches.cjs")
    Invoke-CheckedCommand "node" @("tests/history.cjs")
}
