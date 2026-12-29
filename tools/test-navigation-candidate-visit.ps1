# Pure assertion, extracted from the actual upgrade harness. No DPAPI/profile/installer access.
$ErrorActionPreference = 'Stop'
$parseErrors=$null
$ast = [System.Management.Automation.Language.Parser]::ParseFile(
    (Join-Path $PSScriptRoot 'test-office-candidate-upgrade-windows.ps1'),[ref]$null,[ref]$parseErrors)
if ($parseErrors.Count) { throw 'Candidate upgrade harness parse failure' }
$fn = @($ast.FindAll({param($n) $n -is [System.Management.Automation.Language.FunctionDefinitionAst] -and $n.Name -ceq 'Get-NavigationVisit'}, $true))
if ($fn.Count -ne 1) { throw 'Missing candidate visit proof' }
. ([scriptblock]::Create($fn[0].Extent.Text))
$url = 'http://127.0.0.1:12345/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/evidence'
function Fixture {
    return @{history_tree=@{high_water=5;nodes=@(@{id=5;parent_id=$null;title='Fixture evidence';url=$url;visited_at=123})}}
}
if ((Get-NavigationVisit (Fixture) $url) -cne '5:123') { throw 'Lost original visit identity' }
if ($null -ne (Get-NavigationVisit @{} $url)) { throw 'Invented visit before navigation' }
foreach ($case in @('id','time','parent','duplicate','legacy','allocator')) {
    $saved = Fixture; $node = $saved.history_tree.nodes[0]
    switch ($case) {
        id { $node.id = 0 }
        time { $node.visited_at = 0 }
        parent { $node.parent_id = 1 }
        duplicate { $saved.history_tree.nodes += $node }
        legacy { $saved.history_tree.nodes += @{url='https://history-upgrade.invalid/'} }
        allocator { $saved.history_tree.high_water = 4 }
    }
    $failed = $false
    try { $null = Get-NavigationVisit $saved $url } catch { $failed = $true }
    if (-not $failed) { throw "Accepted damaged synthetic visit: $case" }
}
$other = Fixture; $other.history_tree.nodes[0].url += '/foreign'
if ($null -ne (Get-NavigationVisit $other $url)) { throw 'Unrelated URL admitted' }
$other = Fixture; $other.history_tree.nodes[0].title = 'foreign'
if ($null -ne (Get-NavigationVisit $other $url)) { throw 'Unconfirmed document admitted' }
Write-Output 'PASS: exact synthetic visit identity; absent/pending/foreign data, fabricated legacy edges, duplicates, allocator, parent, ID and timestamp handled'

# Reproduce the actual packaging gate's FilePath binder failure without
# executing, installing, or modifying any real node/application/profile.
$pathRoot = Join-Path ([IO.Path]::GetTempPath()) ('literust-node-path-' + [Guid]::NewGuid().ToString('N'))
$originalPath = $env:PATH
try {
    $first = Join-Path $pathRoot 'first native'
    $second = Join-Path $pathRoot 'second native'
    $empty = Join-Path $pathRoot 'empty'
    foreach ($dir in @($first,$second,$empty)) { [void][IO.Directory]::CreateDirectory($dir) }
    foreach ($dir in @($first,$second)) {
        $names = @('node.exe','foreign.exe')
        if (-not $IsWindows) { $names += 'node' }
        foreach ($name in $names) {
            $file = Join-Path $dir $name
            [IO.File]::WriteAllBytes($file,[byte[]]@(0x4d,0x5a))
            if (-not $IsWindows) {
                [IO.File]::SetUnixFileMode($file,[IO.UnixFileMode]::UserRead -bor [IO.UnixFileMode]::UserExecute)
            }
        }
    }
    $env:PATH = $first + [IO.Path]::PathSeparator + $second
    $oldPaths = (Get-Command node -CommandType Application).Source
    if ($oldPaths -isnot [array] -or $oldPaths.Count -lt 2) { throw 'Duplicate-PATH regression fixture did not expose multiple node applications' }
    $bindingFailure = $false
    try {
        Start-Process -FilePath $oldPaths -WhatIf -PassThru -ErrorAction Stop | Out-Null
    } catch {
        if ($_.Exception -isnot [Management.Automation.ParameterBindingException] -or $_.Exception.ParameterName -cne 'FilePath') { throw }
        $bindingFailure = $true
        Write-Output ('REPRO original FilePath error: ' + $_.Exception.Message)
    }
    if (-not $bindingFailure) { throw 'Original aggregate launcher unexpectedly accepted an array' }
    foreach ($name in @('Select-FixtureNodeExecutable','Resolve-FixtureNodeExecutable')) {
        $helper=@($ast.FindAll({param($n) $n -is [Management.Automation.Language.FunctionDefinitionAst] -and $n.Name -ceq $name},$true))
        if ($helper.Count -ne 1) { throw "Missing exact node application selector: $name" }
        . ([scriptblock]::Create($helper[0].Extent.Text))
    }
    $apps=@(Get-Command -Name node.exe -CommandType Application -ErrorAction Stop)
    $firstExpected=Join-Path $first 'node.exe'
    $secondExpected=Join-Path $second 'node.exe'
    $pathComparison = if ($IsWindows) { [StringComparison]::OrdinalIgnoreCase } else { [StringComparison]::Ordinal }
    $actual=Resolve-FixtureNodeExecutable
    if ($actual -isnot [string] -or -not [string]::Equals($actual,$firstExpected,$pathComparison)) { throw 'Expected exactly one first native PATH application' }
    # Binding of the real cmdlet succeeds with the exact scalar; WhatIf never executes mock files.
    Start-Process -FilePath $actual -WhatIf -PassThru -ErrorAction Stop | Out-Null
    $env:PATH=$second+[IO.Path]::PathSeparator+$first
    if (-not [string]::Equals((Resolve-FixtureNodeExecutable),$secondExpected,$pathComparison)) { throw 'PATH application order changed' }
    $env:PATH=$first
    if (-not [string]::Equals((Resolve-FixtureNodeExecutable),$firstExpected,$pathComparison)) { throw 'Single native application changed' }
    function Refuses-NodePath([scriptblock]$action) {
        $failed=$false
        try { & $action | Out-Null } catch { $failed=$true }
        if (-not $failed) { throw 'Malformed native application selection accepted' }
    }
    Refuses-NodePath { Select-FixtureNodeExecutable @() }
    Refuses-NodePath { Select-FixtureNodeExecutable @((Get-Command Get-Item),$apps[0]) }
    Refuses-NodePath { Select-FixtureNodeExecutable @([pscustomobject]@{Source=$firstExpected;CommandType='Application'}) }
    Refuses-NodePath { Select-FixtureNodeExecutable @((Get-Command foreign.exe -CommandType Application)) }
    [IO.File]::Delete($firstExpected)
    Refuses-NodePath { Select-FixtureNodeExecutable $apps }
    $env:PATH=$empty
    Refuses-NodePath { Resolve-FixtureNodeExecutable }
    # Ensure the exact navigation launch uses the validated scalar, not a
    # repaired but unused helper. Do not inspect or invoke any native process.
    $launch=@($ast.FindAll({param($n) $n -is [Management.Automation.Language.CommandAst] -and
        $n.GetCommandName() -ceq 'Start-Process' -and $n.Extent.Text.Contains('tools/candidate-navigation-page.cjs')},$true))
    if ($launch.Count -ne 1 -or $launch[0].Extent.Text -cnotmatch 'Start-Process -FilePath \$nodeExecutable\s') {
        throw 'Owned navigation fixture does not use exact validated executable'
    }
    $selection=@($ast.FindAll({param($n) $n -is [Management.Automation.Language.AssignmentStatementAst] -and
        $n.Left.Extent.Text -ceq '$nodeExecutable' -and $n.Right.Extent.Text -ceq 'Resolve-FixtureNodeExecutable'},$true))
    if ($selection.Count -ne 1) { throw 'Owned navigation launcher scalar did not originate from exact selector' }
    Write-Output 'PASS: duplicate/reversed/single native PATH selection, scalar FilePath binding, malformed/missing/non-Application inputs refused'
} finally {
    $env:PATH=$originalPath
    [IO.Directory]::Delete($pathRoot,$true)
}
