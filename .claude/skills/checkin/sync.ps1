<#
.SYNOPSIS
    The sync's acting step: merge a target of upstream's main into the fork's main through the fork's CI.

.DESCRIPTION
    -Target <hash>: merges the target (the digest's syncTarget) into main on a new dated sync/ branch in
    the sync worktree, pushes the branch to the fork, records the sync in the state, runs the fork's CI on
    it with fork-ci.ps1 (one look a minute, a timeout or infrastructure failure rerun once), then finishes it.

    -Target <hash> -AllowConflict: for the target of a syncConflict that recorded decisions settle. A merge
    that conflicts stays in the sync worktree, unpushed; the sync is recorded as resolving and the files are
    printed (syncResolving). Resolve them there and stage them, then run -Continue; or -Abort.

    -Continue: commits the resolved merge, pushes the sync branch and goes on as -Target does.
    -Abort: drops a sync that waits for its conflicts to be resolved; main and the fork are untouched.

    -Resume: finishes the sync the state records (a run left going by an earlier check-in): follows its
    run with fork-ci.ps1 -RunId, then finishes it.

    Finishing: when every job passed, main is fast-forwarded in the main checkout and pushed to the fork,
    but only when that checkout is on main, clean, nothing runs from it, main has not moved since the merge,
    and main holds nothing the fork's main lacks. Prints one item as JSON: syncMerged, syncFailed (main
    untouched; becomes a fork ticket, and its target is not merged again while that ticket is open),
    syncWaiting (passed, main can't move yet; the sync stays recorded) or syncStale (main moved; the sync is
    dropped and the next check-in merges again). The CI wait takes about 40 minutes: run it in the background.

.EXAMPLE
    & .claude\skills\checkin\sync.ps1 -Target 1bd3df34499750640c7cb8704e834e70302eb7ec
    & .claude\skills\checkin\sync.ps1 -Target 2c4e6f8a0b1d3f5a7c9e1b3d5f7a9c1e3b5d7f9a -AllowConflict
    & .claude\skills\checkin\sync.ps1 -Continue
    & .claude\skills\checkin\sync.ps1 -Resume
#>
param(
    [Parameter(Mandatory, ParameterSetName = 'start')] [string] $Target,
    [Parameter(ParameterSetName = 'start')] [switch] $AllowConflict,
    [Parameter(Mandatory, ParameterSetName = 'resume')] [switch] $Resume,
    [Parameter(Mandatory, ParameterSetName = 'continue')] [switch] $Continue,
    [Parameter(Mandatory, ParameterSetName = 'abort')] [switch] $Abort,
    [string] $StatePath = 'C:\Code\lightcraft-work\checkin\state.json',
    [string] $Repo,
    [string] $Worktree = 'C:\Code\lightcraft-work\wt\upstream-sync',
    [string] $TempDir = 'C:\Code\lightcraft-work\logs\checkin',
    [string] $Fork = 'JS3910/lightcraft'
)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot/lib/load.ps1"

if (-not $Repo) { $Repo = Get-ForkCheckout }
$forkRepo = $Fork
# No GetNewClosure: its new module scope cannot see the functions load.ps1 put in this script's scope.
$forkCi = { param($Branch, $RunId) Invoke-ForkCiScript -Branch $Branch -RunId $RunId -Fork $forkRepo }
$result = switch ($PSCmdlet.ParameterSetName) {
    'resume' { Complete-UpstreamSync -Repo $Repo -StatePath $StatePath -ForkCi $forkCi }
    'continue' { Continue-UpstreamSync -Repo $Repo -StatePath $StatePath -ForkCi $forkCi -TempDir $TempDir }
    'abort' { Stop-UpstreamSync -Repo $Repo -StatePath $StatePath }
    default {
        Start-UpstreamSync -Repo $Repo -Target $Target -StatePath $StatePath -Worktree $Worktree -ForkCi $forkCi `
            -TempDir $TempDir -AllowConflict:$AllowConflict
    }
}
if (-not $result) { Write-Host 'No sync is recorded.'; return }
$result | ConvertTo-Json -Depth 10
