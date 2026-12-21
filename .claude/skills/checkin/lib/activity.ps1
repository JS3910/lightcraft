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
        $urgency = if ($needsReply -or $newPullRequests.Count) { 'needsYou' } else { 'report' }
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

function Add-AreaSource {
    param([hashtable]$Map, [string]$Key, [string]$Source)
    if (-not $Map.ContainsKey($Key)) { $Map[$Key] = [Collections.Generic.List[string]]::new() }
    if (-not $Map[$Key].Contains($Source)) { $Map[$Key].Add($Source) }
}

function Get-OurArea {
    # What our work touches, each with where it comes from ("fork ticket 85", "upstream PR 6174",
    # "branch name"): the feature codes and files of our open upstream pull requests, of the divergence
    # tickets' commits and of the open branches, and the upstream counterparts of open fork tickets.
    param($Facts)
    $a = $Facts.activity
    $codes = @{}; $files = @{}; $counterparts = @{}
    foreach ($pr in @($a.ourPullRequests)) {
        $source = "upstream PR $($pr.number)"
        foreach ($c in (Get-FeatureCodes $pr.title)) { Add-AreaSource $codes $c $source }
        foreach ($f in @($pr.files)) { Add-AreaSource $files $f $source }
    }
    foreach ($dc in @($a.divergenceCommits)) {
        $source = "fork ticket $($dc.ticket)"
        foreach ($c in (Get-FeatureCodes $dc.subject)) { Add-AreaSource $codes $c $source }
        foreach ($f in @($dc.files)) { Add-AreaSource $files $f $source }
    }
    foreach ($b in @($a.branchFiles)) {
        $source = "branch $($b.name)"
        foreach ($c in (Get-FeatureCodes (@($b.subjects) -join "`n"))) { Add-AreaSource $codes $c $source }
        foreach ($f in @($b.files)) { Add-AreaSource $files $f $source }
    }
    foreach ($t in @($Facts.tickets | Where-Object state -eq 'OPEN')) {
        foreach ($c in (Get-FeatureCodes $t.title)) { Add-AreaSource $codes $c "fork ticket $($t.number)" }
        foreach ($cp in (Get-TicketCounterparts $t).counterparts) { Add-AreaSource $counterparts ([string]$cp.number) ([string]$t.number) }
    }
    [pscustomobject]@{ codes = $codes; files = $files; counterparts = $counterparts }
}

function Get-CommonFiles {
    # Files that many changes touch, so sharing one says little about the area: files matching the
    # patterns (tests, translations, docs, lock files), hub files that more than $MinPullRequests
    # (or one in a hundred) of the span's pull requests by people change, and hub files of our own
    # that more than $MaxOurSources of our pull requests, divergences and branches change.
    param($Items, $Area, [string[]]$Patterns, [int]$MinPullRequests = 5, [int]$MaxOurSources = 6)
    $prs = @($Items | Where-Object { $_.isPullRequest -and -not (Test-BotLogin $_.author ([bool]$_.authorIsBot)) })
    $limit = [Math]::Max($MinPullRequests, [Math]::Ceiling($prs.Count / 100))
    $counts = @{}
    foreach ($pr in $prs) { foreach ($f in @($pr.files | Select-Object -Unique)) { $counts[$f] = 1 + [int]$counts[$f] } }
    $common = [Collections.Generic.HashSet[string]]::new()
    foreach ($f in @($counts.Keys) + @($Area.files.Keys)) {
        if ([int]$counts[$f] -gt $limit -or ($Area.files.ContainsKey($f) -and $Area.files[$f].Count -gt $MaxOurSources)) {
            [void]$common.Add($f); continue
        }
        foreach ($p in $Patterns) { if ($f -like $p) { [void]$common.Add($f); break } }
    }
    , $common
}

function Get-AreaMatches {
    # Why an upstream item not involving us touches our area: { by: counterpart, tickets },
    # { by: featureCode, code, ours }, { by: files, files, ours }. Files count only for pull requests by people.
    param($Item, $Area, $CommonFiles)
    if ($Area.counterparts.ContainsKey([string]$Item.number)) {
        [pscustomobject]@{ by = 'counterpart'; tickets = @($Area.counterparts[[string]$Item.number] | ForEach-Object { [int]$_ }) }
    }
    foreach ($c in (Get-FeatureCodes $Item.title)) {
        $ours = @($Area.codes.Keys | Where-Object { Test-FeatureCodesMatch $c $_ } | ForEach-Object { $Area.codes[$_] } | Select-Object -Unique)
        if ($ours.Count) { [pscustomobject]@{ by = 'featureCode'; code = $c; ours = $ours } }
    }
    if ($Item.isPullRequest -and -not (Test-BotLogin $Item.author ([bool]$Item.authorIsBot))) {
        $shared = @($Item.files | Where-Object { $Area.files.ContainsKey($_) -and -not $CommonFiles.Contains($_) } | Select-Object -Unique)
        if ($shared.Count) {
            $ours = @($shared | ForEach-Object { $Area.files[$_] } | Select-Object -Unique)
            [pscustomobject]@{ by = 'files'; files = $shared; ours = $ours }
        }
    }
}

function Get-BuiltTickets {
    # Fork tickets whose work the fork has built and could offer: closed, and labelled candidate,
    # unsure or proposed (not fork only, superseded or converged). Each with its title words and
    # the feature codes of the fork commits it names.
    param($Facts)
    $offerable = @('upstream: candidate', 'upstream: unsure', 'upstream: proposed')
    foreach ($t in @($Facts.tickets | Where-Object state -eq 'CLOSED')) {
        if (-not @($t.labels | Where-Object { $offerable -contains $_ }).Count) { continue }
        $hashes = @(Get-TicketHashes $t)
        $subjects = @($Facts.forkCommits | Where-Object { $h = $_.hash; @($hashes | Where-Object { $h.StartsWith($_) }).Count } | ForEach-Object subject)
        [pscustomobject]@{
            number = $t.number
            title  = $t.title
            words  = @(Get-TitleWords $t.title | Select-Object -Unique)
            codes  = @(Get-FeatureCodes ($subjects -join "`n"))
        }
    }
}

function Find-BuiltTicketsFor {
    # The built tickets a new upstream issue asks for: a shared feature code, or at least $MinWords
    # telling title words that make up at least half of the shorter title's.
    param($Issue, $Built, [int]$MinWords = 2)
    $words = @(Get-TitleWords $Issue.title | Select-Object -Unique)
    $codes = @(Get-FeatureCodes $Issue.title)
    foreach ($t in @($Built)) {
        $shared = @($words | Where-Object { $t.words -contains $_ })
        $shorter = [Math]::Max(1, [Math]::Min($words.Count, $t.words.Count))
        $byWords = $shared.Count -ge $MinWords -and ($shared.Count / $shorter) -ge 0.5
        $byCode = @($codes | Where-Object { $c = $_; @($t.codes | Where-Object { Test-FeatureCodesMatch $c $_ }).Count }).Count -gt 0
        if ($byWords -or $byCode) {
            [pscustomobject]@{ number = $t.number; title = $t.title; sharedWords = $shared; byFeatureCode = $byCode }
        }
    }
}

function Get-ActivitySection {
    param(
        [Parameter(Mandatory)] $Facts,
        [Parameter(Mandatory)] [DateTimeOffset] $Since,
        # Files every kind of change touches; sharing one of them is no overlap.
        [string[]] $CommonFilePatterns = @('Cargo.lock', '*Cargo.toml', '*.md', 'docs/*', '.github/*', '*/locales/*',
            '*/tests.rs', '*/tests/*', '*_tests.rs', '*/tests_*')
    )
    $activity = $Facts.activity
    if (-not $activity) { return New-DigestSection @() }
    $followed =@(Get-FollowedActivityItems $activity $Since)
    # Items reported as followed activity, including others' new pull requests on them, are not reported again.
    $reported = [Collections.Generic.HashSet[int]]::new()
    foreach ($i in @($activity.involved)) { [void]$reported.Add([int]$i.number) }
    foreach ($s in @($followed.facts.newPullRequests)) { if ($s) { [void]$reported.Add([int]$s.number) } }

    $area = Get-OurArea $Facts
    $common = Get-CommonFiles $activity.upstreamItems $area $CommonFilePatterns
    $built = @(Get-BuiltTickets $Facts)
    $relevant = [Collections.Generic.List[object]]::new()
    $others = [Collections.Generic.List[object]]::new()
    foreach ($u in @($activity.upstreamItems)) {
        if ($reported.Contains([int]$u.number) -or $u.author -eq $activity.me) { continue }
        $matched = @(Get-AreaMatches $u $area $common)
        $isNewIssue = -not $u.isPullRequest -and $u.state -eq 'OPEN' -and (ConvertTo-Instant $u.createdAt) -gt $Since -and
            -not (Test-BotLogin $u.author ([bool]$u.authorIsBot))
        $tickets = @(if ($isNewIssue) { Find-BuiltTicketsFor $u $built })
        if ($tickets.Count) {
            $relevant.Add((New-DigestItem 'chanceToContribute' 'report' @{
                number    = $u.number
                title     = $u.title
                author    = $u.author
                createdAt = $u.createdAt
                tickets   = $tickets
                matchedBy = $matched
            }))
            continue
        }
        if ($matched.Count) {
            $relevant.Add((New-DigestItem 'relevantActivity' 'report' @{
                number        = $u.number
                isPullRequest = [bool]$u.isPullRequest
                title         = $u.title
                author        = $u.author
                state         = $u.state
                isNew         = (ConvertTo-Instant $u.createdAt) -gt $Since
                matchedBy     = $matched
            }))
        } else {
            $others.Add($u)
        }
    }
    $other = if ($others.Count) {
        New-DigestItem 'otherActivity' 'count' @{
            count        = $others.Count
            issues       = @($others | Where-Object { -not $_.isPullRequest }).Count
            pullRequests = @($others | Where-Object isPullRequest).Count
            numbers      = @($others | ForEach-Object number)
        }
    }
    # A search lists at most 1000 items: say so when it found more, rather than read the rest as quiet.
    $cut = if ([int]$activity.involvedTotal -gt @($activity.involved).Count) {
        New-DigestItem 'activityCut' 'report' @{ search = 'involved'; total = [int]$activity.involvedTotal; listed = @($activity.involved).Count }
    }
    New-DigestSection @($followed + $relevant + $other + $cut)
}
