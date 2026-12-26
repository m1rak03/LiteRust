param(
  [Parameter(Mandatory=$true)][string]$BrowserExe,
  [Parameter(Mandatory=$true)][string]$XrayExe,
  [Parameter(Mandatory=$true)][string]$WebViewLoaderDll
)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot/standalone-build.ps1"
$env:LITERUST_LAUNCHER_VERSION = Get-LauncherVersion
$env:LITERUST_XRAY_PAYLOAD = Get-PayloadFile $XrayExe
$env:LITERUST_BROWSER_PAYLOAD = Get-PayloadFile $BrowserExe
$env:LITERUST_LOADER_PAYLOAD = Get-PayloadFile $WebViewLoaderDll
rustc --edition 2021 -C opt-level=s -C strip=symbols -C panic=abort "$PSScriptRoot/launcher.rs" -o "$PSScriptRoot/LiteRust-${env:LITERUST_LAUNCHER_VERSION}-Windows-x64.exe"
if ($LASTEXITCODE -ne 0) { throw 'Launcher build failed' }
