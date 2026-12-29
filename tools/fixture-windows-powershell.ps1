# Only the private native acceptance helpers use this file. Do not depend on
# an autoloaded PowerShell module for the executable integrity check.
function Get-ExactFixtureSha256([string]$LiteralPath) {
    $stream=[IO.File]::Open($LiteralPath,[IO.FileMode]::Open,[IO.FileAccess]::Read,[IO.FileShare]::Read)
    try {
        $algorithm=[Security.Cryptography.SHA256]::Create()
        try {
            return [BitConverter]::ToString($algorithm.ComputeHash($stream)).Replace('-','').ToLowerInvariant()
        } finally { $algorithm.Dispose() }
    } finally { $stream.Dispose() }
}

function Get-FixtureSystemPowerShellHome([string]$SystemRoot) {
    if (-not [IO.Path]::IsPathRooted($SystemRoot)) { throw 'Missing absolute Windows system directory' }
    $legacyHome=[IO.Path]::GetFullPath([IO.Path]::Combine([string[]]@($SystemRoot,'System32','WindowsPowerShell','v1.0')))
    if (-not [IO.File]::Exists([IO.Path]::Combine($legacyHome,'powershell.exe')) -or
        -not [IO.Directory]::Exists([IO.Path]::Combine($legacyHome,'Modules'))) {
        throw 'In-box Windows PowerShell executable or system modules are unavailable'
    }
    return $legacyHome
}

function Set-FixtureSystemPowerShellModules([Diagnostics.ProcessStartInfo]$Spec,[string]$SystemRoot) {
    $legacyHome=Get-FixtureSystemPowerShellHome $SystemRoot
    if (-not [string]::Equals($Spec.FileName,[IO.Path]::Combine($legacyHome,'powershell.exe'),[StringComparison]::OrdinalIgnoreCase)) {
        throw 'Unexpected native fixture shell executable'
    }
    # Child only. Never inherit PowerShell 7 or user module locations.
    $Spec.EnvironmentVariables['PSModulePath']=[IO.Path]::Combine($legacyHome,'Modules')
}

function Enter-FixtureSystemPowerShell {
    $legacyHome=Get-FixtureSystemPowerShellHome $env:SystemRoot
    if ($PSVersionTable.PSEdition -cne 'Desktop' -or
        -not [string]::Equals($PSHOME,$legacyHome,[StringComparison]::OrdinalIgnoreCase)) {
        throw 'Native UIA helper requires in-box Windows PowerShell'
    }
    # Windows PowerShell startup can populate default module locations; retain
    # only its own in-box modules before any accessibility/provider cmdlet.
    $env:PSModulePath=[IO.Path]::Combine($legacyHome,'Modules')
}
