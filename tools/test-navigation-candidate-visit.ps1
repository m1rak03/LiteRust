# Pure assertion, extracted from the actual upgrade harness. No DPAPI/profile/installer access.
$ErrorActionPreference = 'Stop'
$ast = [System.Management.Automation.Language.Parser]::ParseFile(
    (Join-Path $PSScriptRoot 'test-office-candidate-upgrade-windows.ps1'),[ref]$null,[ref]$null)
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
