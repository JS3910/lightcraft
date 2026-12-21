# The tracking section: the fork's own work that no fork ticket names.
# Pure: raw facts in, digest section out. Uses common.ps1 and tickets.ps1.

function Get-TrackingSection {
    param(
        [Parameter(Mandatory)] $Facts,
        [Parameter(Mandatory)] [DateTimeOffset] $Since
    )
    $tickets = @($Facts.tickets)
    $items = foreach ($c in @($Facts.forkCommits)) {
        if ((ConvertTo-Instant $c.committed) -le $Since) { continue }
        if (@(Find-TicketsNamingCommit $c.hash $tickets).Count) { continue }
        New-DigestItem 'untrackedCommit' 2 @{ hash = $c.hash; committed = $c.committed; subject = $c.subject }
    }
    New-DigestSection @($items)
}
