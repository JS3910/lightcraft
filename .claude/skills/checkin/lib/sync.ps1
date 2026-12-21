# The sync section: how far behind upstream the fork is, the sync target, the first conflict and a
# sync left running. Pure: raw facts (Get-SyncFacts) in, digest section out. Uses common.ps1 and tickets.ps1.

function Get-ConflictFiles {
    # The conflicting files, each with the fork commits on main that change it and whether it is shared:
    # a common file (Test-CommonFile) or a hub that more than $MaxForkCommits fork commits change. A
    # shared file says little about which divergence the conflict belongs to. cut: the commit list is
    # shorter than the count.
    param($Conflict, [int] $MaxForkCommits = 6)
    foreach ($f in @($Conflict.files)) {
        $commits = @($f.forkCommits | Where-Object { $_ })
        $count = [int]$f.forkCommitCount
        [pscustomobject]@{
            path            = [string]$f.path
            shared          = (Test-CommonFile $f.path) -or $count -gt $MaxForkCommits
            forkCommitCount = $count
            forkCommits     = $commits
            cut             = $count -gt $commits.Count
        }
    }
}

function Find-TicketsForConflict {
    # The fork tickets a conflict touches, by its files that are not shared: those naming a fork commit
    # that changes such a file, or naming the file's path. Each with the files that tie it.
    param($Files, $Tickets)
    $byTicket = @{}
    foreach ($f in @($Files | Where-Object { -not $_.shared })) {
        $numbers = [Collections.Generic.HashSet[int]]::new()
        foreach ($c in @($f.forkCommits)) {
            foreach ($n in (Find-TicketsNamingCommit $c.hash $Tickets)) { [void]$numbers.Add([int]$n) }
        }
        foreach ($t in @($Tickets)) { if (Test-TicketNamesWord $t $f.path) { [void]$numbers.Add([int]$t.number) } }
        foreach ($n in $numbers) {
            if (-not $byTicket.ContainsKey($n)) { $byTicket[$n] = [Collections.Generic.List[string]]::new() }
            $byTicket[$n].Add($f.path)
        }
    }
    foreach ($n in ($byTicket.Keys | Sort-Object)) {
        $t = $Tickets | Where-Object { [int]$_.number -eq $n } | Select-Object -First 1
        [pscustomobject]@{ number = $n; title = $t.title; state = $t.state; divergence = [bool](Test-DivergenceTicket $t); files = @($byTicket[$n]) }
    }
}

function Find-TicketsForFailedSync {
    # The fork tickets that record a failed sync: naming its sync/ branch or its target commit.
    param($Failed, $Tickets)
    foreach ($t in @($Tickets)) {
        if ((Test-TicketNamesWord $t $Failed.branch) -or @(Find-TicketsNamingCommit $Failed.target @($t)).Count) {
            [pscustomobject]@{ number = $t.number; title = $t.title; state = $t.state }
        }
    }
}

function Get-SyncSection {
    param([Parameter(Mandatory)] $Facts)
    $sync = $Facts.sync
    if (-not $sync) { return New-DigestSection @() }
    $items = [Collections.Generic.List[object]]::new()

    $gap = @{ behind = $sync.behind; ahead = $sync.ahead }
    if ($sync.search -and $sync.search.target) { $gap.behindAfter = $sync.search.behindAfter }
    $items.Add((New-DigestItem 'syncGap' 'count' $gap))

    if ($sync.running) {
        $items.Add((New-DigestItem 'syncInProgress' 'act' @{
                    branch = $sync.running.branch; runId = $sync.running.runId; target = $sync.running.target
                    startedAt = $sync.running.startedAt; run = $sync.run
                    # resolving: a conflicted merge waits in the sync worktree (sync.ps1 -Continue or -Abort).
                    phase = if ($sync.running.phase) { [string]$sync.running.phase } else { 'ci' }
                    files = @($sync.running.files | Where-Object { $_ })
                }))
        return New-DigestSection @($items)
    }

    # A failed sync is not tried again while the fork ticket for its failure is open (or none exists
    # yet): its target, and any target at or before it, is held back and reported as still failing.
    $failed = $sync.failed
    $failedTickets = @(if ($failed) { Find-TicketsForFailedSync $failed $Facts.tickets })
    $failureOpen = [bool]$failed -and (-not $failedTickets.Count -or [bool]@($failedTickets | Where-Object state -eq 'OPEN').Count)
    $holdTarget = $failureOpen -and [bool]$failed.coversTarget
    $holdConflictTarget = $failureOpen -and [bool]$failed.coversConflictTarget
    if ($holdTarget -or $holdConflictTarget) {
        $items.Add((New-DigestItem 'syncStillFailing' 'needsYou' @{
                    target = $failed.target; branch = $failed.branch; runId = $failed.runId; at = $failed.at; tickets = $failedTickets
                }))
    }

    $search = $sync.search
    if ($search) {
        if ($search.target -and -not $holdTarget) {
            $items.Add((New-DigestItem 'syncTarget' 'act' @{
                        hash = $search.target.hash; subject = $search.target.subject; brings = $search.target.brings
                        behindAfter = $search.behindAfter; candidates = $search.candidates
                    }))
        } elseif (-not $search.target -and $search.candidates) {
            $reason = if (-not $search.cleanUpTo) { 'conflictAtFirst' } else { 'noPassingCi' }
            $items.Add((New-DigestItem 'syncNoTarget' 'report' @{ reason = $reason; cleanUpTo = $search.cleanUpTo; checked = @($search.checked) }))
        }
        if ($search.firstConflict) {
            $c = $search.firstConflict
            $files = @(Get-ConflictFiles $c)
            $target = if ($search.conflictTarget -and -not $holdConflictTarget) { $search.conflictTarget }
            $items.Add((New-DigestItem 'syncConflict' 'needsYou' @{
                        hash = $c.hash; subject = $c.subject; files = $files
                        sharedFiles = @($files | Where-Object shared | ForEach-Object path)
                        forkCommitsCut = [bool]@($files | Where-Object cut).Count
                        tickets = @(Find-TicketsForConflict $files $Facts.tickets)
                        target = $target
                        searchCut = [bool]$search.cut
                    }))
        }
    }
    New-DigestSection @($items)
}
