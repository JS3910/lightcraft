# Fetch for the activity section: thin calls to gh and git that return raw facts.
# Reads only. Searches and timelines leave the user's GitHub notifications untouched.
# Not unit-tested: the first real check-in verifies them. Uses native.ps1.

$script:InvolvedQuery = @'
query($q: String!, $since: DateTime!, $endCursor: String) {
  search(query: $q, type: ISSUE, first: 50, after: $endCursor) {
    issueCount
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

function Invoke-GraphQLSearch {
    # All pages of a search: { nodes, total }, total being GitHub's count of matches. A search returns
    # at most 1000 nodes, so fewer nodes than total means the list was cut.
    param([string] $Query, [hashtable] $Variables)
    $vars = foreach ($k in $Variables.Keys) { '-f'; "$k=$($Variables[$k])" }
    $json = Invoke-Native { gh api graphql --paginate --slurp -f "query=$Query" @vars }
    $pages = @(($json -join "`n") | ConvertFrom-Json -DateKind String)
    [pscustomobject]@{
        nodes = @($pages | ForEach-Object { $_.data.search.nodes })
        total = [int](@($pages | ForEach-Object { $_.data.search.issueCount }) | Measure-Object -Maximum).Maximum
    }
}

function ConvertTo-SearchTime {
    param([DateTimeOffset] $Value)
    $Value.ToUniversalTime().ToString("yyyy-MM-dd'T'HH:mm:ss'Z'", [Globalization.CultureInfo]::InvariantCulture)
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
    # Upstream items we authored, commented on or were mentioned in, updated since $Since, with their
    # timeline since then: { items, total } (total: GitHub's count, more than the items when cut at 1000).
    param([string] $Upstream, [string] $Me, [DateTimeOffset] $Since)
    $found = Invoke-GraphQLSearch $script:InvolvedQuery @{
        q = "repo:$Upstream involves:$Me updated:>=$(ConvertTo-SearchTime $Since)"; since = (ConvertTo-SearchTime $Since)
    }
    $items = foreach ($n in $found.nodes) {
        $author = ConvertFrom-ActorNode $n
        [pscustomobject]@{
            number = $n.number; isPullRequest = $n.__typename -eq 'PullRequest'; title = $n.title; url = $n.url
            state = $n.state; createdAt = $n.createdAt; author = $author.login; authorIsBot = $author.isBot
            events = @($n.timelineItems.nodes | ForEach-Object { ConvertFrom-TimelineNode $_ })
        }
    }
    [pscustomobject]@{ items = @($items); total = $found.total }
}

function Get-PullRequestFiles {
    # The files each upstream pull request changes (the first 100), by number, 50 pull requests a query.
    param([string] $Upstream, [int[]] $Numbers)
    $owner, $name = $Upstream -split '/', 2
    $files = @{}
    for ($i = 0; $i -lt $Numbers.Count; $i += 50) {
        $part = @($Numbers | Select-Object -Skip $i -First 50)
        $fields = ($part | ForEach-Object { "n$_`: pullRequest(number: $_) { number files(first: 100) { nodes { path } } }" }) -join ' '
        $json = Invoke-Native { gh api graphql -f "query=query { repository(owner: `"$owner`", name: `"$name`") { $fields } }" }
        $repo = (($json -join "`n") | ConvertFrom-Json -DateKind String).data.repository
        foreach ($p in $repo.PSObject.Properties) { if ($p.Value) { $files[[int]$p.Value.number] = @($p.Value.files.nodes.path) } }
    }
    $files
}

function Get-ActivityUpstreamItems {
    # The upstream items (Get-UpstreamItemFacts, read once per check-in) updated since $Since, with the
    # files of each pull request among them.
    param([string] $Upstream, $UpstreamItems, [DateTimeOffset] $Since)
    $updated = @($UpstreamItems | Where-Object { $_.updatedAt -and (ConvertTo-Instant $_.updatedAt) -ge $Since })
    $files = Get-PullRequestFiles $Upstream @($updated | Where-Object isPullRequest | ForEach-Object { [int]$_.number })
    foreach ($u in $updated) {
        [pscustomobject]@{
            number = $u.number; isPullRequest = [bool]$u.isPullRequest; title = $u.title; state = $u.state
            createdAt = $u.createdAt; author = $u.author; authorIsBot = [bool]$u.authorIsBot
            files = @(if ($u.isPullRequest -and $files.ContainsKey([int]$u.number)) { $files[[int]$u.number] })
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
    # Branches with no work of ours (Test-NonWorkBranch: main, agent-local, sync/*) are left out.
    param([string] $Repo, $Branches)
    foreach ($b in @($Branches | Where-Object { $_.commits.Count -and -not (Test-NonWorkBranch $_.name) })) {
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
        [Parameter(Mandatory)] [string] $Login,
        [Parameter(Mandatory)] [AllowEmptyCollection()] $UpstreamItems
    )
    $involved = Get-InvolvedFacts $Upstream $Login $Since
    [pscustomobject]@{
        me                = $Login
        involved          = @($involved.items)
        involvedTotal     = $involved.total
        upstreamItems     = @(Get-ActivityUpstreamItems $Upstream $UpstreamItems $Since)
        ourPullRequests   = @(Get-OurOpenPullRequestFacts $Upstream)
        divergenceCommits = @(Get-DivergenceCommitFacts $Repo $Facts.tickets)
        branchFiles       = @(Get-BranchFileFacts $Repo $Facts.branches)
    }
}
