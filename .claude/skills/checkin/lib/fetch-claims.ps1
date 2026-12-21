# Fetch for the claims section: thin gh reads of upstream that return raw facts. Reads only.
# Not unit-tested: the first real check-in verifies them. Uses Invoke-Native (fetch-tracking.ps1)
# Get-TicketCounterparts (tickets.ps1) and Test-PullRequestNamesIssue (claims.ps1).

$script:ClaimsPullRequestFields = 'number,title,state,isDraft,author,createdAt,closedAt,mergedAt,body,commits,comments'

function ConvertTo-ClaimsComment {
    # An issue comment from the REST API ({ user.login, created_at }) or from gh's JSON
    # ({ author.login, createdAt }) as { author, createdAt, body }.
    param($Comment)
    $author = if ($Comment.user) { $Comment.user.login } else { $Comment.author.login }
    $created = if ($Comment.created_at) { $Comment.created_at } else { $Comment.createdAt }
    [pscustomobject]@{ author = $author; createdAt = $created; body = $Comment.body }
}

function ConvertTo-ClaimsPullRequest {
    param($PullRequest)
    [pscustomobject]@{
        number    = $PullRequest.number
        title     = $PullRequest.title
        state     = $PullRequest.state
        isDraft   = [bool]$PullRequest.isDraft
        author    = $PullRequest.author.login
        createdAt = $PullRequest.createdAt
        closedAt  = $PullRequest.closedAt
        mergedAt  = $PullRequest.mergedAt
        body      = $PullRequest.body
        commits   = @($PullRequest.commits | Where-Object { $_ } | ForEach-Object { [pscustomobject]@{ committedDate = $_.committedDate } })
        comments  = @($PullRequest.comments | Where-Object { $_ } | ForEach-Object { ConvertTo-ClaimsComment $_ })
    }
}

function Get-ClaimsIssue {
    # An upstream issue with every comment on it; null when upstream has no such issue (a bad Upstream line).
    param([string]$Upstream, [int]$Number)
    $json = Invoke-Native { gh api "repos/$Upstream/issues/$Number" } -NotFound $script:GhNotFound
    if (-not $json) { return $null }
    $issue = ($json -join "`n") | ConvertFrom-Json -DateKind String
    $comments = Invoke-Native { gh api --paginate --slurp "repos/$Upstream/issues/$Number/comments" } |
        ConvertFrom-Json -DateKind String
    [pscustomobject]@{
        number   = $issue.number
        title    = $issue.title
        state    = ([string]$issue.state).ToUpperInvariant()
        author   = $issue.user.login
        comments = @($comments | ForEach-Object { $_ } | ForEach-Object { ConvertTo-ClaimsComment $_ })
    }
}

function Get-ClaimsPullRequest {
    # Null when upstream has no such pull request (a bad Upstream line).
    param([string]$Upstream, [int]$Number)
    $json = Invoke-Native { gh pr view $Number -R $Upstream --json $script:ClaimsPullRequestFields } -NotFound $script:GhNotFound
    if (-not $json) { return $null }
    ConvertTo-ClaimsPullRequest (($json -join "`n") | ConvertFrom-Json -DateKind String)
}

function Get-ClaimsFacts {
    # Our upstream pull requests; the open upstream issues we commented on; and, for each fork ticket
    # whose upstream-counterpart line names a claimant, the issues and pull requests it names and the
    # claimant's pull requests that name those issues.
    param(
        [Parameter(Mandatory)] [string] $Upstream,
        $Tickets,
        [Parameter(Mandatory)] [string] $Login,
        # Our upstream pull requests, any state (Get-OurUpstreamPullRequests).
        [AllowEmptyCollection()] $OurPullRequests = @()
    )
    $login = $Login
    $issues = @{}
    $pullRequests = @{}
    $missing = [Collections.Generic.List[int]]::new()

    # Commits only where they can matter: an open pull request keeps a claim live by itself, so only
    # our closed ones that name an issue we commented on are read in full. (Listing commits for every
    # pull request at once exceeds GitHub's GraphQL node limit.)
    $ours = @($OurPullRequests)
    $commented = Invoke-Native { gh search issues --repo $Upstream --commenter '@me' --include-prs=false --state open --limit 1000 --json number } |
        ConvertFrom-Json -DateKind String
    foreach ($i in @($commented)) { $issues[[int]$i.number] = Get-ClaimsIssue $Upstream $i.number }
    foreach ($pr in @($ours)) {
        $namesOne = @($issues.Keys | Where-Object { Test-PullRequestNamesIssue $pr $_ }).Count
        $pullRequests[[int]$pr.number] = if ($pr.state -ne 'OPEN' -and $namesOne) { Get-ClaimsPullRequest $Upstream $pr.number }
                                         else { ConvertTo-ClaimsPullRequest $pr }
    }

    foreach ($t in @($Tickets)) {
        if (@($t.labels) -contains 'upstream: converged') { continue }
        $line = Get-TicketCounterparts $t
        if (-not $line -or -not $line.claimant) { continue }
        foreach ($c in $line.counterparts) {
            # A number upstream does not have is noted in missing and skipped, not the end of the gather.
            if ($missing.Contains($c.number)) { continue }
            if ($c.type -eq 'pr') {
                if (-not $pullRequests.ContainsKey($c.number)) {
                    $pr = Get-ClaimsPullRequest $Upstream $c.number
                    if ($pr) { $pullRequests[$c.number] = $pr } else { $missing.Add($c.number) }
                }
                continue
            }
            if (-not $issues.ContainsKey($c.number)) {
                $issue = Get-ClaimsIssue $Upstream $c.number
                if (-not $issue) { $missing.Add($c.number); continue }
                $issues[$c.number] = $issue
            }
            $found = Invoke-Native { gh pr list -R $Upstream --author $line.claimant --state all --search "$($c.number)" --limit 100 --json number,body } |
                ConvertFrom-Json -DateKind String
            foreach ($pr in @($found | Where-Object { Test-PullRequestNamesIssue $_ $c.number })) {
                if (-not $pullRequests.ContainsKey([int]$pr.number)) {
                    $full = Get-ClaimsPullRequest $Upstream $pr.number
                    if ($full) { $pullRequests[[int]$pr.number] = $full }
                }
            }
        }
    }

    [pscustomobject]@{
        login        = $login
        issues       = @($issues.Values | Sort-Object number)
        pullRequests = @($pullRequests.Values | Sort-Object number)
        missing      = @($missing)
    }
}
