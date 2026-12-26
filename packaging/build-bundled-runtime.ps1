param(
  [Parameter(Mandatory=$true)][string]$BrowserExe,
  [Parameter(Mandatory=$true)][string]$XrayExe,
  [Parameter(Mandatory=$true)][string]$WebViewLoaderDll,
  [Parameter(Mandatory=$true)][string]$RuntimeInstaller
)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot/standalone-build.ps1"
$env:LITERUST_LAUNCHER_VERSION = Get-LauncherVersion
$env:LITERUST_XRAY_PAYLOAD = Get-PayloadFile $XrayExe
$env:LITERUST_BROWSER_PAYLOAD = Get-PayloadFile $BrowserExe
$env:LITERUST_LOADER_PAYLOAD = Get-PayloadFile $WebViewLoaderDll
$env:LITERUST_RUNTIME_INSTALLER = Get-PayloadFile $RuntimeInstaller
# Pin the bytes that this EXE will later offer to install. Updating the
# Evergreen distribution is an explicit manifest change, not a network lookup.
$manifest = Get-Content -LiteralPath "$PSScriptRoot/runtime-installer-manifest.json" -Raw | ConvertFrom-Json
$installer = Get-Item -LiteralPath $env:LITERUST_RUNTIME_INSTALLER
if ($manifest.size_bytes -le 0 -or $installer.Length -ne $manifest.size_bytes -or
    $manifest.sha256 -cnotmatch '^[0-9a-f]{64}$' -or
    (Get-FileHash -LiteralPath $installer.FullName -Algorithm SHA256).Hash -ine $manifest.sha256) {
    throw 'Runtime installer does not match the pinned manifest (size or SHA-256)'
}
rustc --edition 2021 -D warnings -C opt-level=s -C strip=symbols -C panic=abort "$PSScriptRoot/bundled-runtime.rs" -o "$PSScriptRoot/LiteRust-${env:LITERUST_LAUNCHER_VERSION}-Full-Setup-x64.exe"
if ($LASTEXITCODE -ne 0) { throw 'Bundled runtime build failed' }
