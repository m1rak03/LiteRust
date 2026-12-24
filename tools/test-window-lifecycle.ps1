param([Parameter(Mandatory = $true)][string]$Exe)
$ErrorActionPreference = 'Stop'
$browserPath = (Resolve-Path -LiteralPath $Exe).Path
$temp = if ($env:RUNNER_TEMP) { $env:RUNNER_TEMP } else { [IO.Path]::GetTempPath() }
$fixture = (New-Item -ItemType Directory (Join-Path $temp ('literust-window-test-' + [Guid]::NewGuid().ToString('N')))).FullName
$root = Join-Path $fixture 'LiteRustBrowser'
$logFile = Join-Path $root 'diagnostics/startup.log'
$stateFile = Join-Path $root 'browser-data.json'
$processes = [Collections.Generic.List[Diagnostics.Process]]::new()

function Start-FixtureBrowser([string]$Arguments = '--profile main') {
    $info = [Diagnostics.ProcessStartInfo]::new()
    $info.FileName = $browserPath
    $info.Arguments = $Arguments
    $info.UseShellExecute = $false
    $info.CreateNoWindow = $true
    $info.WindowStyle = 'Hidden'
    $info.EnvironmentVariables['LOCALAPPDATA'] = $fixture
    $process = [Diagnostics.Process]::Start($info)
    $processes.Add($process)
    return $process
}

function Wait-Condition([scriptblock]$Condition, [string]$Description) {
    $deadline = [DateTime]::UtcNow.AddSeconds(20)
    do {
        if (& $Condition) { return }
        Start-Sleep -Milliseconds 200
    } while ([DateTime]::UtcNow -lt $deadline)
    if (Test-Path $logFile) { Get-Content -LiteralPath $logFile | Write-Host }
    throw $Description
}

function Test-ReadyWindows([int]$Count) {
    if (-not (Test-Path $logFile)) { return $false }
    $log = Get-Content -LiteralPath $logFile -Raw
    return ([regex]::Matches($log, 'Toolbar JavaScript ready').Count -ge $Count)
}

function Test-SavedGroup {
    $data = Read-FixtureState
    if ($null -eq $data) { return $false }
    $all = @($data) + @($data.additional_windows)
    foreach ($window in $all) {
        $group = $window.tab_groups.entries | Where-Object { $_.id -eq 7 }
        if ($group -and $group.title -eq 'Research' -and $group.pinned -and $group.collapsed -and
            ($window.split.panes -join ",") -eq "17,29" -and $window.split.axis -eq "vertical" -and $window.split.percent -eq 41 -and
            $window.split.focus -eq 'second' -and $window.tabs[0].group -eq 7 -and $window.tabs[1].group -eq 7 -and
            $window.tabs[$window.active].id -eq 29 -and $window.tabs[$window.active].url -eq 'literust://history') { return $true }
    }
    return $false
}

function Read-FixtureState {
    try {
        $bytes = [IO.File]::ReadAllBytes($stateFile)
        $magic = [Text.Encoding]::ASCII.GetBytes("LiteRustDPAPI1`0")
        $payload = [byte[]]$bytes[$magic.Length..($bytes.Length - 1)]
        $json = [Security.Cryptography.ProtectedData]::Unprotect($payload, $null, 'CurrentUser')
        [Text.Encoding]::UTF8.GetString($json) | ConvertFrom-Json
    } catch {
        return $null
    }
}

try {
    if ($PSVersionTable.PSEdition -eq 'Desktop') {
        Add-Type -AssemblyName System.Security
    } else {
        Add-Type -AssemblyName System.Security.Cryptography.ProtectedData
    }
    New-Item -ItemType Directory -Path $root | Out-Null
    # History has an independent page WebView; the bookmark manager is a toolbar-only service.
    $seed = '{"tabs":[{"id":17,"url":"literust://newtab","title":"First tab","group":7},{"id":29,"url":"literust://history","title":"Second tab","group":7}],"active":1,"account_prompt_seen":true,"split":{"panes":[17,29],"axis":"vertical","percent":41,"focus":"second"},"tab_groups":{"last_id":7,"entries":[{"id":7,"title":"Research","color":"teal","pinned":true,"collapsed":true}]}}'
    [IO.File]::WriteAllText($stateFile, $seed, [Text.UTF8Encoding]::new($false))
    $first = Start-FixtureBrowser
    Wait-Condition { (Test-ReadyWindows 1) -and -not $first.HasExited } 'Primary window did not become ready'

    $relay = Start-FixtureBrowser '--profile main --new-window'
    if (-not $relay.WaitForExit(8000) -or $relay.ExitCode -ne 0) {
        throw 'New window request did not reach the existing profile process'
    }
    Wait-Condition { (Test-ReadyWindows 2) -and (Read-FixtureState).additional_windows.Count -eq 1 } 'The second window was not saved'
    Wait-Condition { Test-SavedGroup } 'The selected tab or group was lost while opening another window'

    # A deliberate interruption of this fixture covers recovery without a shutdown event.
    $first.Kill()
    if (-not $first.WaitForExit(10000)) { throw 'Interrupted fixture process did not exit' }
    Remove-Item -LiteralPath $logFile
    $restored = Start-FixtureBrowser
    Wait-Condition { (Test-ReadyWindows 2) -and -not $restored.HasExited } 'The two windows were not restored after interruption'
    Wait-Condition { Test-SavedGroup } 'The selected tab or group was lost after crash recovery'

    Wait-Condition {
        $restored.Refresh()
        $restored.MainWindowHandle -ne [IntPtr]::Zero
    } 'Restored windows did not become visible'
    if (-not $restored.CloseMainWindow()) { throw 'Could not close one fixture window' }
    Wait-Condition {
        $saved = Read-FixtureState
        $null -ne $saved -and $saved.additional_windows.Count -eq 0 -and -not $restored.HasExited
    } 'Closing one window affected its sibling'
    $restored.Refresh()
    if (-not $restored.CloseMainWindow() -or -not $restored.WaitForExit(10000)) {
        throw 'Closing the last fixture window did not exit the profile process'
    }
    Write-Output 'PASS: ordinary window opening, crash recovery, group and split restore, and independent closure'

    $namedSeed = $seed.Substring(0, $seed.Length - 1) +
        ',"workspace":{"current":1},"workspaces":[{"id":1,"name":"Research"},{"id":2,"name":"Study"}],' +
        '"additional_windows":[{"workspace":{"current":2},"tabs":[{"id":1,"url":"literust://history","title":"Study tab"}]}]}'
    [IO.File]::WriteAllText($stateFile, $namedSeed, [Text.UTF8Encoding]::new($false))
    Remove-Item -LiteralPath $logFile
    $parallel = Start-FixtureBrowser
    Wait-Condition {
        $saved = Read-FixtureState
        $ids = @($saved.workspace.current) + @($saved.additional_windows.workspace.current)
        (Test-ReadyWindows 2) -and (1 -in $ids) -and (2 -in $ids) -and (Test-SavedGroup)
    } 'Two separate workspaces were not restored together'
    $parallel.Refresh()
    if (-not $parallel.CloseMainWindow()) { throw 'Could not close workspace window' }
    Wait-Condition {
        $saved = Read-FixtureState
        $closed = $saved.workspaces | Where-Object { $_.id -ne $saved.workspace.current }
        $null -ne $saved -and $saved.additional_windows.Count -eq 0 -and $closed.session.tabs.Count -gt 0 -and -not $parallel.HasExited
    } 'Closing one workspace lost its saved tabs or affected the other window'
    $parallel.Refresh()
    if (-not $parallel.CloseMainWindow() -or -not $parallel.WaitForExit(10000)) { throw 'The last workspace window did not close' }
    Write-Output 'PASS: two workspaces restored together and a closed workspace retained its session'
} finally {
    foreach ($process in $processes) {
        if (-not $process.HasExited) {
            try {
                $process.Kill()
                [void]$process.WaitForExit(5000)
            } catch {
                if (-not $process.HasExited) { throw }
            }
        }
        $process.Dispose()
    }
}
