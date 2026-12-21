# The claims section: our claims on upstream issues, and claims elsewhere on work the fork has built.
# Follows craft-contrib's claims standard (standards/claims.md). Pure: raw facts in, digest section out.
#
# Facts (facts.claims): login (ours), issues [{ number, title, state, author, comments [{ author,
# createdAt, body }] }], pullRequests [{ number, title, state, isDraft, author, createdAt, closedAt,
# mergedAt, body, commits [{ committedDate }], comments [...] }]. Fork tickets come from facts.tickets.

function Test-ClaimText {
    # Whether a comment says that its author is working on the issue ("Working on this.").
    param([string]$Body)
    $Body -match "(?i)\bworking on\b|\bI(?:'ll| will) (?:take|pick up|work on)\b|\bclaiming\b"
}

function Test-PullRequestNamesIssue {
    # Whether a pull request claims an issue of its own repository: "Fixes #N", "Part of #N" and the like.
    param($PullRequest, [int]$Number)
    [string]$PullRequest.body -match "(?i)\b(?:fix(?:es|ed)?|close[sd]?|resolve[sd]?|part of)\s+(?<![\w/])#$Number\b"
}

function Get-IssueClaim {
    # A claimant's claim on an issue under the standard: their latest claim comment, their pull requests
    # that name the issue, and the visible progress since (an update comment, a pull request opened,
    # draft or not, a commit pushed to one). Null when the claimant holds no claim on it.
    param($Issue, [string]$Claimant, $PullRequests)
    $theirs = @($Issue.comments | Where-Object author -eq $Claimant | Sort-Object { ConvertTo-Instant $_.createdAt })
    $comment = @($theirs | Where-Object { Test-ClaimText $_.body }) | Select-Object -Last 1
    $linked = @($PullRequests | Where-Object { $_.author -eq $Claimant -and (Test-PullRequestNamesIssue $_ $Issue.number) })
    if (-not $comment -and -not $linked.Count) { return $null }

    $events = [Collections.Generic.List[object]]::new()
    if ($comment) {
        $claimedAt = ConvertTo-Instant $comment.createdAt
        $events.Add([pscustomobject]@{ at = $claimedAt; what = 'claim comment' })
        foreach ($c in $theirs) {
            if ((ConvertTo-Instant $c.createdAt) -gt $claimedAt) {
                $events.Add([pscustomobject]@{ at = ConvertTo-Instant $c.createdAt; what = 'update comment' })
            }
        }
    }
    foreach ($pr in $linked) {
        $what = if ($pr.isDraft) { "draft pull request $($pr.number)" } else { "pull request $($pr.number)" }
        $events.Add([pscustomobject]@{ at = ConvertTo-Instant $pr.createdAt; what = "$what opened" })
        foreach ($commit in @($pr.commits)) {
            $events.Add([pscustomobject]@{ at = ConvertTo-Instant $commit.committedDate; what = "commit pushed to pull request $($pr.number)" })
        }
    }
    $last = @($events | Sort-Object at) | Select-Object -Last 1
    [pscustomobject]@{
        claimedAt     = if ($comment) { ConvertTo-Instant $comment.createdAt } else { (@($events | Sort-Object at) | Select-Object -First 1).at }
        lastProgress  = $last
        pullRequests  = $linked
        openPullRequest = @($linked | Where-Object state -eq 'OPEN') | Select-Object -First 1
    }
}

function Get-OurClaimItems {
    param($Claims, [DateTimeOffset]$Now, [double]$AtRiskAfterHours, [double]$LapseAfterHours)
    $ours = @($Claims.pullRequests | Where-Object author -eq $Claims.login)
    foreach ($issue in @($Claims.issues | Where-Object state -eq 'OPEN')) {
        $claim = Get-IssueClaim $issue $Claims.login $ours
        if (-not $claim) { continue }
        $age = ($Now - $claim.lastProgress.at).TotalHours
        $kind = if ($claim.openPullRequest) { 'claim' }
                elseif ($age -ge $LapseAfterHours) { 'lapsedClaim' }
                elseif ($age -ge $AtRiskAfterHours) { 'atRiskClaim' }
                else { 'claim' }
        $urgency = @{ claim = 0; atRiskClaim = 10; lapsedClaim = 9 }[$kind]
        New-DigestItem $kind $urgency @{
            issue            = $issue.number
            title            = $issue.title
            claimedAt        = ConvertTo-IsoTime $claim.claimedAt
            lastProgress     = ConvertTo-IsoTime $claim.lastProgress.at
            lastProgressWhat = $claim.lastProgress.what
            liveBy           = if ($claim.openPullRequest) { 'openPullRequest' } else { 'progress' }
            lapsesAt         = if ($claim.openPullRequest) { $null } else { ConvertTo-IsoTime $claim.lastProgress.at.AddHours($LapseAfterHours) }
            pullRequests     = @($claim.pullRequests | ForEach-Object { [pscustomobject]@{ number = $_.number; state = $_.state; isDraft = $_.isDraft } })
        }
    }
}

function Get-TicketCounterparts {
    # A fork ticket's upstream-counterpart line, its first line: "Upstream: issue N, PR M, claimed by <login>".
    # Null when the first line is no such line.
    param($Ticket)
    $first = ([string]$Ticket.text -split "`r?`n", 2)[0]
    if ($first -notmatch '^\s*Upstream:\s*(.*)$') { return $null }
    $line = $Matches[1]
    $claimant = if ($line -match '(?i)\bclaimed by\s+@?([\w-]+)') { $Matches[1] } else { $null }
    [pscustomobject]@{
        counterparts = @([regex]::Matches($line, '(?i)\b(issue|PR)\s+(\d+)') | ForEach-Object {
            [pscustomobject]@{ type = $_.Groups[1].Value.ToLowerInvariant(); number = [int]$_.Groups[2].Value }
        })
        claimant     = $claimant
    }
}

function Get-QuestionToAuthor {
    # Our latest comment, on the issue or on the pull request, that asks the pull request's author
    # (mentions them), made since the pull request opened; and their first answer after it.
    param($PullRequest, $Issue, [string]$Login)
    $opened = ConvertTo-Instant $PullRequest.createdAt
    $comments = @(@($PullRequest.comments) + @($Issue.comments) | Where-Object { $_ } | Sort-Object { ConvertTo-Instant $_.createdAt })
    $mention = '@' + [regex]::Escape($PullRequest.author) + '\b'
    $question = @($comments | Where-Object {
            $_.author -eq $Login -and $_.body -match $mention -and (ConvertTo-Instant $_.createdAt) -ge $opened
        }) | Select-Object -Last 1
    if (-not $question) { return $null }
    $askedAt = ConvertTo-Instant $question.createdAt
    $answer = @($comments | Where-Object { $_.author -eq $PullRequest.author -and (ConvertTo-Instant $_.createdAt) -gt $askedAt }) |
        Select-Object -First 1
    [pscustomobject]@{ askedAt = $askedAt; answeredAt = if ($answer) { ConvertTo-Instant $answer.createdAt } else { $null } }
}

function Get-ClaimedElsewhereItems {
    # One item per claimant and upstream counterpart, from the fork tickets that name a claimant.
    param($Tickets, $Claims, [DateTimeOffset]$Now, [double]$LapseAfterHours)
    $groups = [ordered]@{}
    foreach ($t in @($Tickets)) {
        if (@($t.labels) -contains 'upstream: converged') { continue }
        $line = Get-TicketCounterparts $t
        if (-not $line -or -not $line.claimant -or -not $line.counterparts.Count) { continue }
        $key = $line.claimant + '|' + (($line.counterparts | ForEach-Object { "$($_.type) $($_.number)" } | Sort-Object) -join ',')
        if (-not $groups.Contains($key)) { $groups[$key] = [pscustomobject]@{ line = $line; tickets = [Collections.Generic.List[int]]::new(); superseded = $true } }
        $groups[$key].tickets.Add([int]$t.number)
        if (@($t.labels) -notcontains 'upstream: superseded') { $groups[$key].superseded = $false }
    }
    $urgency = @{ takeOver = 2; ask = 2; readAnswer = 2; wait = 1; none = 0 }
    foreach ($g in $groups.Values) {
        $claimant = $g.line.claimant
        $issueNumbers = @($g.line.counterparts | Where-Object type -eq 'issue' | ForEach-Object number)
        $prNumbers = @($g.line.counterparts | Where-Object type -eq 'pr' | ForEach-Object number)
        $issue = @($Claims.issues | Where-Object { $issueNumbers -contains $_.number }) | Select-Object -First 1
        # The claimant's pull requests: those the line names, and those that name its issue.
        $theirs = @($Claims.pullRequests | Where-Object {
                $pr = $_
                $pr.author -eq $claimant -and (($prNumbers -contains $pr.number) -or
                    @($issueNumbers | Where-Object { Test-PullRequestNamesIssue $pr $_ }).Count)
            })
        $open = @($theirs | Where-Object state -eq 'OPEN') | Select-Object -First 1

        $facts = [ordered]@{
            claimant     = $claimant
            counterparts = @($g.line.counterparts | ForEach-Object { "$($_.type -replace '^pr$', 'PR') $($_.number)" })
            tickets      = @($g.tickets)
            issue        = if ($issue) { $issue.number } else { $null }
            title        = if ($issue) { $issue.title } elseif ($theirs.Count) { $theirs[0].title } else { $null }
            pullRequest  = if ($open) { $open.number } else { $null }
            superseded   = $g.superseded
            status       = $null
            nextStep     = 'none'
        }
        if ($open) {
            $facts.status = 'openPullRequest'
            $q = Get-QuestionToAuthor $open $issue $Claims.login
            if (-not $q) { $facts.nextStep = 'ask' }
            else {
                $facts.askedAt = ConvertTo-IsoTime $q.askedAt
                $facts.waitEndsAt = ConvertTo-IsoTime $q.askedAt.AddHours($LapseAfterHours)
                if ($q.answeredAt) { $facts.answeredAt = ConvertTo-IsoTime $q.answeredAt; $facts.nextStep = 'readAnswer' }
                elseif ($Now -lt $q.askedAt.AddHours($LapseAfterHours)) { $facts.nextStep = 'wait' }
                else { $facts.nextStep = 'takeOver' }
            }
        } elseif (@($theirs | Where-Object state -eq 'MERGED').Count) {
            $facts.status = 'ended'
        } elseif ($issue -and $issue.state -eq 'OPEN') {
            $claim = Get-IssueClaim $issue $claimant $theirs
            if (-not $claim) { $facts.status = 'noClaim' }
            else {
                $facts.claimedAt = ConvertTo-IsoTime $claim.claimedAt
                $facts.lastProgress = ConvertTo-IsoTime $claim.lastProgress.at
                $facts.lastProgressWhat = $claim.lastProgress.what
                $facts.lapsesAt = ConvertTo-IsoTime $claim.lastProgress.at.AddHours($LapseAfterHours)
                if ($Now -lt $claim.lastProgress.at.AddHours($LapseAfterHours)) { $facts.status = 'live' }
                else { $facts.status = 'lapsed'; $facts.nextStep = 'takeOver' }
            }
        } elseif ($issue) {
            $facts.status = 'ended'
        } elseif ($theirs.Count) {
            # Only closed pull requests of theirs, and no issue: nothing holds the claim any more.
            $facts.status = 'lapsed'; $facts.nextStep = 'takeOver'
        } else {
            $facts.status = 'unknown'
        }
        # Superseded: the fork has judged their version to cover ours, so there is nothing to offer.
        if ($g.superseded) { $facts.nextStep = 'none' }
        New-DigestItem 'claimedElsewhere' $urgency[$facts.nextStep] ([hashtable]$facts)
    }
}

function Get-ClaimsSection {
    param(
        [Parameter(Mandatory)] $Facts,
        [Parameter(Mandatory)] [DateTimeOffset] $Now,
        # Ours count as at risk this long after the last visible progress: well before they lapse.
        [double] $AtRiskAfterHours = 16,
        # The standard's 24 hours.
        [double] $LapseAfterHours = 24
    )
    $claims = $Facts.claims
    New-DigestSection @(
        Get-OurClaimItems $claims $Now $AtRiskAfterHours $LapseAfterHours
        Get-ClaimedElsewhereItems $Facts.tickets $claims $Now $LapseAfterHours
    )
}
