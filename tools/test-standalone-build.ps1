# Regression tests for the two local distribution builders. Record compiler
# inputs instead of compiling or executing any browser, installer or VPN binary.
$ErrorActionPreference = 'Stop'
$root = Join-Path ([IO.Path]::GetTempPath()) ("literust-pack-" + [guid]::NewGuid())
$pack = Join-Path $root 'packaging'
$script:failures = 0
function Check([string]$name, [scriptblock]$body) {
    try { & $body; Write-Output "PASS $name" }
    catch { $script:failures++; Write-Output "FAIL ${name}: $_" }
}
function rustc {
    $global:LiteRustObservedCompiler = [pscustomobject]@{
        Output = [IO.Path]::GetFileName(($args[-1] -replace '\\', '/'))
        Version = $env:LITERUST_LAUNCHER_VERSION
        Browser = $env:LITERUST_BROWSER_PAYLOAD
        Xray = $env:LITERUST_XRAY_PAYLOAD
    }
    $global:LASTEXITCODE = 0
}
try {
    New-Item -ItemType Directory -Path $pack | Out-Null
    Copy-Item "$PSScriptRoot/../packaging/*.ps1" -Destination $pack
    $version = '2.3.4-alpha.9+pack.1'
    [IO.File]::WriteAllText("$root/Cargo.toml", "[package]`nname = `"literust-browser`"`nversion = `"$version`"`n[[bin]]`nname = `"literust-browser`"`npath = `"main.rs`"`n")
    [IO.File]::WriteAllText("$root/main.rs", 'fn main() {}')
    [IO.File]::WriteAllText("$root/payload.bin", 'fixture')
    $runtime = "$root/runtime.bin"
    [IO.File]::WriteAllText($runtime, '12345')
    $pin = @{ size_bytes = 5; sha256 = (Get-FileHash -LiteralPath $runtime -Algorithm SHA256).Hash.ToLowerInvariant() }
    [IO.File]::WriteAllText("$pack/runtime-installer-manifest.json", ($pin | ConvertTo-Json))
    New-Item -ItemType Directory -Path "$root/tools", "$root/target/release" -Force | Out-Null
    Copy-Item -LiteralPath "$PSScriptRoot/fixtures/xray-staging.py" -Destination "$root/tools/fetch-xray.py"
    $xray = "$root/target/release/xray.exe"
    [IO.File]::WriteAllText($xray, 'inert Xray fixture')
    $build = @{ BrowserExe = "$root/payload.bin"; WebViewLoaderDll = "$root/payload.bin" }

    foreach ($entry in @('launcher', 'bundled-runtime')) {
        Check "$entry uses exact Cargo version in output and payload directory" {
            $global:LiteRustObservedCompiler = $null
            $more = @{}
            $suffix = 'Windows-x64'
            if ($entry -eq 'bundled-runtime') { $more.RuntimeInstaller = $runtime; $suffix = 'Full-Setup-x64' }
            & "$pack/build-$entry.ps1" @build @more
            if ($null -eq $global:LiteRustObservedCompiler -or $global:LiteRustObservedCompiler.Version -cne $version -or
                $global:LiteRustObservedCompiler.Xray -cne (Get-Item -LiteralPath $xray).FullName -or
                $global:LiteRustObservedCompiler.Output -cne "LiteRust-$version-$suffix.exe") { throw "unexpected compiler inputs: $($global:LiteRustObservedCompiler | ConvertTo-Json -Compress)" }
        }
    }
    Check 'both builders reject a payload that fails Xray verification' {
        [IO.File]::WriteAllText($xray, 'wrong fixture')
        try {
            foreach ($entry in @('launcher', 'bundled-runtime')) {
                $global:LiteRustObservedCompiler = $null
                $more = @{}
                if ($entry -eq 'bundled-runtime') { $more.RuntimeInstaller = $runtime }
                $problem = $null
                try { & "$pack/build-$entry.ps1" @build @more } catch { $problem = "$_" }
                if ($null -ne $global:LiteRustObservedCompiler -or $problem -notmatch 'Pinned Xray verification failed') {
                    throw "$entry did not reject unverified Xray: $problem"
                }
            }
        } finally { [IO.File]::WriteAllText($xray, 'inert Xray fixture') }
    }
    Check 'literal brackets in supplied payload paths survive' {
        $global:LiteRustObservedCompiler = $null
        $build.BrowserExe = "$root/payload[qa].bin"
        [IO.File]::WriteAllText($build.BrowserExe, 'fixture')
        & "$pack/build-launcher.ps1" @build
        if ($global:LiteRustObservedCompiler.Browser -cne (Get-Item -LiteralPath $build.BrowserExe).FullName) { throw 'payload not preserved' }
    }
    $build.BrowserExe = "$root/payload.bin"
    foreach ($invalid in @('ABCDE', 'shorter?')) {
        Check "rejects mismatched offline installer ($($invalid.Length) bytes) before rustc" {
            [IO.File]::WriteAllText($runtime, $invalid)
            $global:LiteRustObservedCompiler = $null
            $problem = $null
            try { & "$pack/build-bundled-runtime.ps1" @build -RuntimeInstaller $runtime } catch { $problem = "$_" }
            if ($null -ne $global:LiteRustObservedCompiler -or $problem -notmatch 'runtime installer.*manifest') { throw "missing validation: $problem" }
        }
    }
} finally {
    if (Test-Path -LiteralPath $root) { [IO.Directory]::Delete($root, $true) }
}
if ($script:failures) { throw "$script:failures standalone builder regression(s)" }
