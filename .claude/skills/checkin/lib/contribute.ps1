# The contribute section: what is ready to contribute, what is possibly superseded, and the
# upstream: unsure tickets that wait for the user's decision.
# Pure: raw facts in, digest section out. Uses common.ps1. Changes no label: it only lists.
#
# Facts used: tickets (as tracking fetches them) and contribute = { login, upstreamItems }, every
# upstream issue and pull request (number, title, state, isPullRequest, author). Without
# contribute, candidates are listed as ready with searched = $false.

$script:ContributeStopWords = [Collections.Generic.HashSet[string]]@(
    'a', 'an', 'the', 'and', 'or', 'but', 'nor', 'of', 'in', 'on', 'at', 'to', 'by', 'for', 'from',
    'with', 'without', 'into', 'onto', 'out', 'up', 'off', 'over', 'as', 'is', 'are', 'be', 'been',
    'it', 'its', 'this', 'that', 'these', 'those', 'their', 'them', 'they', 'there', 'what', 'which',
    'who', 'whom', 'when', 'where', 'while', 'how', 'all', 'any', 'every', 'each', 'some', 'no', 'not',
    'never', 'one', 'two', 'can', 'could', 'should', 'would', 'will', 'does', 'did', 'done', 'has',
    'have', 'had', 'get', 'gets', 'than', 'then', 'also', 'only', 'own', 'more', 'most', 'less',
    'whatever', 'instead', 'again', 'still', 'too', 'very', 'via', 'per', 'between'
)

function Get-TitleKeywords {
    # The words of a title that say what it is about: no feature-code prefix (LR-LIB-PEOPLE:),
    # no stop words, nothing shorter than three letters, lower case, a plural's s dropped.
    param([string]$Title)
    $text = $Title -replace '^\s*\[?[A-Za-z]+(-[A-Za-z0-9]+)+\]?:\s*', ''
    $words = foreach ($w in ($text.ToLowerInvariant() -split "[^\p{L}\p{N}]+")) {
        if ($w.Length -lt 3 -or $script:ContributeStopWords.Contains($w)) { continue }
        if ($w.Length -gt 3 -and $w.EndsWith('s') -and -not $w.EndsWith('ss')) { $w = $w.Substring(0, $w.Length - 1) }
        $w
    }
    $seen = [Collections.Generic.HashSet[string]]::new()
    @(foreach ($w in $words) { if ($seen.Add($w)) { $w } })
}

function Test-TicketNamesUpstreamItem {
    # Whether a ticket's text names this upstream item in plain words ("issue 2496", "PR 6174").
    param($Ticket, [int]$Number)
    [string]$Ticket.text -match "(?i)\b(issue|PR|pull request)\s+$Number\b"
}

function New-UpstreamTitleIndex {
    # The upstream items that are not ours, by the keywords of their titles, and each keyword's
    # weight: rarer words weigh more (the log of how few titles use it), so words most upstream
    # titles share (photo, grid, face) count for little.
    param($Items, [string]$Login)
    $entries = [Collections.Generic.List[object]]::new()
    $byWord = @{}
    foreach ($u in @($Items)) {
        if ($Login -and $u.author -eq $Login) { continue }
        foreach ($w in (Get-TitleKeywords $u.title)) {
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
    $keywords = @(Get-TitleKeywords $Ticket.title)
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
                    New-DigestItem 'possiblySuperseded' 2 @{
                        number = $t.number; title = $t.title; keywords = @(Get-TitleKeywords $t.title); matches = $likely
                    }
                } else {
                    New-DigestItem 'readyToContribute' 1 @{
                        number = $t.number; title = $t.title; keywords = @(Get-TitleKeywords $t.title); searched = $searched
                    }
                }
            } elseif (Test-TicketLabel $t 'upstream: unsure') {
                New-DigestItem 'unsureTicket' 1 @{ number = $t.number; title = $t.title; state = $t.state }
            }
        }
    )
}
