# The sync's acting steps, run by sync.ps1 (never by the gather): merge the target in the sync worktree,
# push it as a dated sync/ branch, run the fork's CI on it through fork-ci.ps1, and finish it: fast-forward
# main and push it when every job passed and the main checkout is clean with nothing building from it.
# A merge that conflicts can be left for the agent to resolve by a recorded decision (-AllowConflict),
# then committed and finished (Continue-UpstreamSync) or dropped (Stop-UpstreamSync).
# State: state.sync = { branch, target, base, merge, startedAt, phase (resolving | ci), files, runId,
# conclusion } while a sync runs; state.failedSync = { target, branch, runId, url, at } after a failed one.
# The fork-ci call (-ForkCi) and the process list (-Running) are parameters, so tests stub them; without
# -Running, the processes are read once the run has ended, not when the wait starts. Message files go to
# -TempDir (the check-in's log folder), never loose in %TEMP%.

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
    # Why main may not move in the main checkout now: not on main, uncommitted changes, a build compiling.
    param([string] $Repo, [string[]] $Running)
    $reasons = [Collections.Generic.List[string]]::new()
    $head = ([string](Invoke-NativeResult { git -C $Repo symbolic-ref --quiet --short HEAD }).out).Trim()
    if ($head -ne 'main') { $reasons.Add('notOnMain') }
    if (Invoke-SyncGit $Repo status --porcelain) { $reasons.Add('dirty') }
    # Only rustc counts: changing source does not touch a running app, nor the `cargo run` that waits for it.
    if (Test-RunningFrom $Repo @($Running | Where-Object { $_ -match '\brustc\b' })) { $reasons.Add('building') }
    @($reasons)
}


function Get-ForkMainGap {
    # Whether main may be pushed as the sync's: after a fetch, main must hold nothing origin/main lacks
    # (mainNotPushed: work another session committed and has not pushed, which the push would publish
    # unchecked) and lack nothing origin/main holds (forkMainMoved: the push would be refused).
    param([string] $Repo)
    Invoke-SyncGit $Repo fetch --quiet origin | Out-Null
    $reasons = [Collections.Generic.List[string]]::new()
    if ((Get-RevCount $Repo 'origin/main..main') -gt 0) { $reasons.Add('mainNotPushed') }
    if ((Get-RevCount $Repo 'main..origin/main') -gt 0) { $reasons.Add('forkMainMoved') }
    @($reasons)
}

function New-SyncMessageFile {
    # The merge's message, in a file under $TempDir. Upstream's subjects carry "#N", which the fork's commit
    # messages never do: the message names the hash only.
    param([string] $TempDir, [string] $Target, [string[]] $Resolved, [string] $Trailer)
    New-Item -ItemType Directory -Force $TempDir | Out-Null
    $path = Join-Path $TempDir "sync-message-$([guid]::NewGuid().ToString('n')).txt"
    $short = $Target.Substring(0, 9)
    $body = if ($Resolved) {
        @("Upstream's main up to $short. Conflicts resolved by the divergence tickets' recorded", 'decisions, in:', '') +
            @($Resolved | ForEach-Object { "- $_" })
    } else {
        @("Upstream's main up to $short, the furthest commit that merges", 'without conflict and whose upstream CI passed.')
    }
    Set-Content -LiteralPath $path -Encoding utf8 -Value (@("Merge upstream $short into main", '') + $body + @('', $Trailer))
    $path
}

function Complete-UpstreamSync {
    # Finishes the sync recorded in the state: waits for its run, then moves main or reports why not.
    # Returns one item: syncMerged, syncFailed (its target is kept as state.failedSync, so the next check-in
    # does not merge it again while its ticket is open), syncWaiting (passed; main can't move yet, the sync
    # stays recorded for the next check-in) or syncStale (main moved since the merge: the sync is dropped,
    # the next check-in merges again onto the new main). $null when no sync is recorded.
    param(
        [Parameter(Mandatory)] [string] $Repo,
        [Parameter(Mandatory)] [string] $StatePath,
        [scriptblock] $ForkCi = { param($Branch, $RunId) Invoke-ForkCiScript -Branch $Branch -RunId $RunId },
        [string[]] $Running,
        [string] $UpstreamRef = 'upstream/main',
        [DateTimeOffset] $Now = [DateTimeOffset]::Now
    )
    $state = Read-CheckinState -Path $StatePath
    $sync = $state.sync
    if (-not $sync) { return $null }
    if ($sync.PSObject.Properties.Name -contains 'phase' -and $sync.phase -eq 'resolving') {
        throw "The sync $($sync.branch) waits for its conflicts to be resolved: resolve them in the sync worktree and run sync.ps1 -Continue, or drop it with sync.ps1 -Abort."
    }
    foreach ($key in 'runId', 'conclusion') { if (-not ($sync.PSObject.Properties.Name -contains $key)) { $sync | Add-Member $key $null } }

    $ci = & $ForkCi $sync.branch $sync.runId
    $sync.runId = $ci.runId
    $sync.conclusion = $ci.conclusion
    $facts = @{ branch = $sync.branch; target = $sync.target; merge = $sync.merge; runId = $ci.runId; url = $ci.url; conclusion = $ci.conclusion }

    if ($ci.conclusion -ne 'success') {
        $facts.failingJobs = @($ci.failingJobs)
        $facts.reruns = @($ci.reruns)
        $state.sync = $null
        $state.failedSync = [pscustomobject]@{ target = $sync.target; branch = $sync.branch; runId = $ci.runId; url = $ci.url; at = ConvertTo-IsoTime $Now }
        Write-CheckinState -Path $StatePath -State $state
        return New-DigestItem 'syncFailed' 'act' $facts
    }

    if ((Get-SyncRev $Repo main) -ne $sync.base) {
        $facts.base = $sync.base
        $facts.main = Get-SyncRev $Repo main
        $state.sync = $null
        Write-CheckinState -Path $StatePath -State $state
        return New-DigestItem 'syncStale' 'report' $facts
    }

    if (-not $PSBoundParameters.ContainsKey('Running')) { $Running = Get-RunningCommandLines }
    $blockers = @(Get-MainCheckoutBlockers $Repo $Running) + @(Get-ForkMainGap $Repo)
    if ($blockers.Count) {
        $facts.reasons = $blockers
        Write-CheckinState -Path $StatePath -State $state
        return New-DigestItem 'syncWaiting' 'needsYou' $facts
    }

    $behindBefore = Get-SyncBehind $Repo main $UpstreamRef
    Invoke-SyncGit $Repo merge --ff-only --quiet $sync.merge | Out-Null
    Invoke-SyncGit $Repo push --quiet origin main | Out-Null
    $state.sync = $null
    $state.failedSync = $null
    Write-CheckinState -Path $StatePath -State $state
    $facts.from = $sync.base
    $facts.behindBefore = $behindBefore
    $facts.behindAfter = Get-SyncBehind $Repo main $UpstreamRef
    New-DigestItem 'syncMerged' 'report' $facts
}

function Publish-SyncMerge {
    # Pushes the sync's merge commit on its branch, records it for the run, and finishes the sync.
    param($State, [string] $StatePath, [string] $Worktree, [string] $Repo, [hashtable] $Finish)
    $State.sync.merge = Get-SyncRev $Worktree HEAD
    Invoke-SyncGit $Worktree push --quiet -u origin $State.sync.branch | Out-Null
    $State.sync.phase = 'ci'
    $State.sync.files = @()
    Write-CheckinState -Path $StatePath -State $State
    Complete-UpstreamSync @Finish
}

function Start-UpstreamSync {
    # Merges $Target into main on a new dated sync/ branch in the sync worktree, pushes it to the fork,
    # records the sync in the state, then finishes it (Complete-UpstreamSync). A merge that conflicts is
    # aborted and thrown, leaving main and the state as they were, unless -AllowConflict: then the
    # conflicted merge stays in the sync worktree, the sync is recorded as resolving with its files, and
    # syncResolving is returned; nothing is pushed until Continue-UpstreamSync.
    param(
        [Parameter(Mandatory)] [string] $Repo,
        [Parameter(Mandatory)] [string] $Target,
        [Parameter(Mandatory)] [string] $StatePath,
        [string] $Worktree = 'C:\Code\lightcraft-work\wt\upstream-sync',
        [switch] $AllowConflict,
        [DateTimeOffset] $Now = [DateTimeOffset]::Now,
        [scriptblock] $ForkCi = { param($Branch, $RunId) Invoke-ForkCiScript -Branch $Branch -RunId $RunId },
        [string[]] $Running,
        [string] $UpstreamRef = 'upstream/main',
        [string] $TempDir = 'C:\Code\lightcraft-work\logs\checkin',
        [string] $Trailer = 'Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>'
    )
    $state = Read-CheckinState -Path $StatePath
    if ($state.sync) { throw "A sync is recorded already ($($state.sync.branch)); finish it first (sync.ps1 -Resume, -Continue or -Abort)." }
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

    $state.sync = [pscustomobject]@{
        branch       = $branch
        target       = $target
        base         = $base
        merge        = $null
        startedAt    = ConvertTo-IsoTime $Now
        behindBefore = Get-SyncBehind $Repo main $UpstreamRef
        phase        = 'ci'
        worktree     = $Worktree
        files        = @()
        runId        = $null
        conclusion   = $null
    }
    $finish = @{ Repo = $Repo; StatePath = $StatePath; ForkCi = $ForkCi; UpstreamRef = $UpstreamRef; Now = $Now }
    if ($PSBoundParameters.ContainsKey('Running')) { $finish.Running = $Running }

    $message = New-SyncMessageFile -TempDir $TempDir -Target $target -Trailer $Trailer
    try {
        $merged = Invoke-NativeResult { git -C $Worktree merge --no-ff --quiet -F $message $target }
    } finally { Remove-Item -LiteralPath $message -ErrorAction SilentlyContinue }
    if ($merged.exitCode -ne 0) {
        $files = @(Invoke-SyncGit $Worktree diff --name-only --diff-filter=U | Where-Object { $_ })
        if (-not $AllowConflict -or -not $files.Count) {
            Invoke-NativeResult { git -C $Worktree merge --abort } | Out-Null
            Invoke-SyncGit $Worktree checkout --quiet --detach $base | Out-Null
            Invoke-NativeResult { git -C $Repo branch -d $branch } | Out-Null
            throw "Merging $target stopped with a conflict ($($files -join ', ')); main and the state are unchanged."
        }
        $state.sync.phase = 'resolving'
        $state.sync.files = $files
        Write-CheckinState -Path $StatePath -State $state
        return New-DigestItem 'syncResolving' 'act' @{ branch = $branch; target = $target; worktree = $Worktree; files = $files }
    }
    Publish-SyncMerge -State $state -StatePath $StatePath -Worktree $Worktree -Repo $Repo -Finish $finish
}

function Continue-UpstreamSync {
    # The agent has resolved the recorded sync's conflicts in the sync worktree (and staged them): commits
    # the merge, pushes the sync branch and finishes it like a clean one. Throws, changing nothing, while a
    # file is still unmerged.
    param(
        [Parameter(Mandatory)] [string] $Repo,
        [Parameter(Mandatory)] [string] $StatePath,
        [scriptblock] $ForkCi = { param($Branch, $RunId) Invoke-ForkCiScript -Branch $Branch -RunId $RunId },
        [string[]] $Running,
        [string] $UpstreamRef = 'upstream/main',
        [string] $TempDir = 'C:\Code\lightcraft-work\logs\checkin',
        [DateTimeOffset] $Now = [DateTimeOffset]::Now,
        [string] $Trailer = 'Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>'
    )
    $state = Read-CheckinState -Path $StatePath
    $sync = $state.sync
    if (-not $sync -or $sync.phase -ne 'resolving') { throw 'No sync waits for its conflicts to be resolved.' }
    $worktree = $sync.worktree
    $unmerged = @(Invoke-SyncGit $worktree diff --name-only --diff-filter=U | Where-Object { $_ })
    if ($unmerged.Count) { throw "Still unmerged in ${worktree}: $($unmerged -join ', '). Resolve and stage them, then run -Continue again." }
    if ((Invoke-NativeResult { git -C $worktree rev-parse -q --verify MERGE_HEAD }).exitCode -ne 0) {
        throw "The sync worktree $worktree holds no merge in progress; drop the sync with -Abort."
    }
    $message = New-SyncMessageFile -TempDir $TempDir -Target $sync.target -Resolved @($sync.files) -Trailer $Trailer
    try { Invoke-SyncGit $worktree commit --quiet -F $message | Out-Null }
    finally { Remove-Item -LiteralPath $message -ErrorAction SilentlyContinue }

    $finish = @{ Repo = $Repo; StatePath = $StatePath; ForkCi = $ForkCi; UpstreamRef = $UpstreamRef; Now = $Now }
    if ($PSBoundParameters.ContainsKey('Running')) { $finish.Running = $Running }
    Publish-SyncMerge -State $state -StatePath $StatePath -Worktree $worktree -Repo $Repo -Finish $finish
}

function Stop-UpstreamSync {
    # Drops a sync that waits for its conflicts to be resolved: aborts the merge, puts the sync worktree
    # back on the base, deletes the unpushed sync branch and clears the state. Returns syncAborted.
    param([Parameter(Mandatory)] [string] $Repo, [Parameter(Mandatory)] [string] $StatePath)
    $state = Read-CheckinState -Path $StatePath
    $sync = $state.sync
    if (-not $sync -or $sync.phase -ne 'resolving') { throw 'No sync waits for its conflicts to be resolved; a pushed sync is finished with -Resume.' }
    Invoke-NativeResult { git -C $sync.worktree merge --abort } | Out-Null
    Invoke-SyncGit $sync.worktree checkout --quiet --detach $sync.base | Out-Null
    Invoke-NativeResult { git -C $Repo branch -d $sync.branch } | Out-Null
    $state.sync = $null
    Write-CheckinState -Path $StatePath -State $state
    New-DigestItem 'syncAborted' 'report' @{ branch = $sync.branch; target = $sync.target; files = @($sync.files) }
}

