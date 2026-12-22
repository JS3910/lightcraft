# The pullRequests section: our upstream pull requests, open ones and those that merged or closed
# in the span. Pure: raw facts in, digest section out. Uses common.ps1.

function Get-PullRequestCiState {
    # passed, failing, pending, awaitingApproval (the runs wait for a maintainer to approve them)
    # or notRun. Only checks from a workflow count; a review bot's check (CodeRabbit) is no CI.
    param($PullRequest)
    $ci = @($PullRequest.checks | Where-Object { $_.workflow })
    $approval = @($PullRequest.runs | Where-Object conclusion -eq 'action_required')
    if ($approval.Count -and -not $ci.Count) { return 'awaitingApproval' }
    if (-not $ci.Count) { return 'notRun' }
    if (@(Get-FailingCheckNames $PullRequest).Count) { return 'failing' }
    if (@($ci | Where-Object { $_.status -ne 'COMPLETED' }).Count) { return 'pending' }
    'passed'
}

function Get-FailingCheckNames {
    param($PullRequest)
    $failed = 'FAILURE', 'TIMED_OUT', 'CANCELLED', 'STARTUP_FAILURE', 'ERROR', 'ACTION_REQUIRED'
    @($PullRequest.checks | Where-Object { $_.workflow -and $failed -contains $_.conclusion } | ForEach-Object name)
}

function Get-UnresolvedThreads {
    param($PullRequest)
    foreach ($t in @($PullRequest.threads | Where-Object { -not $_.resolved })) {
        [pscustomobject]@{
            author = $t.author; bot = [bool]$t.bot; path = $t.path; outdated = [bool]$t.outdated
            url = $t.url; body = $t.body
        }
    }
}

function Get-PullRequestBaseNumbers {
    # The pull requests a stacked one builds on, as its body names them: "builds on #6095",
    # "stacked on #6090 and #6095", "depends on", "on top of". The fetch uses it too.
    param([string]$Body)
    $phrases = [regex]::Matches($Body, '(?i)\b(?:builds on|stacked on|depends on|on top of)\s+((?:#\d+(?:\s*(?:,|and)\s*)?)+)')
    @($phrases | ForEach-Object { [regex]::Matches($_.Groups[1].Value, '#(\d+)') } |
        ForEach-Object { [int]$_.Groups[1].Value } | Select-Object -Unique)
}

function Test-CanLeaveDraft {
    # A draft whose every base pull request has merged.
    param($PullRequest, [int[]]$Bases, $BaseStates)
    if (-not $PullRequest.isDraft -or -not $Bases.Count) { return $false }
    foreach ($n in $Bases) {
        if (@($BaseStates | Where-Object { $_.number -eq $n -and $_.state -eq 'MERGED' }).Count -eq 0) { return $false }
    }
    $true
}

function Test-HandedToMergeBot {
    # Upstream's merge bot (AutoCraft) has taken it: its "Approved for merge" reply on the pull
    # request, or an open integration batch that lists it. The bot pushes its own fixes; we don't push.
    param($PullRequest, $Batches)
    $approved = @($PullRequest.comments | Where-Object {
            $_.bot -and $_.author -match 'autocraft' -and $_.body -match '(?i)approved for merge' })
    if ($approved.Count) { return $true }
    $mention = '(?<![\w/])(?:lightcraft)?#' + $PullRequest.number + '(?!\d)'
    [bool]@($Batches | Where-Object { [string]$_.body -match $mention }).Count
}

function Get-UpdateRequest {
    # The latest request by a person to bring the branch up to date with upstream's main, while it
    # still conflicts. Upstream's rules say a conflict alone is no reason to update, so a conflict
    # nobody asked about is not a fact of the digest at all.
    param($PullRequest)
    if ($PullRequest.mergeable -ne 'CONFLICTING') { return $null }
    $asks = '(?i)\brebase\b|\b(?:merge|update)\b[^.\n]{0,40}\bmain\b|\b(?:resolve|fix)\b[^.\n]{0,40}\bconflicts?\b'
    $PullRequest.comments | Where-Object { -not $_.bot -and -not $_.ours -and $_.body -match $asks } |
        Sort-Object { ConvertTo-Instant $_.createdAt } | Select-Object -Last 1 -Property author, createdAt, body
}

function Get-OpenPullRequestUrgency {
    # The urgency level (Get-UrgencyLevels): urgent for a failing check or a change request; needsYou
    # when something waits on us or a maintainer; report when ready and waiting on nobody; count for a
    # draft at rest.
    param($PullRequest, $Facts)
    if ($Facts.ci -eq 'failing' -or $Facts.reviewDecision -eq 'CHANGES_REQUESTED') { return 'urgent' }
    if ($Facts.ci -eq 'awaitingApproval' -or $Facts.updateRequest -or $Facts.canLeaveDraft -or
        @($Facts.unresolvedThreads).Count) { return 'needsYou' }
    if ($PullRequest.isDraft -and -not $Facts.handedToMergeBot) { return 'count' }
    'report'
}

function Get-OpenPullRequestItems {
    param($PullRequests)
    foreach ($pr in @($PullRequests.open)) {
        $bases = @(Get-PullRequestBaseNumbers $pr.body)
        $request = Get-UpdateRequest $pr
        $facts = @{
            number            = $pr.number
            title             = $pr.title
            url               = $pr.url
            isDraft           = [bool]$pr.isDraft
            ci                = Get-PullRequestCiState $pr
            failingChecks     = @(Get-FailingCheckNames $pr)
            reviewDecision    = [string]$pr.reviewDecision
            unresolvedThreads = @(Get-UnresolvedThreads $pr)
            updateRequest     = $request
            bases             = $bases
            canLeaveDraft     = Test-CanLeaveDraft $pr $bases $PullRequests.bases
            # A request to update means it is with us again.
            handedToMergeBot  = -not $request -and (Test-HandedToMergeBot $pr $PullRequests.batches)
        }
        New-DigestItem 'openPullRequest' (Get-OpenPullRequestUrgency $pr $facts) $facts
    }
}

function Get-ClosedPullRequestItems {
    # Ours that merged (what upstream took) or closed unmerged since the last check-in.
    param($PullRequests, [DateTimeOffset]$Since)
    foreach ($pr in @($PullRequests.closed)) {
        $merged = $pr.state -eq 'MERGED'
        $at = if ($merged) { $pr.mergedAt } else { $pr.closedAt }
        if (-not $at -or (ConvertTo-Instant $at) -le $Since) { continue }
        $kind = if ($merged) { 'mergedPullRequest' } else { 'closedPullRequest' }
        New-DigestItem $kind 'report' @{ number = $pr.number; title = $pr.title; url = $pr.url; at = $at }
    }
}

function Get-PullRequestSection {
    param(
        [Parameter(Mandatory)] $Facts,
        [Parameter(Mandatory)] [DateTimeOffset] $Since
    )
    New-DigestSection @(
        Get-OpenPullRequestItems $Facts.pullRequests
        Get-ClosedPullRequestItems $Facts.pullRequests $Since
    )
}
