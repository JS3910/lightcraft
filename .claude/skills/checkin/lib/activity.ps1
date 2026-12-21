# The activity section: upstream activity relevant to our work.
# Pure: raw facts in, digest section out. Uses common.ps1 and tickets.ps1.
#
# facts.activity holds:
#   me               our GitHub login
#   involved         upstream issues and pull requests we opened, commented on or claimed, updated in
#                    the span, each with its events: { type: comment|review|closed|merged|reopened|
#                    labeled|crossReferenced, at, actor, actorIsBot, body?, url?, state?, label?, source? }
#   upstreamItems    every upstream issue and pull request updated in the span, with a pull request's files
#   ourPullRequests  our open upstream pull requests, with their files
#   divergenceCommits, branchFiles   the commits of divergence tickets and the open branches, with their files

$script:StateChangeEvents = @('closed', 'merged', 'reopened', 'labeled')

function Get-FollowedEvents {
    # The events on an item we follow that count as activity: comments and reviews by anyone other
    # than us and the bots, state changes by anyone but us, and pull requests by others that refer to it.
    param($Item, [string]$Me, [DateTimeOffset]$Since)
    foreach ($e in @($Item.events)) {
        if ((ConvertTo-Instant $e.at) -le $Since) { continue }
        if ($e.actor -eq $Me) { continue }
        $isBot = Test-BotLogin $e.actor ([bool]$e.actorIsBot)
        switch ($e.type) {
            { $_ -in 'comment', 'review' } { if (-not $isBot) { $e } }
            { $_ -in $script:StateChangeEvents } { $e }
            'crossReferenced' {
                $s = $e.source
                if ($s -and $s.isPullRequest -and $s.author -ne $Me -and -not (Test-BotLogin $s.author)) { $e }
            }
        }
    }
}

function Get-FollowedActivityItems {
    param($Activity, [DateTimeOffset]$Since)
    foreach ($i in @($Activity.involved)) {
        $events = @(Get-FollowedEvents $i $Activity.me $Since)
        if (-not $events.Count) { continue }
        $needsReply = [bool]@($events | Where-Object type -in 'comment', 'review').Count
        $newPullRequests = @($events | Where-Object type -eq 'crossReferenced' | ForEach-Object source)
        $urgency = if ($needsReply -or $newPullRequests.Count) { 4 } else { 2 }
        New-DigestItem 'followedActivity' $urgency @{
            number          = $i.number
            isPullRequest   = [bool]$i.isPullRequest
            title           = $i.title
            url             = $i.url
            state           = $i.state
            ours            = $i.author -eq $Activity.me
            needsReply      = $needsReply
            newPullRequests = $newPullRequests
            events          = $events
        }
    }
}

function Get-ActivitySection {
    param(
        [Parameter(Mandatory)] $Facts,
        [Parameter(Mandatory)] [DateTimeOffset] $Since
    )
    $activity = $Facts.activity
    New-DigestSection @(
        Get-FollowedActivityItems $activity $Since
    )
}
