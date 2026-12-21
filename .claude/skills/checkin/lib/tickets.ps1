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

function Test-TicketNamesWord {
    # Whether a ticket's text holds this name as a word of its own (a branch or folder name).
    param($Ticket, [string]$Name)
    [string]$Ticket.text -match ('(?<![\w/.-])' + [regex]::Escape($Name) + '(?![\w/-])')
}

function Test-TicketNamesPullRequest {
    # Whether a ticket's text names this upstream pull request in plain words ("PR 6174").
    param($Ticket, [int]$Number)
    [string]$Ticket.text -match "(?i)\b(PR|pull request)\s+$Number\b"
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
            if (Test-TicketNamesPullRequest $t $pr.number) { [void]$numbers.Add($t.number) }
        }
    }
    foreach ($c in @($Branch.commits) + $onMain) {
        foreach ($n in (Find-TicketsNamingCommit $c.hash $Tickets)) { [void]$numbers.Add($n) }
    }
    @($numbers | Sort-Object)
}

function Get-TicketCounterparts {
    # A ticket's upstream-counterpart line, "Upstream: issue N, PR N, claimed by <login>": its first
    # line that starts "Upstream:" followed by an issue or PR. Each counterpart is { kind: issue|pr,
    # number, claimedBy } (claimedBy: the login named right after it, or $null); claimedBy lists them all.
    param($Ticket)
    $line = [regex]::Match([string]$Ticket.text, '(?im)^Upstream:[ \t]*((?:issue|PR)[ \t]+\d+.*)$')
    $counterparts = [Collections.Generic.List[object]]::new()
    $claimedBy = [Collections.Generic.List[string]]::new()
    if ($line.Success) {
        foreach ($part in ($line.Groups[1].Value -split ',')) {
            $part = $part.Trim()
            if ($part -match '^(issue|PR)\s+(\d+)\b') {
                $counterparts.Add([pscustomobject]@{ kind = $Matches[1].ToLowerInvariant(); number = [int]$Matches[2]; claimedBy = $null })
            } elseif ($part -match '^claimed by\s+([\w-]+)') {
                $claimedBy.Add($Matches[1])
                if ($counterparts.Count) { $counterparts[$counterparts.Count - 1].claimedBy = $Matches[1] }
            }
        }
    }
    [pscustomobject]@{ number = $Ticket.number; counterparts = @($counterparts); claimedBy = @($claimedBy) }
}

function Test-DivergenceTicket {
    # Whether a fork ticket records a divergence: titled "Divergence: ..." or with an "End condition" heading.
    param($Ticket)
    ([string]$Ticket.title -match '^Divergence\b') -or ([string]$Ticket.text -match '(?im)^#+\s*End condition\s*$')
}
