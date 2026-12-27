# Deterministic test of the candidate's owned profile read. No installer, DPAPI
# call, user profile, registry, or real browser is accessed by this test.
$ErrorActionPreference = 'Stop'
$scriptPath = Join-Path $PSScriptRoot 'test-office-candidate-upgrade-windows.ps1'
$tokens = $null
$parseErrors = $null
$ast = [System.Management.Automation.Language.Parser]::ParseFile($scriptPath, [ref]$tokens, [ref]$parseErrors)
if ($parseErrors.Count) { throw 'Candidate upgrade script does not parse' }
$reader = @($ast.FindAll({
    param($node)
    $node -is [System.Management.Automation.Language.FunctionDefinitionAst] -and $node.Name -ceq 'Read-FixtureProfileBytes'
}, $true))
if ($reader.Count -ne 1) { throw 'Candidate upgrade script lacks the single bounded profile-read helper' }
# Load only the helper body, not the candidate script's Windows/installer work.
. ([scriptblock]::Create($reader[0].Extent.Text))

$assertion = @($ast.FindAll({
    param($node)
    $node -is [System.Management.Automation.Language.FunctionDefinitionAst] -and $node.Name -ceq 'Assert-FixtureProfile'
}, $true))
if ($assertion.Count -ne 1) { throw 'Candidate upgrade script lacks the profile assertion' }
$calls = @($assertion[0].Body.FindAll({
    param($node)
    $node -is [System.Management.Automation.Language.CommandAst] -and $node.GetCommandName() -ceq 'Read-FixtureProfileBytes'
}, $true))
if ($calls.Count -ne 1) { throw 'Candidate profile assertion must read exactly once through the helper' }

# Static .NET throws produce PowerShell's actual MethodInvocationException
# wrapper even on the portable runner; the synthetic HRESULT remains exact.
Add-Type -TypeDefinition @'
using System;
using System.IO;
using System.Security.Cryptography;
public static class LiteRustProfileReadFaults {
    public static byte[] Io(int hresult) {
        throw new IOException("synthetic read I/O", hresult);
    }
    public static byte[] Access() {
        throw new UnauthorizedAccessException("synthetic access denial");
    }
    public static byte[] Missing() {
        throw new FileNotFoundException("synthetic file missing");
    }
    public static byte[] Invalid() {
        throw new InvalidDataException("synthetic invalid data");
    }
    public static byte[] Dpapi() {
        throw new CryptographicException("synthetic DPAPI failure");
    }
    private sealed class DifferentError : Exception {
        public DifferentError() : base("synthetic unrelated exception") { HResult = unchecked((int)0x80070020); }
    }
    public static byte[] OtherType() {
        throw new DifferentError();
    }
}
'@

function Reset-Fixture {
    $script:reads = 0
    $script:delays = 0
}
function Start-Sleep([int]$Milliseconds) {
    if ($Milliseconds -ne 100) { throw "Unexpected profile-read delay: $Milliseconds" }
    $script:delays++
}
function Assert-Counts([int]$Reads, [int]$Delays, [string]$Label) {
    if ($script:reads -ne $Reads -or $script:delays -ne $Delays) {
        throw "$Label : expected $Reads reads/$Delays waits, got $script:reads/$script:delays"
    }
}
function Assert-Bytes($Bytes, [string]$Expected) {
    if ($Bytes -isnot [byte[]] -or [Convert]::ToHexString($Bytes) -cne $Expected) {
        throw 'Owned profile reader changed raw byte contents or type'
    }
}
function Assert-ReadFailure([scriptblock]$ReadOnce, [string]$Expected, [int]$Reads, [int]$Delays) {
    Reset-Fixture
    $caught = $null
    try { $null = Read-FixtureProfileBytes -ReadOnce $ReadOnce }
    catch { $caught = $_ }
    if ($null -eq $caught -or $caught.Exception.Message -notmatch $Expected) {
        throw "Incorrect or missing read failure for $Expected : $caught"
    }
    Assert-Counts $Reads $Delays $Expected
}

Reset-Fixture
$bytes = Read-FixtureProfileBytes -ReadOnce {
    $script:reads++
    if ($script:reads -eq 1) { [LiteRustProfileReadFaults]::Io(0x80070020) }
    if ($script:reads -eq 2) { [LiteRustProfileReadFaults]::Io(0x80070021) }
    if ($script:reads -eq 3) { [LiteRustProfileReadFaults]::Access() }
    return ,([byte[]]@(0, 17, 255))
}
Assert-Bytes $bytes '0011FF'
Assert-Counts 4 3 'wrapped sharing, lock and access errors'

Reset-Fixture
$bytes = Read-FixtureProfileBytes -ReadOnce {
    $script:reads++
    if ($script:reads -eq 1) {
        throw [IO.IOException]::new('synthetic direct sharing violation', 0x80070020)
    }
    return ,([byte[]]@(42))
}
Assert-Bytes $bytes '2A'
Assert-Counts 2 1 'direct IOException'

Assert-ReadFailure { $script:reads++; [LiteRustProfileReadFaults]::Io(0x80070020) } 'synthetic read I/O' 51 50
Assert-ReadFailure { $script:reads++; [LiteRustProfileReadFaults]::Access() } 'synthetic access denial' 51 50
Assert-ReadFailure { $script:reads++; [LiteRustProfileReadFaults]::Missing() } 'synthetic file missing' 1 0
Assert-ReadFailure { $script:reads++; [LiteRustProfileReadFaults]::Invalid() } 'synthetic invalid data' 1 0
Assert-ReadFailure { $script:reads++; [LiteRustProfileReadFaults]::Dpapi() } 'synthetic DPAPI failure' 1 0
Assert-ReadFailure { $script:reads++; [LiteRustProfileReadFaults]::OtherType() } 'synthetic unrelated exception' 1 0
Assert-ReadFailure { $script:reads++; [LiteRustProfileReadFaults]::Io(0x80004005) } 'synthetic read I/O' 1 0
Assert-ReadFailure { $script:reads++; throw 'synthetic marker mismatch' } 'synthetic marker mismatch' 1 0

# Reader must not interpret or retry returned bytes, even empty or invalid
# DPAPI/marker content. The existing Assert-FixtureProfile rejects bad data.
Reset-Fixture
$bytes = Read-FixtureProfileBytes -ReadOnce { $script:reads++; return ,([byte[]]@()) }
Assert-Bytes $bytes ''
Assert-Counts 1 0 'empty byte result'
Reset-Fixture
$bytes = Read-FixtureProfileBytes -ReadOnce { $script:reads++; return ,([byte[]]@(255)) }
Assert-Bytes $bytes 'FF'
Assert-Counts 1 0 'invalid header bytes'

# Default path is the exact candidate's profileFile variable; no neighbouring
# backup may be returned when that one file is missing.
$root = [IO.Directory]::CreateTempSubdirectory('literust-owned-profile-reader-')
try {
    $profileFile = Join-Path $root.FullName 'browser-data.json'
    [IO.File]::WriteAllBytes($profileFile, [byte[]]@(0, 255, 3))
    Reset-Fixture
    Assert-Bytes (Read-FixtureProfileBytes) '00FF03'
    Assert-Counts 0 0 'fixed fixture path'
    Move-Item -LiteralPath $profileFile -Destination (Join-Path $root.FullName 'browser-data.json.bak')
    $caught = $null
    try { $null = Read-FixtureProfileBytes } catch { $caught = $_ }
    if ($null -eq $caught) { throw 'Missing fixture file was replaced with an unrelated backup' }
    Assert-Counts 0 0 'missing fixed fixture path'
} finally {
    Remove-Item -LiteralPath $root.FullName -Recurse -Force
}
Write-Output 'PASS: exact owned fixture bytes; Windows wrapped/direct sharing/access retries are bounded; persistent, missing, cryptographic, invalid and unrelated errors are not hidden'

# The package wrapper explicitly checks LASTEXITCODE. A successful PowerShell
# script that only runs cmdlets/.NET calls can inherit a previous native exit
# status (or null). Require an explicit zero only after the final upgrade
# try/finally; do not treat a terminating error as success.
$completion = $ast.EndBlock.Statements[-1]
if ($completion -isnot [System.Management.Automation.Language.ExitStatementAst] -or
    $completion.Extent.Text.Trim() -cne 'exit 0') {
    throw 'Candidate upgrade script must explicitly return zero after successful validation and cleanup'
}
$exitRoot = [IO.Directory]::CreateTempSubdirectory('literust-upgrade-exit-fixture-')
try {
    $success = Join-Path $exitRoot.FullName 'success.ps1'
    $failure = Join-Path $exitRoot.FullName 'failure.ps1'
    $tail = $completion.Extent.Text
    @('try { Write-Output "validated fixture" } finally { Write-Output "cleanup" }', $tail) |
        Set-Content -LiteralPath $success -Encoding utf8
    @('try { throw "fixture failure" } finally { Write-Output "cleanup" }', $tail) |
        Set-Content -LiteralPath $failure -Encoding utf8
    $global:LASTEXITCODE = 23
    & $success | Out-Null
    if ($LASTEXITCODE -ne 0) { throw 'Successful script retained an unrelated exit status' }
    $global:LASTEXITCODE = 23
    $caught = $false
    try { & $failure | Out-Null } catch { $caught = $_.Exception.Message -match 'fixture failure' }
    if (-not $caught -or $LASTEXITCODE -eq 0) { throw 'Terminating validation error was converted into success' }
} finally {
    Remove-Item -LiteralPath $exitRoot.FullName -Recurse -Force
}
Write-Output 'PASS: successful owned upgrade completion explicitly reports exit 0; terminating validation errors still fail'
