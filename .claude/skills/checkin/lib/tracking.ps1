# The tracking section: the fork's own work that no fork ticket names.
# Pure: raw facts in, digest section out. Uses common.ps1 and tickets.ps1.

function Get-UntrackedCommitItems {
    param($Commits, $Tickets, [DateTimeOffset]$Since)
    foreach ($c in @($Commits)) {
        if ((ConvertTo-Instant $c.committed) -le $Since) { continue }
        if (@(Find-TicketsNamingCommit $c.hash $Tickets).Count) { continue }
        New-DigestItem 'untrackedCommit' 2 @{ hash = $c.hash; committed = $c.committed; subject = $c.subject }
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
    param($Facts, $Tickets, [string[]]$IgnoredBranches)
    foreach ($b in @($Facts.branches)) {
        if ($IgnoredBranches -contains $b.name) { continue }
        $commits = Get-CommitsOutsideMain $b $Facts.forkCommits
        if (-not $commits.Count) { continue }
        if (@(Find-TicketsNamingBranch $b $Tickets $Facts.forkCommits $Facts.upstreamPullRequests).Count) { continue }
        New-DigestItem 'untrackedBranch' 2 @{
            name = $b.name; tip = $b.tip; worktree = $b.worktree; pushed = $b.pushed; commits = $commits
        }
    }
}

function Get-TrackingSection {
    param(
        [Parameter(Mandatory)] $Facts,
        [Parameter(Mandatory)] [DateTimeOffset] $Since,
        # Branches that hold no LightCraft work: main itself, and the fork's agent files.
        [string[]] $IgnoredBranches = @('main', 'agent-local')
    )
    $tickets = @($Facts.tickets)
    New-DigestSection @(
        Get-UntrackedCommitItems $Facts.forkCommits $tickets $Since
        Get-UntrackedBranchItems $Facts $tickets $IgnoredBranches
    )
}
