# Fetch for the divergences section: the upstream state of every upstream counterpart the fork
# tickets name, in one GraphQL read, and the login that counts as ours. Reads only.
# Not unit-tested: the first real check-in verifies them. Uses Invoke-Native (fetch-tracking.ps1).

function Get-DivergenceFacts {
    param(
        [Parameter(Mandatory)] [AllowEmptyCollection()] $Tickets,
        [Parameter(Mandatory)] [string] $Upstream,
        [Parameter(Mandatory)] [string] $Login
    )
    $me = $Login
    $numbers = @($Tickets | ForEach-Object { (Get-TicketCounterparts $_).counterparts } | ForEach-Object number | Sort-Object -Unique)
    $owner, $name = $Upstream -split '/', 2
    $missing = [Collections.Generic.List[int]]::new()
    $items = foreach ($chunk in 0..([math]::Ceiling($numbers.Count / 50) - 1)) {
        $part = @($numbers | Select-Object -Skip ($chunk * 50) -First 50)
        if (-not $part.Count) { continue }
        $fields = ($part | ForEach-Object {
            "n$_`: issueOrPullRequest(number: $_) { __typename " +
            "... on Issue { number title state stateReason closedAt author { login } } " +
            "... on PullRequest { number title state merged closedAt author { login } } }"
        }) -join ' '
        $query = "query { repository(owner: `"$owner`", name: `"$name`") { $fields } }"
        # A number upstream does not have fails the query (exit 1) but still answers the rest, with a
        # NOT_FOUND error for it: that number is a bad Upstream line, reported, not the end of the gather.
        # Any other error (auth, network, rate limit) throws.
        $r = Invoke-NativeResult { gh api graphql -f "query=$query" }
        $answer = if ($r.out) { try { ($r.out -join "`n") | ConvertFrom-Json -DateKind String } catch { $null } }
        $errors = @($answer.errors | Where-Object { $_ })
        if ($r.exitCode -ne 0 -and (-not $answer -or -not $errors.Count -or @($errors | Where-Object type -ne 'NOT_FOUND').Count)) {
            throw "Failed ($($r.exitCode)): gh api graphql (divergence counterparts): $($r.err)"
        }
        foreach ($e in $errors) { if ("$($e.path[-1])" -match '^n(\d+)$') { $missing.Add([int]$Matches[1]) } }
        $repo = $answer.data.repository
        foreach ($p in $repo.PSObject.Properties) {
            $u = $p.Value
            if (-not $u) { continue }
            [pscustomobject]@{
                type        = if ($u.__typename -eq 'PullRequest') { 'pr' } else { 'issue' }
                number      = $u.number
                title       = $u.title
                author      = $u.author.login
                state       = $u.state
                stateReason = $u.stateReason
                merged      = [bool]$u.merged
                closedAt    = $u.closedAt
            }
        }
    }
    [pscustomobject]@{ me = $me; upstreamItems = @($items); missing = @($missing) }
}
