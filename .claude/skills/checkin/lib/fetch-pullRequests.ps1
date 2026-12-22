# Fetch for the pullRequests section: thin gh calls that return raw facts. Reads only.
# Not unit-tested: the first real check-in verifies them. Uses Invoke-Native (fetch-tracking.ps1).

$script:PullRequestQuery = @'
query($owner: String!, $name: String!, $number: Int!) {
  repository(owner: $owner, name: $name) {
    pullRequest(number: $number) {
      number title url isDraft mergeable reviewDecision body headRefOid
      commits(last: 1) { nodes { commit { statusCheckRollup { contexts(first: 100) { nodes {
        __typename
        ... on CheckRun { name status conclusion checkSuite { workflowRun { workflow { name } } } }
        ... on StatusContext { context state }
      } } } } } }
      reviewThreads(first: 100) { nodes {
        isResolved isOutdated path
        comments(first: 1) { nodes { author { __typename login } body url } }
      } }
      comments(last: 50) { nodes { author { __typename login } body createdAt viewerDidAuthor } }
      reviews(last: 50) { nodes { author { __typename login } body createdAt viewerDidAuthor } }
    }
  }
}
'@

function ConvertFrom-CheckContext {
    # A check run or a commit status as { name, workflow, status, conclusion }.
    param($Context)
    if ($Context.__typename -eq 'StatusContext') {
        $status = if ($Context.state -in 'PENDING', 'EXPECTED') { 'PENDING' } else { 'COMPLETED' }
        $conclusion = if ($status -eq 'COMPLETED') { $Context.state } else { '' }
        return [pscustomobject]@{ name = $Context.context; workflow = 'status'; status = $status; conclusion = $conclusion }
    }
    [pscustomobject]@{
        name       = $Context.name
        workflow   = [string]$Context.checkSuite.workflowRun.workflow.name
        status     = $Context.status
        conclusion = [string]$Context.conclusion
    }
}

function Test-BotAuthor {
    # A GraphQL author node is a bot's by its type, or by its login (Test-BotLogin, common.ps1).
    param($Author)
    Test-BotLogin ([string]$Author.login) ($Author.__typename -eq 'Bot')
}

function Get-OpenPullRequestFact {
    # One open pull request of ours: state, checks, the workflow runs on its head (a run that waits
    # for a maintainer's approval shows only there), review threads and comments.
    param([Parameter(Mandatory)] [string] $Upstream, [Parameter(Mandatory)] [int] $Number)
    $owner, $name = $Upstream -split '/', 2
    $pr = $null
    foreach ($try in 1..2) {
        $json = Invoke-Native {
            gh api graphql -f "query=$script:PullRequestQuery" -F "owner=$owner" -F "name=$name" -F "number=$Number"
        }
        $pr = ($json | ConvertFrom-Json -DateKind String).data.repository.pullRequest
        # GitHub works out mergeability on first ask; ask once more for an answer.
        if ($pr.mergeable -ne 'UNKNOWN') { break }
        Start-Sleep -Seconds 3
    }
    $contexts = @($pr.commits.nodes | ForEach-Object { $_.commit.statusCheckRollup.contexts.nodes } | Where-Object { $_ })
    $runs = Invoke-Native { gh api "repos/$Upstream/actions/runs?head_sha=$($pr.headRefOid)&per_page=100" } | ConvertFrom-Json -DateKind String
    [pscustomobject]@{
        number         = $pr.number
        title          = $pr.title
        url            = $pr.url
        isDraft        = $pr.isDraft
        mergeable      = $pr.mergeable
        reviewDecision = [string]$pr.reviewDecision
        body           = [string]$pr.body
        checks         = @($contexts | ForEach-Object { ConvertFrom-CheckContext $_ })
        runs           = @($runs.workflow_runs | ForEach-Object {
                [pscustomobject]@{ name = $_.name; status = $_.status; conclusion = [string]$_.conclusion } })
        threads        = @($pr.reviewThreads.nodes | ForEach-Object {
                $first = @($_.comments.nodes)[0]
                [pscustomobject]@{
                    resolved = $_.isResolved; outdated = $_.isOutdated; path = $_.path
                    author = $first.author.login; bot = Test-BotAuthor $first.author
                    url = $first.url; body = $first.body
                } })
        # Comments and the texts of reviews alike.
        comments       = @(@($pr.comments.nodes) + @($pr.reviews.nodes) | Where-Object { $_.body } | ForEach-Object {
                [pscustomobject]@{
                    author = $_.author.login; bot = Test-BotAuthor $_.author; ours = [bool]$_.viewerDidAuthor
                    createdAt = $_.createdAt; body = $_.body
                } })
    }
}

function Get-PullRequestFacts {
    # Our upstream pull requests: the open ones in full, the merged and closed ones briefly, the
    # state of every base a draft builds on, and the merge bot's open integration batches.
    param(
        [Parameter(Mandatory)] [string] $Upstream,
        # Our upstream pull requests, any state (Get-OurUpstreamPullRequests).
        [AllowEmptyCollection()] $OurPullRequests = @(),
        [string] $MergeBot = 'app/autocraft-bot'
    )
    $ours = @($OurPullRequests | ForEach-Object {
            [pscustomobject]@{ number = $_.number; title = $_.title; url = $_.url; state = $_.state; mergedAt = $_.mergedAt; closedAt = $_.closedAt }
        })
    $open = @($ours | Where-Object state -eq 'OPEN' | ForEach-Object { Get-OpenPullRequestFact $Upstream $_.number })
    $bases = foreach ($n in @($open | ForEach-Object { Get-PullRequestBaseNumbers $_.body } | Select-Object -Unique)) {
        $known = @($ours | Where-Object number -eq $n)[0]
        $state = if ($known) { $known.state } else {
            (Invoke-Native { gh pr view $n -R $Upstream --json state } | ConvertFrom-Json).state
        }
        [pscustomobject]@{ number = $n; state = $state }
    }
    $batches = Invoke-Native {
        gh pr list -R $Upstream --author $MergeBot --state open --limit 100 --json number,title,body
    } | ConvertFrom-Json -DateKind String
    [pscustomobject]@{
        open    = $open
        closed  = @($ours | Where-Object state -ne 'OPEN')
        bases   = @($bases)
        batches = @($batches)
    }
}
