# The divergences section: every divergence checked against its end condition.
# Pure: raw facts in, digest section out. Uses common.ps1 and tickets.ps1.
# A divergence is a fork ticket whose body names its upstream counterparts on the fixed first line
# "Upstream: issue N, PR N[, claimed by <login>]" (Get-TicketCounterparts).

function Get-DivergenceEndCondition {
    # The end condition the counterparts' upstream state meets, or $null:
    # ourPullRequestMerged, then upstreamVersionMerged, then declined.
    param($Counterparts, $UpstreamItems, [string]$Me)
    $items = @(foreach ($c in @($Counterparts)) {
        $UpstreamItems | Where-Object { $_.number -eq $c.number } | Select-Object -First 1
    })
    $merged = @($items | Where-Object { $_.type -eq 'pr' -and $_.merged })
    $ours = @($merged | Where-Object author -eq $Me)
    if ($ours.Count) { return [pscustomobject]@{ endCondition = 'ourPullRequestMerged'; counterpart = $ours[0] } }
    if ($merged.Count) { return [pscustomobject]@{ endCondition = 'upstreamVersionMerged'; counterpart = $merged[0] } }
    $done = @($items | Where-Object { $_.type -eq 'issue' -and $_.state -eq 'CLOSED' -and $_.stateReason -eq 'COMPLETED' })
    if ($done.Count) { return [pscustomobject]@{ endCondition = 'upstreamVersionMerged'; counterpart = $done[0] } }
    # Declined only once nothing is open upstream: a pull request of ours closed unmerged may
    # have been closed for a new one, and the issue still open says the request stands.
    if (@($items | Where-Object state -eq 'OPEN').Count) { return $null }
    $declined = @($items | Where-Object {
        ($_.type -eq 'issue' -and $_.stateReason -eq 'NOT_PLANNED') -or
        ($_.type -eq 'pr' -and $_.state -eq 'CLOSED' -and -not $_.merged -and $_.author -eq $Me)
    })
    if ($declined.Count) { return [pscustomobject]@{ endCondition = 'declined'; counterpart = $declined[0] } }
    $null
}

function Get-ConvergedTickets {
    # The fork tickets a converge ticket's "Converges: #N, #N" line names.
    param($Ticket)
    $line = [regex]::Match([string]$Ticket.text, '(?m)^Converges:[ \t]*(.+)$')
    if (-not $line.Success) { return }
    foreach ($m in [regex]::Matches($line.Groups[1].Value, '#(\d+)')) { [int]$m.Groups[1].Value }
}

function Add-DivergenceGroup {
    # Adds a ticket to the group under $Key, so tickets that one upstream item or one converge
    # ticket ties together come out as one item.
    param($Groups, [string]$Key, $Ticket, [hashtable]$Facts)
    if (-not $Groups.Contains($Key)) {
        $Groups[$Key] = [pscustomobject]@{
            facts = $Facts; tickets = [Collections.Generic.List[int]]::new(); titles = [Collections.Generic.List[string]]::new()
        }
    }
    $Groups[$Key].tickets.Add([int]$Ticket.number)
    $Groups[$Key].titles.Add([string]$Ticket.title)
}

function Get-DivergencesSection {
    # Kinds: endConditionMet (no converge ticket yet: open one), convergeOpen (a converge ticket
    # is open: report it), converged (the converge ticket closed as done with its commits in main:
    # label the divergence upstream: converged), convergeNotPlanned (closed as not planned),
    # convergeNotInMain (closed as done, none of its commits in main), badUpstreamLine (the line names
    # a number upstream does not have), divergence (no end condition met yet). Tickets labelled
    # upstream: converged or upstream: fork only (a declined divergence the user chose to keep),
    # and the converge tickets themselves, are left out.
    param(
        [Parameter(Mandatory)] $Facts,
        [string[]] $SettledLabels = @('upstream: converged', 'upstream: fork only')
    )
    $tickets = @($Facts.tickets)
    $upstreamItems = @($Facts.divergences.upstreamItems)
    $me = [string]$Facts.divergences.me
    # Counterpart numbers upstream has no issue or pull request for (the fetch found none).
    $missing = @($Facts.divergences.missing | ForEach-Object { [int]$_ })
    $bad = [Collections.Generic.List[object]]::new()

    $converges = @{}
    foreach ($c in $tickets) {
        foreach ($n in (Get-ConvergedTickets $c)) {
            if (-not $converges.ContainsKey($n)) { $converges[$n] = [Collections.Generic.List[object]]::new() }
            $converges[$n].Add($c)
        }
    }

    $groups = [ordered]@{}
    $watched = [Collections.Generic.List[object]]::new()
    foreach ($t in $tickets) {
        if (@($t.labels | Where-Object { $SettledLabels -contains $_ }).Count) { continue }
        if (@(Get-ConvergedTickets $t).Count) { continue }
        $line = Get-TicketCounterparts $t
        $counterparts = @($line.counterparts)
        if (-not $counterparts.Count) { continue }

        # A number upstream does not have: the line is wrong. Reported, and the rest of the line still checked.
        $absent = @($counterparts | Where-Object { $missing -contains [int]$_.number } | ForEach-Object { [int]$_.number })
        if ($absent.Count) {
            $bad.Add((New-DigestItem 'badUpstreamLine' 'act' @{ tickets = @([int]$t.number); titles = @([string]$t.title); line = $line.line; missing = $absent }))
            $counterparts = @($counterparts | Where-Object { $absent -notcontains [int]$_.number })
            if (-not $counterparts.Count) { continue }
        }

        $mine = @(if ($converges.ContainsKey([int]$t.number)) { $converges[[int]$t.number] })
        $open = @($mine | Where-Object state -eq 'OPEN') | Select-Object -First 1
        $closed = @($mine | Where-Object state -ne 'OPEN') | Select-Object -First 1
        if ($open) {
            Add-DivergenceGroup $groups "convergeOpen $($open.number)" $t @{ kind = 'convergeOpen'; urgency = 'report'; converge = $open.number }
            continue
        }
        if ($closed) {
            # Converged only when the converge ticket closed as done and its work is in main: a commit it
            # names is a fork commit on main. Closed as not planned, or done with nothing in main, is reported.
            $kind = if ($closed.stateReason -eq 'NOT_PLANNED') { 'convergeNotPlanned' }
                    elseif ($closed.stateReason -eq 'COMPLETED' -and (Test-TicketWorkInMain $closed $Facts.forkCommits)) { 'converged' }
                    else { 'convergeNotInMain' }
            Add-DivergenceGroup $groups "$kind $($closed.number)" $t @{ kind = $kind; urgency = 'act'; converge = $closed.number }
            continue
        }

        $end = Get-DivergenceEndCondition $counterparts $upstreamItems $me
        if ($end) {
            Add-DivergenceGroup $groups "endConditionMet $($end.counterpart.number)" $t @{
                kind = 'endConditionMet'; urgency = 'act'; endCondition = $end.endCondition; counterpart = $end.counterpart
            }
            continue
        }
        $watched.Add((New-DigestItem 'divergence' 'count' @{
            tickets      = @([int]$t.number)
            titles       = @([string]$t.title)
            counterparts = @(foreach ($c in $counterparts) {
                $u = $upstreamItems | Where-Object number -eq $c.number | Select-Object -First 1
                [pscustomobject]@{ type = $c.type; number = $c.number; state = $u.state }
            })
        }))
    }
    New-DigestSection @(
        foreach ($g in $groups.Values) {
            $facts = @{} + $g.facts
            $kind = $facts.kind; $urgency = $facts.urgency
            $facts.Remove('kind'); $facts.Remove('urgency')
            $facts.tickets = @($g.tickets); $facts.titles = @($g.titles)
            New-DigestItem $kind $urgency $facts
        }
        $bad
        $watched
    )
}