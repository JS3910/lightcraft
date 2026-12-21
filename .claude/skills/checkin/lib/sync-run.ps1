# The sync's acting steps, run by sync.ps1 (never by the gather): merge the target in the sync worktree,
# push it as a dated sync/ branch, run the fork's CI on it through fork-ci.ps1, and finish it: fast-forward
# main and push it when every job passed and the main checkout is clean with nothing running from it.
# State: state.sync = { branch, target, base, merge, startedAt, runId, conclusion } while a sync runs.
# The fork-ci call (-ForkCi) and the process list (-Running) are parameters, so tests stub them; without
# -Running, the processes are read once the run has ended, not when the wait starts.

function Invoke-SyncGit {
    # git -C $Repo <args> through Invoke-Native: stdout is the result, stderr only goes into the error.
    param([string] $Repo)
    $gitArgs = $args
    Invoke-Native { git -C $Repo @gitArgs }
}

function Get-SyncRev {
    param([string] $Repo, [string] $Rev)
    ([string](Invoke-SyncGit $Repo rev-parse --verify --quiet "$Rev^{commit}")).Trim()
}

function Invoke-ForkCiScript {
    # The default -ForkCi: fork-ci.ps1 on the sync branch, following $RunId when known. A sync recorded
    # before its run id was known is looked up by branch first, so a run that started is never started twice;
    # a failed lookup throws rather than start a second run.
    param([string] $Branch, $RunId, [string] $Fork = 'JS3910/lightcraft', [string] $Script = 'C:\Code\lightcraft-work\fork-ci.ps1')
    if (-not $RunId) {
        $json = Invoke-Native { gh run list -R $Fork --workflow CI --branch $Branch -L 1 --json databaseId }
        $found = @(($json -join "`n") | ConvertFrom-Json)
        if ($found.Count) { $RunId = $found[0].databaseId }
    }
    $ciArgs = @{ Branch = $Branch; Repo = $Fork }
    if ($RunId) { $ciArgs.RunId = [long]$RunId }
    $out = & $Script @ciArgs
    ($out -join "`n") | ConvertFrom-Json
}

function Get-SyncBehind {
    # How many commits of upstream's main $Rev lacks; $null when there is no upstream ref (tests).
    param([string] $Repo, [string] $Rev = 'main', [string] $UpstreamRef = 'upstream/main')
    $r = Invoke-NativeResult { git -C $Repo rev-parse --verify --quiet "$UpstreamRef^{commit}" }
    if ($r.exitCode -ne 0) { return $null }
    Get-RevCount $Repo "$Rev..$UpstreamRef"
}

function Get-MainCheckoutBlockers {
    # Why main may not move in the main checkout now: not on main, uncommitted changes, something running.
    param([string] $Repo, [string[]] $Running)
    $reasons = [Collections.Generic.List[string]]::new()
    $head = ([string](Invoke-NativeResult { git -C $Repo symbolic-ref --quiet --short HEAD }).out).Trim()
    if ($head -ne 'main') { $reasons.Add('notOnMain') }
    if (Invoke-SyncGit $Repo status --porcelain) { $reasons.Add('dirty') }
    $needle = "$((($Repo -replace '\\', '/').TrimEnd('/')))/"
    # The agent's own files (this script, run from the checkout's skill folder) are not the app or a build.
    $own = [regex]::Escape("$needle.claude/")
    $busy = @($Running | ForEach-Object { "$_" -replace "(?i)$own", '' } | Where-Object { $_.IndexOf($needle, [StringComparison]::OrdinalIgnoreCase) -ge 0 })
    if ($busy.Count) { $reasons.Add('running') }
    @($reasons)
}

function Complete-UpstreamSync {
    # Finishes the sync recorded in the state: waits for its run, then moves main or reports why not.
    # Returns one item: syncMerged, syncFailed, syncWaiting (passed; main can't move yet, the sync stays
    # recorded for the next check-in) or syncStale (main moved since the merge: the sync is dropped, the
    # next check-in merges again onto the new main). $null when no sync is recorded.
    param(
        [Parameter(Mandatory)] [string] $Repo,
        [Parameter(Mandatory)] [string] $StatePath,
        [scriptblock] $ForkCi = { param($Branch, $RunId) Invoke-ForkCiScript -Branch $Branch -RunId $RunId },
        [string[]] $Running,
        [string] $UpstreamRef = 'upstream/main'
    )
    $state = Read-CheckinState -Path $StatePath
    $sync = $state.sync
    if (-not $sync) { return $null }
    foreach ($key in 'runId', 'conclusion') { if (-not ($sync.PSObject.Properties.Name -contains $key)) { $sync | Add-Member $key $null } }

    $ci = & $ForkCi $sync.branch $sync.runId
    $sync.runId = $ci.runId
    $sync.conclusion = $ci.conclusion
    $facts = @{ branch = $sync.branch; target = $sync.target; merge = $sync.merge; runId = $ci.runId; url = $ci.url; conclusion = $ci.conclusion }

    if ($ci.conclusion -ne 'success') {
        $facts.failingJobs = @($ci.failingJobs)
        $facts.reruns = @($ci.reruns)
        $state.sync = $null
        Write-CheckinState -Path $StatePath -State $state
        return New-DigestItem 'syncFailed' 3 $facts
    }

    if ((Get-SyncRev $Repo main) -ne $sync.base) {
        $facts.base = $sync.base
        $facts.main = Get-SyncRev $Repo main
        $state.sync = $null
        Write-CheckinState -Path $StatePath -State $state
        return New-DigestItem 'syncStale' 2 $facts
    }

    if (-not $PSBoundParameters.ContainsKey('Running')) { $Running = Get-RunningCommandLines }
    $blockers = @(Get-MainCheckoutBlockers $Repo $Running)
    if ($blockers.Count) {
        $facts.reasons = $blockers
        Write-CheckinState -Path $StatePath -State $state
        return New-DigestItem 'syncWaiting' 3 $facts
    }

    $behindBefore = Get-SyncBehind $Repo main $UpstreamRef
    Invoke-SyncGit $Repo merge --ff-only --quiet $sync.merge | Out-Null
    Invoke-SyncGit $Repo push --quiet origin main | Out-Null
    $state.sync = $null
    Write-CheckinState -Path $StatePath -State $state
    $facts.from = $sync.base
    $facts.behindBefore = $behindBefore
    $facts.behindAfter = Get-SyncBehind $Repo main $UpstreamRef
    New-DigestItem 'syncMerged' 1 $facts
}

function Start-UpstreamSync {
    # Merges $Target into main on a new dated sync/ branch in the sync worktree, pushes it to the fork,
    # records the sync in the state, then finishes it (Complete-UpstreamSync). The target merges cleanly
    # by its search; a merge that stops anyway is aborted and thrown, leaving main and the state as they were.
    param(
        [Parameter(Mandatory)] [string] $Repo,
        [Parameter(Mandatory)] [string] $Target,
        [Parameter(Mandatory)] [string] $StatePath,
        [string] $Worktree = 'C:\Code\lightcraft-work\wt\upstream-sync',
        [DateTimeOffset] $Now = [DateTimeOffset]::Now,
        [scriptblock] $ForkCi = { param($Branch, $RunId) Invoke-ForkCiScript -Branch $Branch -RunId $RunId },
        [string[]] $Running,
        [string] $UpstreamRef = 'upstream/main',
        [string] $Trailer = 'Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>'
    )
    $state = Read-CheckinState -Path $StatePath
    if ($state.sync) { throw "A sync is recorded already ($($state.sync.branch)); finish it first (sync.ps1 -Resume)." }
    $base = Get-SyncRev $Repo main
    $target = Get-SyncRev $Repo $Target

    if (-not (Test-Path $Worktree)) {
        Invoke-SyncGit $Repo worktree prune | Out-Null
        Invoke-SyncGit $Repo worktree add --quiet --detach $Worktree $base | Out-Null
    }
    if (Invoke-SyncGit $Worktree status --porcelain) { throw "The sync worktree $Worktree has uncommitted changes; leave it for the user." }

    $stamp = $Now.ToString('yyyy-MM-dd', [Globalization.CultureInfo]::InvariantCulture)
    $branch = "sync/$stamp"
    $taken = @(Invoke-SyncGit $Repo for-each-ref --format='%(refname:short)' "refs/heads/$branch" "refs/remotes/origin/$branch")
    if ($taken.Count) { $branch = "sync/$stamp-$($Now.ToString('HHmm', [Globalization.CultureInfo]::InvariantCulture))" }
    Invoke-SyncGit $Worktree checkout --quiet -b $branch $base | Out-Null

    # Upstream's subjects carry "#N", which the fork's commit messages never do: the message names the hash only.
    $message = [IO.Path]::Combine([IO.Path]::GetTempPath(), "sync-message-$([guid]::NewGuid().ToString('n')).txt")
    Set-Content -LiteralPath $message -Encoding utf8 -Value @(
        "Merge upstream $($target.Substring(0, 9)) into main", '',
        "Upstream's main up to $($target.Substring(0, 9)), the furthest commit that merges",
        'without conflict and whose upstream CI passed.', '', $Trailer)
    try {
        $merged = Invoke-NativeResult { git -C $Worktree merge --no-ff --quiet -F $message $target }
        if ($merged.exitCode -ne 0) {
            Invoke-NativeResult { git -C $Worktree merge --abort } | Out-Null
            Invoke-SyncGit $Worktree checkout --quiet --detach $base | Out-Null
            Invoke-NativeResult { git -C $Repo branch -d $branch } | Out-Null
            throw "Merging $target stopped with a conflict; main and the state are unchanged."
        }
    } finally { Remove-Item -LiteralPath $message -ErrorAction SilentlyContinue }
    $merge = Get-SyncRev $Worktree HEAD
    Invoke-SyncGit $Worktree push --quiet -u origin $branch | Out-Null

    $state.sync = [pscustomobject]@{
        branch       = $branch
        target       = $target
        base         = $base
        merge        = $merge
        startedAt    = ConvertTo-IsoTime $Now
        behindBefore = Get-SyncBehind $Repo main $UpstreamRef
        runId        = $null
        conclusion   = $null
    }
    Write-CheckinState -Path $StatePath -State $state
    $finish = @{ Repo = $Repo; StatePath = $StatePath; ForkCi = $ForkCi; UpstreamRef = $UpstreamRef }
    if ($PSBoundParameters.ContainsKey('Running')) { $finish.Running = $Running }
    Complete-UpstreamSync @finish
}
