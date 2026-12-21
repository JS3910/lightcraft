# The sync section: how far behind upstream the fork is, the sync target, the first conflict and a
# sync left running. Pure: raw facts (Get-SyncFacts) in, digest section out. Uses common.ps1 and tickets.ps1.

function Find-TicketsForConflict {
    # The fork tickets a conflict touches: those naming a fork commit that changes a conflicting file,
    # or naming a conflicting file's path.
    param($Conflict, $Tickets)
    $numbers = [Collections.Generic.HashSet[int]]::new()
    foreach ($c in @($Conflict.forkCommits)) {
        foreach ($n in (Find-TicketsNamingCommit $c.hash $Tickets)) { [void]$numbers.Add([int]$n) }
    }
    foreach ($t in @($Tickets)) {
        foreach ($file in @($Conflict.files)) {
            if ([string]$t.text -match ('(?<![\w/.-])' + [regex]::Escape($file) + '(?![\w/-])')) { [void]$numbers.Add([int]$t.number) }
        }
    }
    foreach ($n in ($numbers | Sort-Object)) {
        $t = $Tickets | Where-Object { [int]$_.number -eq $n } | Select-Object -First 1
        [pscustomobject]@{ number = $n; title = $t.title; state = $t.state; divergence = [bool](Test-DivergenceTicket $t) }
    }
}

function Get-SyncSection {
    param([Parameter(Mandatory)] $Facts)
    $sync = $Facts.sync
    if (-not $sync) { return New-DigestSection @() }
    $items = [Collections.Generic.List[object]]::new()

    $gap = @{ behind = $sync.behind; ahead = $sync.ahead }
    if ($sync.search -and $sync.search.target) { $gap.behindAfter = $sync.search.behindAfter }
    $items.Add((New-DigestItem 'syncGap' 0 $gap))

    if ($sync.running) {
        $items.Add((New-DigestItem 'syncInProgress' 3 @{
                    branch = $sync.running.branch; runId = $sync.running.runId; target = $sync.running.target
                    startedAt = $sync.running.startedAt; run = $sync.run
                }))
        return New-DigestSection @($items)
    }

    $search = $sync.search
    if ($search) {
        if ($search.target) {
            $items.Add((New-DigestItem 'syncTarget' 2 @{
                        hash = $search.target.hash; subject = $search.target.subject; brings = $search.target.brings
                        behindAfter = $search.behindAfter; candidates = $search.candidates
                    }))
        } elseif ($search.candidates) {
            $reason = if (-not $search.cleanUpTo) { 'conflictAtFirst' } else { 'noPassingCi' }
            $items.Add((New-DigestItem 'syncNoTarget' 2 @{ reason = $reason; cleanUpTo = $search.cleanUpTo; checked = @($search.checked) }))
        }
        if ($search.firstConflict) {
            $c = $search.firstConflict
            $items.Add((New-DigestItem 'syncConflict' 3 @{
                        hash = $c.hash; subject = $c.subject; files = @($c.files); forkCommits = @($c.forkCommits)
                        tickets = @(Find-TicketsForConflict $c $Facts.tickets)
                    }))
        }
    }
    New-DigestSection @($items)
}
