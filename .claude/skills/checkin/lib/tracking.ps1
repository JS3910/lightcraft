# The tracking section: the fork's own work that no fork ticket names.
# Pure: raw facts in, digest section out. Needs lib/tickets.ps1.

function ConvertTo-Instant {
    param($Value)
    if ($Value -is [DateTimeOffset]) { return $Value }
    if ($Value -is [DateTime]) { return [DateTimeOffset]$Value }
    [DateTimeOffset]::Parse([string]$Value, [Globalization.CultureInfo]::InvariantCulture)
}

function Get-TrackingSection {
    param(
        [Parameter(Mandatory)] $Facts,
        [Parameter(Mandatory)] [DateTimeOffset] $Since
    )
    $tickets = @($Facts.tickets)
    $items = [Collections.Generic.List[object]]::new()

    foreach ($c in @($Facts.forkCommits)) {
        if ((ConvertTo-Instant $c.committed) -le $Since) { continue }
        if (@(Find-TicketsNamingCommit $c.hash $tickets).Count) { continue }
        $items.Add([pscustomobject]@{
                kind    = 'untrackedCommit'
                urgency = 2
                facts   = [pscustomobject]@{ hash = $c.hash; committed = $c.committed; subject = $c.subject }
            })
    }

    [pscustomobject]@{ count = $items.Count; items = @($items | Sort-Object urgency -Descending) }
}
