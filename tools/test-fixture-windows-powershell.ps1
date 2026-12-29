# Pure regression: no Windows process, UIA, profile, executable or native input.
$ErrorActionPreference='Stop'
$PSModuleAutoLoadingPreference='None'
. ([IO.Path]::Combine($PSScriptRoot,'fixture-windows-powershell.ps1'))

function Refuses([scriptblock]$action) {
    $rejected=$false
    try { $null=& $action } catch { $rejected=$true }
    if (-not $rejected) { throw 'Expected fixture admission refusal' }
}
$work=[IO.Path]::Combine([IO.Path]::GetTempPath(),'literust-powershell-policy-'+[Guid]::NewGuid().ToString('N'))
[void][IO.Directory]::CreateDirectory($work)
try {
    # Exact bytes, literal path containing glob characters, no encoding or
    # text conversion (all 256 possible byte values, including NUL).
    $literal=[IO.Path]::Combine($work,'[exact].bin')
    [IO.File]::WriteAllBytes($literal,[byte[]](0..255))
    $known='40aff2e9d2d8922e47afd4648e6967497158785fbd1da870e7110266bf944880'
    if ((Get-ExactFixtureSha256 $literal) -cne $known) { throw 'Known binary SHA256 mismatch' }
    $exclusive=[IO.File]::Open($literal,[IO.FileMode]::Open,[IO.FileAccess]::ReadWrite,[IO.FileShare]::None)
    try { $exclusive.Position=255;$exclusive.WriteByte(0) } finally { $exclusive.Dispose() }
    if ((Get-ExactFixtureSha256 $literal) -ceq $known) { throw 'Changed bytes were accepted as the checked executable' }
    [IO.File]::WriteAllBytes($literal,[byte[]]@())
    if ((Get-ExactFixtureSha256 $literal) -cne 'e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855') {throw 'Empty file SHA256 mismatch'}
    [IO.File]::Delete($literal)
    Refuses {Get-ExactFixtureSha256 $literal}
    'PASS: module-independent SHA256 exact bytes, mutation refused, literal path, disposed stream, empty and missing file'

    # Only configure a ProcessStartInfo; never launch the dummy executable.
    $legacyHome=[IO.Path]::Combine([string[]]@($work,'System32','WindowsPowerShell','v1.0'))
    $moduleRoot=[IO.Path]::Combine($legacyHome,'Modules')
    $shell=[IO.Path]::Combine($legacyHome,'powershell.exe')
    [void][IO.Directory]::CreateDirectory($moduleRoot)
    [IO.File]::WriteAllBytes($shell,[byte[]]@(0x4d,0x5a))
    $spec=[Diagnostics.ProcessStartInfo]::new()
    $spec.FileName=$shell
    $spec.EnvironmentVariables['PSModulePath']='foreign-user-or-PowerShell7-module-path'
    $parentModules=$env:PSModulePath
    Set-FixtureSystemPowerShellModules $spec $work
    if ($spec.EnvironmentVariables['PSModulePath'] -cne $moduleRoot -or $env:PSModulePath -cne $parentModules) {throw 'Module path scope changed'}
    $spec.FileName=[IO.Path]::Combine($work,'another-shell.exe')
    Refuses {Set-FixtureSystemPowerShellModules $spec $work}
    $spec.FileName=$shell
    [IO.Directory]::Delete($moduleRoot)
    Refuses {Set-FixtureSystemPowerShellModules $spec $work}
    [void][IO.Directory]::CreateDirectory($moduleRoot)
    [IO.File]::Delete($shell)
    Refuses {Set-FixtureSystemPowerShellModules $spec $work}
    'PASS: child-only exact in-box module scope; wrong executable and missing system paths refused'

    # PowerShell automatic variables are case-insensitive. The native driver's
    # local Home-page readiness marker must never assign the immutable HOME.
    foreach($filename in @('test-window-lifecycle-close.ps1','fixture-windows-powershell.ps1')) {
        $errors=$null;$tokens=$null
        $ast=[Management.Automation.Language.Parser]::ParseFile([IO.Path]::Combine($PSScriptRoot,$filename),[ref]$tokens,[ref]$errors)
        if ($errors.Count) {throw 'Legacy fixture parser failure'}
        $invalid=$ast.FindAll({param($n) $n -is [Management.Automation.Language.AssignmentStatementAst] -and
            $n.Left -is [Management.Automation.Language.VariableExpressionAst] -and
            $n.Left.VariablePath.UserPath -ieq 'HOME'},$true)
        if ($invalid.Count) {throw 'Read-only automatic HOME variable assigned'}
    }
    'PASS: neither native helper assigns immutable automatic HOME'
} finally { [IO.Directory]::Delete($work,$true) }
