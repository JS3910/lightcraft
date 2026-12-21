# Fetch for the sync section: thin calls to git and gh (read-only on upstream) that return raw facts.
# The target search itself is Find-SyncTarget (sync-target.ps1). Uses Invoke-Native (fetch-tracking.ps1).
# Not unit-tested: the first real check-in verifies them.

function Get-UpstreamMainRuns {
    # Upstream's CI runs on pushes to main since $Since, oldest first. Their head commits are the tips
    # upstream's main had, which is upstream main's history as it was pushed: the first-parent chain is
    # not, since upstream's merge bot fast-forwards main onto "Merge main into #N" commits, whose first
    # parent is the pull request's branch.
    param([Parameter(Mandatory)] [string] $Upstream, [Parameter(Mandatory)] [DateTimeOffset] $Since, [int] $Limit = 1000)
    $created = '>=' + $Since.ToUniversalTime().ToString('yyyy-MM-dd', [Globalization.CultureInfo]::InvariantCulture)
    $json = Invoke-Native { gh run list -R $Upstream --branch main --event push --created $created -L $Limit --json databaseId,workflowName,headSha,status,conclusion,createdAt }
    @($json | ConvertFrom-Json -DateKind String | Sort-Object { ConvertTo-Instant $_.createdAt })
}

function Get-UpstreamCiConclusions {
    # One conclusion per commit from its runs of the required workflows: success when each ran and
    # passed (or was skipped), pending while one runs, none when CI did not run, else the failing conclusion.
    param($Runs, [string[]] $Required = @('CI', 'CI (Windows)'))
    $byCommit = @{}
    foreach ($group in @($Runs | Where-Object { $Required -contains $_.workflowName } | Group-Object headSha)) {
        $runs = @($group.Group)
        $conclusion = if (@($Required | Where-Object { $runs.workflowName -notcontains $_ }).Count) { 'none' }
        elseif (@($runs | Where-Object status -ne 'completed').Count) { 'pending' }
        else {
            $bad = @($runs | Where-Object { $_.conclusion -notin 'success', 'skipped' })
            if ($bad.Count) { [string]$bad[0].conclusion } else { 'success' }
        }
        $byCommit[$group.Name] = $conclusion
    }
    $byCommit
}

function Get-SyncCandidates {
    # The tips upstream CI ran on that main lacks and upstream's main holds, oldest first.
    param([string] $Repo, $Runs, [string] $UpstreamRef = 'upstream/main')
    $missing = [Collections.Generic.HashSet[string]]::new([string[]]@(Invoke-Native { git -C $Repo rev-list $UpstreamRef --not main }))
    $seen = [Collections.Generic.HashSet[string]]::new()
    foreach ($r in @($Runs)) {
        if ($missing.Contains($r.headSha) -and $seen.Add($r.headSha)) { $r.headSha }
    }
}

function Get-SyncConflictFiles {
    # Each conflicting file with the fork's own commits on main that change it (where the divergence is):
    # how many there are, and the latest $Max of them. The classifier says when the list is cut.
    param([string] $Repo, [string[]] $Files, [string] $UpstreamRef = 'upstream/main', [int] $Max = 30)
    foreach ($f in @($Files | Where-Object { $_ })) {
        $lines = Invoke-Native { git -C $Repo log --no-merges "--max-count=$Max" --format='%H%x09%s' main --not $UpstreamRef -- $f }
        [pscustomobject]@{
            path            = $f
            forkCommitCount = Get-RevCount $Repo @('--no-merges', 'main', '--not', $UpstreamRef, '--', $f)
            forkCommits     = @(ConvertFrom-CommitLines $lines)
        }
    }
}

function Test-SyncAtOrBefore {
    # Whether $Commit is $Failed or one of its ancestors: a target that brings nothing the failed one did not.
    param([string] $Repo, [string] $Commit, [string] $Failed)
    if (-not $Commit -or -not $Failed) { return $false }
    if ($Commit -eq $Failed) { return $true }
    (Invoke-NativeResult { git -C $Repo merge-base --is-ancestor $Commit $Failed }).exitCode -eq 0
}

function Get-SyncRunFacts {
    # The fork's CI run of a sync in progress, as gh sees it (read-only). Null when there is no such run;
    # a failure to read it (auth, network) throws rather than read as "no run".
    param([string] $Fork, [string] $Branch, $RunId)
    $json = if ($RunId) { Invoke-Native { gh run view $RunId -R $Fork --json status,conclusion,url } -NotFound $script:GhNotFound }
    else { Invoke-Native { gh run list -R $Fork --workflow CI --branch $Branch -L 1 --json databaseId,status,conclusion,url } }
    if (-not $json) { return $null }
    @($json | ConvertFrom-Json -DateKind String)[0]
}

function Get-SyncFacts {
    param(
        [Parameter(Mandatory)] [string] $Repo,
        [Parameter(Mandatory)] [string] $Upstream,
        [string] $Fork = 'JS3910/lightcraft',
        $State,
        [string] $UpstreamRef = 'upstream/main'
    )
    $count = { param($Range) Get-RevCount $Repo $Range }
    $facts = [ordered]@{
        behind  = & $count "main..$UpstreamRef"
        ahead   = & $count "$UpstreamRef..main"
        running = $null
        run     = $null
        failed  = $null
        search  = $null
    }
    if ($State -and $State.sync) {
        # One sync at a time: a recorded one is finished before the next target is looked for.
        $facts.running = $State.sync
        $facts.run = Get-SyncRunFacts $Fork $State.sync.branch $State.sync.runId
        return [pscustomobject]$facts
    }
    if (-not $facts.behind) { return [pscustomobject]$facts }

    $base = ([string](Invoke-Native { git -C $Repo merge-base main $UpstreamRef })).Trim()
    $baseTime = ConvertTo-Instant ([string](Invoke-Native { git -C $Repo log -1 --format=%cI $base })).Trim()
    $runs = Get-UpstreamMainRuns -Upstream $Upstream -Since $baseTime.AddDays(-1)
    $candidates = @(Get-SyncCandidates $Repo $runs $UpstreamRef)
    $search = Find-SyncTarget -Repo $Repo -Fork main -Candidates $candidates -CiConclusions (Get-UpstreamCiConclusions $runs)
    $subject = { param($Hash) ([string](Invoke-Native { git -C $Repo log -1 --format=%s $Hash })).Trim() }
    $result = [ordered]@{
        candidates    = $search.candidates
        cleanUpTo     = $search.cleanUpTo
        checked       = $search.checked
        target        = $null
        behindAfter   = $null
        firstConflict = $null
        conflictTarget = $null
        cut           = $search.cut
    }
    if ($search.target) {
        $h = $search.target.hash
        $result.target = [pscustomobject]@{ hash = $h; subject = & $subject $h; ci = $search.target.ci; brings = & $count "main..$h" }
        $result.behindAfter = Get-RevCount $Repo @($UpstreamRef, '--not', 'main', $h)
    }
    if ($search.firstConflict) {
        $h = $search.firstConflict.hash
        $result.firstConflict = [pscustomobject]@{
            hash        = $h
            subject     = & $subject $h
            files       = @(Get-SyncConflictFiles $Repo @($search.firstConflict.files) $UpstreamRef)
        }
    }
    if ($search.conflictTarget) {
        $h = $search.conflictTarget.hash
        $result.conflictTarget = [pscustomobject]@{
            hash = $h; subject = & $subject $h; ci = $search.conflictTarget.ci; brings = & $count "main..$h"
            behindAfter = Get-RevCount $Repo @($UpstreamRef, '--not', 'main', $h); files = @($search.conflictTarget.files)
        }
    }
    # The last failed sync (state.failedSync): whether today's targets bring anything past its target.
    if ($State -and $State.PSObject.Properties.Name -contains 'failedSync' -and $State.failedSync) {
        $f = $State.failedSync
        $facts.failed = [pscustomobject]@{
            target = $f.target; branch = $f.branch; runId = $f.runId; url = $f.url; at = $f.at
            coversTarget         = Test-SyncAtOrBefore $Repo $result.target.hash $f.target
            coversConflictTarget = Test-SyncAtOrBefore $Repo $result.conflictTarget.hash $f.target
        }
    }
    $facts.search = [pscustomobject]$result
    [pscustomobject]$facts
}
