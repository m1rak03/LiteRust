$ErrorActionPreference='Stop'
$fixture=Join-Path ([IO.Path]::GetTempPath()) ('literust-size-fixture-'+[guid]::NewGuid().ToString('N'))
[void][IO.Directory]::CreateDirectory($fixture)
try {
    # Dot-source inventory functions only; no native calls, browsers, profile
    # reads, or updates of any live installation in this test.
    . (Join-Path $PSScriptRoot 'benchmark-edge-size.ps1') -LiteRustRoot $fixture -EdgeExe $fixture -OutputDir $fixture
    $rows=[Collections.Generic.List[object]]::new()
    $app=Join-Path $fixture 'Application'
    $version='132.0.1.2'
    foreach ($dir in @("$app/$version/locales","$app/131.0.9.9","$app/staging","$fixture/LiteRust")) {
        [void][IO.Directory]::CreateDirectory($dir)
    }
    $sizes=@{
        'msedge.exe'=11; 'msedge_proxy.exe'=7; "$version/msedge.dll"=13; "$version/icudtl.dat"=2
        "$version/locales/en-US.pak"=3; 'old_msedge.exe'=17; '131.0.9.9/old.exe'=19; 'staging/setup.exe'=23
    }
    foreach ($entry in $sizes.GetEnumerator()) {
        [IO.File]::WriteAllBytes((Join-Path $app $entry.Key),[byte[]]::new($entry.Value))
    }
    $result=Get-CurrentApplicationSize $rows Edge $app $version "$app/msedge.exe"
    if ($result.bytes -ne 36 -or $result.fileCount -ne 5 -or $result.excludedRootEntries.Count -ne 3) {
        throw 'Active-version coverage/count/version exclusions are wrong'
    }
    $failed=$false
    try { Get-CurrentApplicationSize $rows Missing $app '131.0.9.9' "$app/msedge.exe" } catch { $failed=$true }
    if (!$failed) { throw 'Incomplete application inventory returned a result' }
    $failed=$false
    try { Get-LiteRustSize $rows "$fixture/LiteRust" } catch { $failed=$true }
    if (!$failed) { throw 'Missing LiteRust payload was accepted' }
    $files=@('literust-browser.exe','WebView2Loader.dll','xray.exe','sing-box.exe','libcronet.dll',
        'SINGBOX-LICENSE.txt','SINGBOX-SOURCE.txt','SINGBOX-COPYING.txt','system-vpn.ps1',
        'XRAY-LICENSE.txt','XRAY-SOURCE.txt','literust.ico','Uninstall.exe')
    foreach ($name in $files) { [IO.File]::WriteAllBytes("$fixture/LiteRust/$name",[byte[]]::new(5)) }
    $result=Get-LiteRustSize $rows "$fixture/LiteRust"
    if ($result.bytes -ne 65 -or $result.fileCount -ne 13) { throw 'Wrong NSIS payload coverage' }
    [IO.File]::WriteAllBytes("$fixture/LiteRust/unexpected.profile",[byte[]]::new(1))
    $failed=$false
    try { Get-LiteRustSize $rows "$fixture/LiteRust" } catch { $failed=$true }
    if (!$failed) { throw 'Mixed profile directory was accepted' }
    'PASS: logical bytes, active version selection, archive/staging exclusions, incomplete and mixed payload rejection'
} finally {
    # Only this process's unique synthetic fixture.
    if ([IO.Path]::GetDirectoryName($fixture) -eq [IO.Path]::TrimEndingDirectorySeparator([IO.Path]::GetTempPath()) -and
        [IO.Path]::GetFileName($fixture) -match '^literust-size-fixture-[0-9a-f]{32}$') {
        [IO.Directory]::Delete($fixture,$true)
    }
}
