<#
.SYNOPSIS
    The sync's acting step: merge a target of upstream's main into the fork's main through the fork's CI.

.DESCRIPTION
    -Target <hash>: merges the target (the digest's syncTarget) into main on a new dated sync/ branch in
    the sync worktree, pushes the branch to the fork, records the sync in the state, runs the fork's CI on
    it with fork-ci.ps1 (one look a minute, a timeout or infrastructure failure rerun once), then finishes it.

    -Resume: finishes the sync the state records (a run left going by an earlier check-in): follows its
    run with fork-ci.ps1 -RunId, then finishes it.

    Finishing: when every job passed, main is fast-forwarded in the main checkout and pushed to the fork,
    but only when that checkout is on main, clean, nothing runs from it, and main has not moved since the
    merge. Prints one item as JSON: syncMerged, syncFailed (main untouched; becomes a fork ticket),
    syncWaiting (passed, main can't move yet; the sync stays recorded) or syncStale (main moved; the sync
    is dropped and the next check-in merges again). The CI wait takes about 40 minutes: run it in the background.

.EXAMPLE
    & .claude\skills\checkin\sync.ps1 -Target 1bd3df34499750640c7cb8704e834e70302eb7ec
    & .claude\skills\checkin\sync.ps1 -Resume
#>
param(
    [Parameter(Mandatory, ParameterSetName = 'start')] [string] $Target,
    [Parameter(Mandatory, ParameterSetName = 'resume')] [switch] $Resume,
    [string] $StatePath = 'C:\Code\lightcraft-work\checkin\state.json',
    [string] $Repo,
    [string] $Worktree = 'C:\Code\lightcraft-work\wt\upstream-sync',
    [string] $Fork = 'JS3910/lightcraft'
)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot/lib/load.ps1"

if (-not $Repo) { $Repo = Get-ForkCheckout }
$forkCi = { param($Branch, $RunId) Invoke-ForkCiScript -Branch $Branch -RunId $RunId -Fork $Fork }.GetNewClosure()
$result = if ($Resume) {
    Complete-UpstreamSync -Repo $Repo -StatePath $StatePath -ForkCi $forkCi
} else {
    Start-UpstreamSync -Repo $Repo -Target $Target -StatePath $StatePath -Worktree $Worktree -ForkCi $forkCi
}
if (-not $result) { Write-Host 'No sync is recorded.'; return }
$result | ConvertTo-Json -Depth 10
