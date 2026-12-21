# Fetch for the divergences section: the upstream state of every upstream counterpart the fork
# tickets name, in one GraphQL read, and the login that counts as ours. Reads only.
# Not unit-tested: the first real check-in verifies them. Uses Invoke-Native (fetch-tracking.ps1).

function Get-DivergenceFacts {
    param(
        [Parameter(Mandatory)] [AllowEmptyCollection()] $Tickets,
        [Parameter(Mandatory)] [string] $Upstream
    )
    $me = ([string](Invoke-Native { gh api user --jq .login })).Trim()
    $numbers = @($Tickets | ForEach-Object { (Get-TicketCounterparts $_).counterparts } | ForEach-Object number | Sort-Object -Unique)
    $owner, $name = $Upstream -split '/', 2
    $items = foreach ($chunk in 0..([math]::Ceiling($numbers.Count / 50) - 1)) {
        $part = @($numbers | Select-Object -Skip ($chunk * 50) -First 50)
        if (-not $part.Count) { continue }
        $fields = ($part | ForEach-Object {
            "n$_`: issueOrPullRequest(number: $_) { __typename " +
            "... on Issue { number title state stateReason closedAt author { login } } " +
            "... on PullRequest { number title state merged closedAt author { login } } }"
        }) -join ' '
        $query = "query { repository(owner: `"$owner`", name: `"$name`") { $fields } }"
        $json = Invoke-Native { gh api graphql -f "query=$query" }
        $repo = ($json | ConvertFrom-Json -DateKind String).data.repository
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
    [pscustomobject]@{ me = $me; upstreamItems = @($items) }
}
