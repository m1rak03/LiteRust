# The standalone scripts run rustc directly, so Cargo does not set
# CARGO_PKG_VERSION for them. Ask Cargo itself; never guess from an EXE name.
function Get-LauncherVersion {
    $metadata = cargo metadata --format-version 1 --no-deps --locked --offline --manifest-path "$PSScriptRoot/../Cargo.toml"
    if ($LASTEXITCODE -ne 0) { throw 'Cannot determine LiteRust Cargo package version' }
    $browser = @(($metadata | ConvertFrom-Json).packages | Where-Object { $_.name -ceq 'literust-browser' })
    if ($browser.Count -ne 1 -or -not $browser[0].version) { throw 'Expected one literust-browser Cargo package' }
    return $browser[0].version
}

function Get-PayloadFile([string]$Path) {
    $file = Get-Item -LiteralPath $Path -ErrorAction Stop
    if ($file -isnot [IO.FileInfo]) { throw "Payload is not a file: $Path" }
    return $file.FullName
}
