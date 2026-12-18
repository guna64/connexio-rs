$ErrorActionPreference = 'Stop'
if (-not (Get-Command dlltool.exe -ErrorAction SilentlyContinue) -and (Test-Path 'C:\msys64\mingw64\bin')) {
    $env:PATH = "C:\msys64\mingw64\bin;$env:PATH"
}
Set-Location $PSScriptRoot
cargo build --release
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
Write-Host "Built: $PSScriptRoot\target\release\connexio-rs.exe"
