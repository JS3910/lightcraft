# What fork tickets name. Pure: ticket facts in, answers out.
# A ticket's facts: number, title, state, labels, text (its body and comments joined).

function Get-TicketHashes {
    # Every hex word of 7 to 40 characters in a ticket's text: the commits it names.
    param($Ticket)
    [regex]::Matches([string]$Ticket.text, '(?<![0-9a-zA-Z])[0-9a-f]{7,40}(?![0-9a-zA-Z])') |
        ForEach-Object { $_.Value }
}

function Find-TicketsNamingCommit {
    # The numbers of the tickets whose text names this commit by a prefix of its hash.
    param([string]$Hash, $Tickets)
    foreach ($t in $Tickets) {
        foreach ($h in (Get-TicketHashes $t)) {
            if ($Hash.StartsWith($h)) { $t.number; break }
        }
    }
}

function Test-TicketWorkInMain {
    # Whether a ticket's work is in main: one of the commits it names is a fork commit on main.
    param($Ticket, $ForkCommits)
    foreach ($c in @($ForkCommits)) { if (@(Find-TicketsNamingCommit $c.hash @($Ticket)).Count) { return $true } }
    $false
}

function Test-TicketNamesWord {
    # Whether a ticket's text holds this name as a word of its own (a branch, folder or file name).
    param($Ticket, [string]$Name)
    [string]$Ticket.text -match ('(?<![\w/.-])' + [regex]::Escape($Name) + '(?![\w/-])')
}

function Test-TicketNamesUpstreamItem {
    # Whether a ticket's text names this upstream item in plain words ("issue 2496", "PR 6174");
    # -PullRequestOnly: only as a pull request.
    param($Ticket, [int]$Number, [switch]$PullRequestOnly)
    $kinds = if ($PullRequestOnly) { 'PR|pull request' } else { 'issue|PR|pull request' }
    [string]$Ticket.text -match "(?i)\b($kinds)\s+$Number\b"
}

function Find-TicketsNamingBranch {
    # The numbers of the tickets that name a branch: by a ticket number at the end of its name
    # (stacks-first-32), by its name, as the head of an upstream pull request the ticket names,
    # or by one of its commits (directly, or through a commit on main with the same subject).
    param($Branch, $Tickets, $ForkCommits, $PullRequests)
    $numbers = [Collections.Generic.HashSet[int]]::new()
    if ($Branch.name -match '-(\d+)$') {
        $n = [int]$Matches[1]
        if (@($Tickets | Where-Object number -eq $n).Count) { [void]$numbers.Add($n) }
    }
    $heads = @($PullRequests | Where-Object headRefName -eq $Branch.name)
    $subjects = @($Branch.commits).subject
    $onMain = @($ForkCommits | Where-Object { $subjects -contains $_.subject })
    foreach ($t in $Tickets) {
        if (Test-TicketNamesWord $t $Branch.name) { [void]$numbers.Add($t.number) }
        foreach ($pr in $heads) {
            if (Test-TicketNamesUpstreamItem $t $pr.number -PullRequestOnly) { [void]$numbers.Add($t.number) }
        }
    }
    foreach ($c in @($Branch.commits) + $onMain) {
        foreach ($n in (Find-TicketsNamingCommit $c.hash $Tickets)) { [void]$numbers.Add($n) }
    }
    @($numbers | Sort-Object)
}

function Get-TicketCounterparts {
    # The one reader of a fork ticket's upstream-counterpart line, the first line of its body:
    # "Upstream: issue N, PR M, claimed by <login>". Null when the first line is no such line.
    param($Ticket)
    $first = ([string]$Ticket.text -split "`r?`n", 2)[0]
    if ($first -notmatch '^\s*Upstream:\s*(.*)$') { return $null }
    $line = $Matches[1]
    $claimant = if ($line -match '(?i)\bclaimed by\s+@?([\w-]+)') { $Matches[1] } else { $null }
    [pscustomobject]@{
        line         = $first.Trim()
        counterparts = @([regex]::Matches($line, '(?i)\b(issue|PR)\s+(\d+)\b') | ForEach-Object {
            [pscustomobject]@{ type = $_.Groups[1].Value.ToLowerInvariant(); number = [int]$_.Groups[2].Value }
        })
        claimant     = $claimant
    }
}

function Test-DivergenceTicket {
    # Whether a fork ticket records a divergence, as the divergences section counts them: it names an
    # upstream counterpart (Get-TicketCounterparts) and is not settled (converged, fork only).
    param($Ticket, [string[]] $SettledLabels = @('upstream: converged', 'upstream: fork only'))
    if (@($Ticket.labels | Where-Object { $SettledLabels -contains $_ }).Count) { return $false }
    [bool]@((Get-TicketCounterparts $Ticket).counterparts).Count
}
