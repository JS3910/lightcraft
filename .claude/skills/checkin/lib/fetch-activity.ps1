# Fetch for the activity section: thin calls to gh and git that return raw facts.
# Reads only. Searches and timelines leave the user's GitHub notifications untouched.
# Not unit-tested: the first real check-in verifies them.

$script:InvolvedQuery = @'
query($q: String!, $since: DateTime!, $endCursor: String) {
  search(query: $q, type: ISSUE, first: 50, after: $endCursor) {
    pageInfo { hasNextPage endCursor }
    nodes {
      __typename
      ... on Issue { number title url state createdAt author { __typename login }
        timelineItems(first: 100, since: $since, itemTypes: [ISSUE_COMMENT, CLOSED_EVENT, REOPENED_EVENT, LABELED_EVENT, CROSS_REFERENCED_EVENT]) {
          nodes { __typename
            ... on IssueComment { createdAt author { __typename login } body url }
            ... on ClosedEvent { createdAt actor { __typename login } }
            ... on ReopenedEvent { createdAt actor { __typename login } }
            ... on LabeledEvent { createdAt actor { __typename login } label { name } }
            ... on CrossReferencedEvent { createdAt actor { __typename login } source { __typename
              ... on PullRequest { number title state url author { __typename login } }
              ... on Issue { number title state url author { __typename login } } } }
          } } }
      ... on PullRequest { number title url state createdAt author { __typename login }
        timelineItems(first: 100, since: $since, itemTypes: [ISSUE_COMMENT, PULL_REQUEST_REVIEW, CLOSED_EVENT, MERGED_EVENT, REOPENED_EVENT, LABELED_EVENT, CROSS_REFERENCED_EVENT]) {
          nodes { __typename
            ... on IssueComment { createdAt author { __typename login } body url }
            ... on PullRequestReview { createdAt author { __typename login } state body url }
            ... on ClosedEvent { createdAt actor { __typename login } }
            ... on MergedEvent { createdAt actor { __typename login } }
            ... on ReopenedEvent { createdAt actor { __typename login } }
            ... on LabeledEvent { createdAt actor { __typename login } label { name } }
            ... on CrossReferencedEvent { createdAt actor { __typename login } source { __typename
              ... on PullRequest { number title state url author { __typename login } }
              ... on Issue { number title state url author { __typename login } } } }
          } } }
    }
  }
}
'@

$script:UpdatedQuery = @'
query($q: String!, $endCursor: String) {
  search(query: $q, type: ISSUE, first: 100, after: $endCursor) {
    issueCount
    pageInfo { hasNextPage endCursor }
    nodes {
      __typename
      ... on Issue { number title state createdAt author { __typename login } }
      ... on PullRequest { number title state createdAt author { __typename login } files(first: 100) { nodes { path } } }
    }
  }
}
'@

$script:CountQuery = 'query($q: String!) { search(query: $q, type: ISSUE, first: 1) { issueCount } }'

function Invoke-GraphQLSearch {
    # All pages of a search, as one list of nodes. The query goes through a temp file, so no quoting.
    param([string] $Query, [hashtable] $Variables)
    $file = New-TemporaryFile
    try {
        Set-Content -Path $file -Value $Query -Encoding utf8
        $vars = foreach ($k in $Variables.Keys) { '-f'; "$k=$($Variables[$k])" }
        $json = Invoke-Native { gh api graphql --paginate --slurp -F "query=@$file" @vars }
        @(($json -join "`n") | ConvertFrom-Json -DateKind String | ForEach-Object { $_.data.search.nodes })
    } finally {
        Remove-Item $file -ErrorAction SilentlyContinue
    }
}

function ConvertTo-SearchTime {
    param([DateTimeOffset] $Value)
    $Value.ToUniversalTime().ToString("yyyy-MM-dd'T'HH:mm:ss'Z'", [Globalization.CultureInfo]::InvariantCulture)
}

function Get-UpdatedNodes {
    # Upstream items of one type updated in [From, To). A search returns at most 1000, so a busier
    # window is halved until each half fits.
    param([string] $Upstream, [string] $Type, [DateTimeOffset] $From, [DateTimeOffset] $To)
    $q = "repo:$Upstream is:$Type updated:$(ConvertTo-SearchTime $From)..$(ConvertTo-SearchTime $To.AddSeconds(-1))"
    $count = ((Invoke-Native { gh api graphql -f "query=$script:CountQuery" -f "q=$q" }) -join "`n" | ConvertFrom-Json).data.search.issueCount
    if ($count -gt 1000 -and ($To - $From).TotalMinutes -gt 10) {
        $middle = $From.AddTicks(($To - $From).Ticks / 2)
        Get-UpdatedNodes $Upstream $Type $From $middle
        Get-UpdatedNodes $Upstream $Type $middle $To
        return
    }
    Invoke-GraphQLSearch $script:UpdatedQuery @{ q = $q }
}

function ConvertFrom-ActorNode {
    param($Node)
    $who = if ($Node.author) { $Node.author } else { $Node.actor }
    [pscustomobject]@{ login = [string]$who.login; isBot = $who.__typename -eq 'Bot' }
}

function ConvertFrom-TimelineNode {
    param($Node)
    $who = ConvertFrom-ActorNode $Node
    $e = [ordered]@{ type = $null; at = $Node.createdAt; actor = $who.login; actorIsBot = $who.isBot }
    switch ($Node.__typename) {
        'IssueComment' { $e.type = 'comment'; $e.body = $Node.body; $e.url = $Node.url }
        'PullRequestReview' { $e.type = 'review'; $e.state = $Node.state; $e.body = $Node.body; $e.url = $Node.url }
        'ClosedEvent' { $e.type = 'closed' }
        'MergedEvent' { $e.type = 'merged' }
        'ReopenedEvent' { $e.type = 'reopened' }
        'LabeledEvent' { $e.type = 'labeled'; $e.label = $Node.label.name }
        'CrossReferencedEvent' {
            $s = $Node.source
            $e.type = 'crossReferenced'
            $e.source = [pscustomobject]@{
                number = $s.number; isPullRequest = $s.__typename -eq 'PullRequest'; title = $s.title
                state = $s.state; url = $s.url; author = [string]$s.author.login
            }
        }
        default { return }
    }
    [pscustomobject]$e
}

function Get-InvolvedFacts {
    # Upstream items we authored, commented on or were mentioned in, updated since $Since, with their timeline since then.
    param([string] $Upstream, [string] $Me, [DateTimeOffset] $Since)
    $nodes = Invoke-GraphQLSearch $script:InvolvedQuery @{
        q = "repo:$Upstream involves:$Me updated:>=$(ConvertTo-SearchTime $Since)"; since = (ConvertTo-SearchTime $Since)
    }
    foreach ($n in $nodes) {
        $author = ConvertFrom-ActorNode $n
        [pscustomobject]@{
            number = $n.number; isPullRequest = $n.__typename -eq 'PullRequest'; title = $n.title; url = $n.url
            state = $n.state; createdAt = $n.createdAt; author = $author.login; authorIsBot = $author.isBot
            events = @($n.timelineItems.nodes | ForEach-Object { ConvertFrom-TimelineNode $_ })
        }
    }
}

function Get-ActivityUpstreamItems {
    param([string] $Upstream, [DateTimeOffset] $Since, [DateTimeOffset] $Now)
    foreach ($type in 'issue', 'pr') {
        foreach ($n in (Get-UpdatedNodes $Upstream $type $Since $Now.AddMinutes(1))) {
            $author = ConvertFrom-ActorNode $n
            [pscustomobject]@{
                number = $n.number; isPullRequest = $n.__typename -eq 'PullRequest'; title = $n.title; state = $n.state
                createdAt = $n.createdAt; author = $author.login; authorIsBot = $author.isBot
                files = @($n.files.nodes.path)
            }
        }
    }
}

function Get-OurOpenPullRequestFacts {
    param([string] $Upstream)
    $json = Invoke-Native { gh pr list -R $Upstream --author '@me' --state open --limit 200 --json number,title,files }
    foreach ($pr in (($json -join "`n") | ConvertFrom-Json -DateKind String)) {
        [pscustomobject]@{ number = $pr.number; title = $pr.title; files = @($pr.files.path) }
    }
}

function Get-CommitFiles {
    param([string] $Repo, [string] $Hash)
    @(Invoke-Native { git -C $Repo show --no-renames --format= --name-only $Hash } | Where-Object { $_ })
}

function Get-DivergenceCommitFacts {
    # The commits each divergence ticket names, with the files they change. A hash the
    # repository doesn't know (another repository's, or a word that only looks like one) is left out.
    param([string] $Repo, $Tickets)
    foreach ($t in @($Tickets | Where-Object { Test-DivergenceTicket $_ })) {
        foreach ($h in (Get-TicketHashes $t | Select-Object -Unique)) {
            $r = Invoke-NativeResult { git -C $Repo rev-parse --verify --quiet "$h^{commit}" }
            if ($r.exitCode -ne 0 -or -not $r.out) { continue }
            $full = ([string]$r.out[0]).Trim()
            $subject = Invoke-Native { git -C $Repo log -1 --format=%s $full }
            [pscustomobject]@{ ticket = $t.number; hash = [string]$full; subject = [string]$subject; files = Get-CommitFiles $Repo $full }
        }
    }
}

function Get-BranchFileFacts {
    # The open branches (work outside both mains) with the subjects and files of that work.
    param([string] $Repo, $Branches, [string[]] $Ignored = @('main', 'agent-local'))
    foreach ($b in @($Branches | Where-Object { $_.commits.Count -and $Ignored -notcontains $_.name })) {
        $files = Invoke-Native { git -C $Repo log --no-renames --format= --name-only --max-count=50 $b.name --not main upstream/main }
        [pscustomobject]@{ name = $b.name; subjects = @($b.commits.subject); files = @($files | Where-Object { $_ } | Select-Object -Unique) }
    }
}

function Get-ActivityFacts {
    param(
        [Parameter(Mandatory)] [string] $Repo,
        [Parameter(Mandatory)] [string] $Upstream,
        [Parameter(Mandatory)] $Facts,
        [Parameter(Mandatory)] [DateTimeOffset] $Since,
        [DateTimeOffset] $Now = [DateTimeOffset]::Now
    )
    $me = [string](Invoke-Native { gh api user --jq .login })
    [pscustomobject]@{
        me                = $me.Trim()
        involved          = @(Get-InvolvedFacts $Upstream $me.Trim() $Since)
        upstreamItems     = @(Get-ActivityUpstreamItems $Upstream $Since $Now)
        ourPullRequests   = @(Get-OurOpenPullRequestFacts $Upstream)
        divergenceCommits = @(Get-DivergenceCommitFacts $Repo $Facts.tickets)
        branchFiles       = @(Get-BranchFileFacts $Repo $Facts.branches)
    }
}
