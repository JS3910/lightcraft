# The digest: the span since the last check-in, and one section per report area. Pure.
# Later sections add one line each to New-CheckinDigest's sections; names never change.

function Get-CheckinSpan {
    # The first check-in starts at the 2026-12-19 ticket back-fill for fork work,
    # and a week back for upstream activity.
    param(
        $State,
        [Parameter(Mandatory)] [DateTimeOffset] $Now,
        [string] $FirstRunSince = '2026-12-19T00:00:00+01:00',
        [int] $FirstRunUpstreamDays = 7
    )
    if ($State -and $State.lastCheckin) {
        $since = ConvertTo-Instant $State.lastCheckin
        return [pscustomobject]@{ firstRun = $false; since = $since; upstreamSince = $since }
    }
    [pscustomobject]@{
        firstRun      = $true
        since         = ConvertTo-Instant $FirstRunSince
        upstreamSince = $Now.AddDays(-$FirstRunUpstreamDays)
    }
}

function New-CheckinDigest {
    param(
        [Parameter(Mandatory)] $Facts,
        $State,
        [Parameter(Mandatory)] [DateTimeOffset] $Now
    )
    $span = Get-CheckinSpan -State $State -Now $Now
    [pscustomobject]@{
        since         = ConvertTo-IsoTime $span.since
        upstreamSince = ConvertTo-IsoTime $span.upstreamSince
        now           = ConvertTo-IsoTime $Now
        firstRun      = $span.firstRun
        sections      = [pscustomobject]@{
            tracking = Get-TrackingSection -Facts $Facts -Since $span.since
            pullRequests = Get-PullRequestSection -Facts $Facts -Since $span.upstreamSince
            claims   = Get-ClaimsSection -Facts $Facts -Now $Now
            divergences = Get-DivergencesSection -Facts $Facts
            activity = Get-ActivitySection -Facts $Facts -Since $span.upstreamSince
            contribute = Get-ContributeSection -Facts $Facts
            cleanup  = Get-CleanupSection -Facts $Facts.cleanup -Now $Now
            sync     = Get-SyncSection -Facts $Facts
        }
    }
}
