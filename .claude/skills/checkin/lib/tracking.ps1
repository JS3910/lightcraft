# The tracking section: the fork's own work that no fork ticket names.
# Pure: raw facts in, digest section out. Uses common.ps1 and tickets.ps1.

function Get-UntrackedCommitItems {
    param($Commits, $Tickets, [DateTimeOffset]$Since)
    foreach ($c in @($Commits)) {
        if ((ConvertTo-Instant $c.committed) -le $Since) { continue }
        if (@(Find-TicketsNamingCommit $c.hash $Tickets).Count) { continue }
        New-DigestItem 'untrackedCommit' 'act' @{ hash = $c.hash; committed = $c.committed; subject = $c.subject }
    }
}

function Get-CommitsOutsideMain {
    # A branch's commits (already those that neither main nor upstream's main contain),
    # less those with the subject of a fork commit on main: copies of work main has.
    param($Branch, $ForkCommits)
    $mainSubjects = @($ForkCommits).subject
    @($Branch.commits | Where-Object { $mainSubjects -notcontains $_.subject })
}

function Get-UntrackedBranchItems {
    param($Facts, $Tickets)
    foreach ($b in @($Facts.branches)) {
        if (Test-NonWorkBranch $b.name) { continue }
        $commits = @(Get-CommitsOutsideMain $b $Facts.forkCommits)
        if (-not $commits.Count) { continue }
        if (@(Find-TicketsNamingBranch $b $Tickets $Facts.forkCommits $Facts.upstreamPullRequests).Count) { continue }
        New-DigestItem 'untrackedBranch' 'act' @{
            name = $b.name; tip = $b.tip; worktree = $b.worktree; pushed = $b.pushed; commits = $commits
        }
    }
}

function Get-UntrackedWorktreeItems {
    # A worktree on a detached head is named like a branch, by its folder name.
    param($Facts, $Tickets)
    foreach ($w in @($Facts.detachedWorktrees)) {
        $asBranch = [pscustomobject]@{ name = (Split-Path $w.path -Leaf); commits = @($w.commits) }
        $commits = @(Get-CommitsOutsideMain $asBranch $Facts.forkCommits)
        if (-not $commits.Count) { continue }
        if (@(Find-TicketsNamingBranch $asBranch $Tickets $Facts.forkCommits @()).Count) { continue }
        New-DigestItem 'untrackedWorktree' 'act' @{ path = $w.path; head = $w.head; dirty = $w.dirty; commits = $commits }
    }
}

function Get-TicketProgress {
    # Where an open ticket's work stands, from the branches that carry it:
    # inProgress (a worktree with uncommitted changes, or one cut with nothing committed yet),
    # finishedNotInMain (commits outside main, no worktree busy), inMain (its branches hold
    # nothing main lacks), notStarted (no branch carries it).
    param($Branches, $ForkCommits)
    if (-not $Branches.Count) { return 'notStarted' }
    if (@($Branches | Where-Object dirty).Count) { return 'inProgress' }
    if (@($Branches | Where-Object { (Get-CommitsOutsideMain $_ $ForkCommits).Count }).Count) { return 'finishedNotInMain' }
    if (@($Branches | Where-Object worktree).Count) { return 'inProgress' }
    'inMain'
}

function Get-ForkTicketItems {
    param($Facts, $Tickets)
    # An upstream pull request's branch carries what was offered upstream, not the ticket's own
    # work, so pull requests play no part here: a ticket that only names one is not carried by it.
    $carriers = @{}
    foreach ($b in @($Facts.branches)) {
        if (Test-NonWorkBranch $b.name) { continue }
        foreach ($n in (Find-TicketsNamingBranch $b $Tickets $Facts.forkCommits @())) {
            $n = [int]$n
            if (-not $carriers.ContainsKey($n)) { $carriers[$n] = [Collections.Generic.List[object]]::new() }
            $carriers[$n].Add($b)
        }
    }
    $urgency = @{ finishedNotInMain = 'report'; inMain = 'report'; inProgress = 'count'; notStarted = 'count' }
    foreach ($t in @($Tickets | Where-Object state -eq 'OPEN')) {
        $number = [int]$t.number
        $branches = @(if ($carriers.ContainsKey($number)) { $carriers[$number] })
        $progress = Get-TicketProgress $branches $Facts.forkCommits
        New-DigestItem 'forkTicket' $urgency[$progress] @{
            number    = $t.number
            title     = $t.title
            labels    = @($t.labels)
            progress  = $progress
            branches  = @($branches | ForEach-Object name)
            worktrees = @($branches.worktree | Where-Object { $_ })
        }
    }
}

function Get-TrackingSection {
    param(
        [Parameter(Mandatory)] $Facts,
        [Parameter(Mandatory)] [DateTimeOffset] $Since
    )
    $tickets = @($Facts.tickets)
    # Branches that hold no work of ours (main, agent-local, sync/*) are left out: Test-NonWorkBranch.
    New-DigestSection @(
        Get-UntrackedCommitItems $Facts.forkCommits $tickets $Since
        Get-UntrackedBranchItems $Facts $tickets
        Get-UntrackedWorktreeItems $Facts $tickets
        Get-ForkTicketItems $Facts $tickets
    )
}
