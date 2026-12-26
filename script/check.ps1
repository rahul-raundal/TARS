# Runs the Windows checks: format, lint and tests. Stops at the first failure.
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot -Parent)

$steps = @(
    @('fmt', '--all', '--check'),
    @('clippy', '--locked', '--workspace', '--all-targets', '--', '-D', 'warnings'),
    @('test', '--locked', '--workspace')
)
foreach ($step in $steps) {
    Write-Host "==> cargo $step" -ForegroundColor Cyan
    & cargo @step
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
}
Write-Host 'All checks passed.' -ForegroundColor Green
