# Fetch for the contribute section: every upstream issue and pull request by title, and our login,
# so the classifier can search them for duplicates by keywords with no search rate limit.
# Reads only. Not unit-tested: the first real check-in verifies it. Uses Invoke-Native.

function Get-UpstreamItemFacts {
    # Every upstream issue and pull request, any state: number, title, state, author.
    param([Parameter(Mandatory)] [string] $Upstream, [int] $Limit = 50000)
    $issues = Invoke-Native { gh issue list -R $Upstream --state all --limit $Limit --json number,title,state,author }
    $pulls = Invoke-Native { gh pr list -R $Upstream --state all --limit $Limit --json number,title,state,author }
    foreach ($i in ($issues | ConvertFrom-Json -DateKind String)) {
        [pscustomobject]@{ number = $i.number; title = $i.title; state = $i.state; isPullRequest = $false; author = $i.author.login }
    }
    foreach ($p in ($pulls | ConvertFrom-Json -DateKind String)) {
        [pscustomobject]@{ number = $p.number; title = $p.title; state = $p.state; isPullRequest = $true; author = $p.author.login }
    }
}

function Get-ContributeFacts {
    param([Parameter(Mandatory)] [string] $Upstream)
    [pscustomobject]@{
        login         = ([string](Invoke-Native { gh api user --jq .login })).Trim()
        upstreamItems = @(Get-UpstreamItemFacts $Upstream)
    }
}
