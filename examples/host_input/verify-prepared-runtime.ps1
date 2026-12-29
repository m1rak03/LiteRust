# Embedded constant, run read-only by the native fixture. No policy mutations.
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -cne 'true' -or $env:RUNNER_ENVIRONMENT -cne 'github-hosted' -or $env:RUNNER_OS -cne 'Windows' -or $env:RUNNER_ARCH -cne 'X64') { throw 'Hosted marker mismatch.' }
foreach ($hive in @([Microsoft.Win32.RegistryHive]::LocalMachine,[Microsoft.Win32.RegistryHive]::CurrentUser)) {
  foreach ($view in @([Microsoft.Win32.RegistryView]::Registry32,[Microsoft.Win32.RegistryView]::Registry64)) {
    $base = [Microsoft.Win32.RegistryKey]::OpenBaseKey($hive,$view)
    try {
      $k = $base.OpenSubKey('Software\Policies\Microsoft\Edge\WebView2',$false)
      if ($null -ne $k) { $k.Dispose(); throw 'WebView2 policy exists; stop.' }
    } finally { $base.Dispose() }
  }
}
$identity = [System.Security.Principal.WindowsIdentity]::GetCurrent()
try {
  $principal = [Security.Principal.WindowsPrincipal]::new($identity)
  if ($principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) { throw 'Run the test as a normal user.' }
} finally { $identity.Dispose() }
$runtime = $env:LITERUST_FIXED_FIXTURE_RUNTIME
if ((Get-Volume -DriveLetter $runtime.Substring(0,1)).FileSystem -ne 'NTFS') { throw 'Expected local NTFS volume.' }
foreach ($p in @($env:LITERUST_FIXED_FIXTURE_CAB,$env:LITERUST_FIXED_FIXTURE_IMAGE)) {
  $sig = Get-AuthenticodeSignature -LiteralPath $p
  if ($sig.Status -ne 'Valid' -or $null -eq $sig.SignerCertificate -or
      $sig.SignerCertificate.GetNameInfo([System.Security.Cryptography.X509Certificates.X509NameType]::SimpleName,$false) -ne 'Microsoft Corporation') { throw 'Microsoft Authenticode trust not verified.' }
}
if ((Get-Item -LiteralPath $env:LITERUST_FIXED_FIXTURE_IMAGE).VersionInfo.ProductVersion -cne $env:LITERUST_FIXED_FIXTURE_VERSION) { throw 'Image version mismatch.' }
# v159 permission presence gate only, not a claim of effective access. Caller
# must have prepared and reviewed ACLs without altering system permissions.
$rules = (Get-Acl -LiteralPath $runtime).GetAccessRules($true,$true,[Security.Principal.SecurityIdentifier])
foreach ($sid in @('S-1-15-2-1','S-1-15-2-2')) {
  $good = @($rules | Where-Object {
    $_.IdentityReference.Value -eq $sid -and $_.AccessControlType -eq 'Allow' -and
    ($_.FileSystemRights -band [Security.AccessControl.FileSystemRights]::ReadAndExecute) -eq [Security.AccessControl.FileSystemRights]::ReadAndExecute -and
    ($_.InheritanceFlags -band 3) -eq 3 -and ($_.PropagationFlags -band [Security.AccessControl.PropagationFlags]::InheritOnly) -eq 0
  })
  if ($good.Count -eq 0 -or @($rules | Where-Object { $_.IdentityReference.Value -eq $sid -and $_.AccessControlType -eq 'Deny' }).Count -ne 0) { throw 'Required Fixed runtime ACL absent or denied.' }
}
'fixed-trust-checked'
