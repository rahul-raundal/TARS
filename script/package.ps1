# Builds the release and its installer: dist\Tars-<version>-setup.exe.
# Needs Inno Setup 6. Set ISCC to the full path of ISCC.exe if it isn't found.
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot -Parent)

# Looked for first, as the build takes long.
$places = @(
    $env:ISCC,
    "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe",
    "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe",
    "$env:ProgramFiles\Inno Setup 6\ISCC.exe"
)
$compiler = $places | Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
if (-not $compiler) {
    throw 'Inno Setup 6 was not found. Get it from https://jrsoftware.org/isdl.php or set ISCC.'
}

# With the C++ runtime inside, as a clean Windows PC may not have it.
$target = 'x86_64-pc-windows-msvc'
$env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS = '-C target-feature=+crt-static'
Write-Host '==> cargo build --release' -ForegroundColor Cyan
& cargo build --release --locked --package tars --target $target
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

$version = (Get-Item "target\$target\release\tars.exe").VersionInfo.ProductVersion
$folder = Join-Path (Get-Location) "target\$target\release"
Write-Host "==> installer for $version" -ForegroundColor Cyan
& $compiler /Qp "/DAppVersion=$version" "/DAppFolder=$folder" installer\tars.iss
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
$made = Get-Item "dist\Tars-$version-setup.exe"
Write-Host "Made $($made.FullName)" -ForegroundColor Green
