# The contribute section: what is ready to contribute, what is possibly superseded, and the
# upstream: unsure tickets that wait for the user's decision.
# Pure: raw facts in, digest section out. Uses common.ps1. Changes no label: it only lists.
#
# Facts used: tickets (as tracking fetches them) and contribute = { login, upstreamItems }, every
# upstream issue and pull request (number, title, state, isPullRequest, author). Without
# contribute, candidates are listed as ready with searched = $false.

function New-UpstreamTitleIndex {
    # The upstream items that are not ours, by the keywords of their titles, and each keyword's
    # weight: rarer words weigh more (the log of how few titles use it), so words most upstream
    # titles share (photo, grid, face) count for little.
    param($Items, [string]$Login)
    $entries = [Collections.Generic.List[object]]::new()
    $byWord = @{}
    foreach ($u in @($Items)) {
        if ($Login -and $u.author -eq $Login) { continue }
        foreach ($w in (Get-TitleWords $u.title)) {
            if (-not $byWord.ContainsKey($w)) { $byWord[$w] = [Collections.Generic.List[int]]::new() }
            $byWord[$w].Add($entries.Count)
        }
        $entries.Add($u)
    }
    [pscustomobject]@{ entries = $entries; byWord = $byWord; size = $entries.Count }
}

function Get-KeywordWeight {
    param($Index, [string]$Word)
    $titles = if ($Index.byWord.ContainsKey($Word)) { $Index.byWord[$Word].Count } else { 0 }
    [Math]::Log(($Index.size + 1) / (1 + $titles))
}

function Find-UpstreamMatches {
    # Likely duplicates of a ticket: upstream items whose titles share at least two of its keywords,
    # carrying at least $Threshold of its keywords' total weight. Heaviest first, at most $Max.
    param($Ticket, $Index, [double]$Threshold = 0.6, [int]$Max = 5)
    $keywords = @(Get-TitleWords $Ticket.title)
    $weights = @{}
    foreach ($w in $keywords) { $weights[$w] = Get-KeywordWeight $Index $w }
    $total = ($weights.Values | Measure-Object -Sum).Sum
    if (-not $total -or $total -le 0) { return }
    $sharedBy = @{}
    foreach ($w in $keywords) {
        if (-not $Index.byWord.ContainsKey($w)) { continue }
        foreach ($i in $Index.byWord[$w]) {
            if (-not $sharedBy.ContainsKey($i)) { $sharedBy[$i] = [Collections.Generic.List[string]]::new() }
            $sharedBy[$i].Add($w)
        }
    }
    $found = foreach ($i in $sharedBy.Keys) {
        $shared = @($sharedBy[$i])
        if ($shared.Count -lt 2) { continue }
        $carried = 0.0
        foreach ($w in $shared) { $carried += $weights[$w] }
        if ($carried / $total -lt $Threshold) { continue }
        $u = $Index.entries[$i]
        [pscustomobject]@{
            number        = $u.number
            title         = $u.title
            state         = $u.state
            isPullRequest = [bool]$u.isPullRequest
            shared        = $shared
            namedByTicket = Test-TicketNamesUpstreamItem $Ticket $u.number
            score         = [Math]::Round($carried / $total, 2)
        }
    }
    @($found | Sort-Object @{ Expression = 'score'; Descending = $true }, number | Select-Object -First $Max)
}

function Test-TicketLabel {
    param($Ticket, [string]$Label)
    @($Ticket.labels) -contains $Label
}

function Get-ContributeSection {
    param([Parameter(Mandatory)] $Facts)
    $contribute = if ($Facts.PSObject.Properties.Name -contains 'contribute') { $Facts.contribute }
    $searched = $null -ne $contribute
    $index = if ($searched) { New-UpstreamTitleIndex $contribute.upstreamItems $contribute.login }
    # A fork-only ticket never goes upstream, whatever other label it carries.
    $tickets = @($Facts.tickets | Where-Object { -not (Test-TicketLabel $_ 'upstream: fork only') })
    New-DigestSection @(
        foreach ($t in $tickets) {
            if ($t.state -eq 'CLOSED' -and (Test-TicketLabel $t 'upstream: candidate')) {
                $likely = @(if ($searched) { Find-UpstreamMatches $t $index })
                if ($likely.Count) {
                    New-DigestItem 'possiblySuperseded' 'needsYou' @{
                        number = $t.number; title = $t.title; keywords = @(Get-TitleWords $t.title); matches = $likely
                    }
                } else {
                    New-DigestItem 'readyToContribute' 'report' @{
                        number = $t.number; title = $t.title; keywords = @(Get-TitleWords $t.title); searched = $searched
                    }
                }
            } elseif (Test-TicketLabel $t 'upstream: unsure') {
                New-DigestItem 'unsureTicket' 'report' @{ number = $t.number; title = $t.title; state = $t.state }
            }
        }
    )
}
