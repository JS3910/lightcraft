#Requires -Modules @{ ModuleName = 'Pester'; ModuleVersion = '5.0' }

BeforeAll {
    . "$PSScriptRoot/../lib/load.ps1"

    function Get-Fixture {
        Get-Content "$PSScriptRoot/fixtures/claims/claims.json" -Raw | ConvertFrom-Json -DateKind String
    }
    function Get-Section {
        param([DateTimeOffset]$At = $now)
        Get-ClaimsSection -Facts (Get-Fixture) -Now $At
    }
    function Get-Ours($Section, [int]$Issue) {
        @($Section.items | Where-Object { $_.kind -in 'claim', 'atRiskClaim', 'lapsedClaim' -and $_.facts.issue -eq $Issue })
    }
    $now = [DateTimeOffset]::Parse('2026-12-21T12:00:00+01:00')
}

Describe 'claims: ours' {
    It 'reports a claim of ours from three hours ago as a live claim' {
        $item = Get-Ours (Get-Section) 100

        $item.kind | Should -Be 'claim'
    }

    It 'reports a claim of ours with no progress for twenty hours as an at-risk claim, before it lapses' {
        $item = Get-Ours (Get-Section) 101

        $item.kind | Should -Be 'atRiskClaim'
        ([DateTimeOffset]::Parse($item.facts.lapsesAt)) | Should -BeGreaterThan $now
    }

    It 'reports a claim of ours with no progress for two days as a lapsed claim' {
        $item = Get-Ours (Get-Section) 102

        $item.kind | Should -Be 'lapsedClaim'
        ([DateTimeOffset]::Parse($item.facts.lapsesAt)) | Should -BeLessThan $now
    }

    It 'renews a claim of ours by <what>' -TestCases @(
        @{ issue = 103; what = 'an open draft pull request that fixes the issue' }
        @{ issue = 104; what = 'a commit pushed to a pull request that is part of the issue' }
        @{ issue = 105; what = 'an update comment' }
    ) {
        $item = Get-Ours (Get-Section) $issue

        $item.kind | Should -Be 'claim'
    }

    It 'does not count a pull request that names the number of another repository''s issue' {
        (Get-Ours (Get-Section) 101).kind | Should -Be 'atRiskClaim'
    }

    It 'takes <what> for no claim' -TestCases @(
        @{ issue = 106; what = 'a comment of ours that does not claim' }
        @{ issue = 107; what = 'a claim on a closed issue' }
    ) {
        @(Get-Ours (Get-Section) $issue).Count | Should -Be 0
    }

    It 'sorts at-risk and lapsed claims of ours above the other claims and above tracking items' {
        $section = Get-Section
        $tracking = [pscustomobject]@{
            forkCommits = @([pscustomobject]@{ hash = 'abcdef1234567'; committed = '2026-12-20T10:00:00+01:00'; subject = 'x' })
            tickets = @(); branches = @(); detachedWorktrees = @(); upstreamPullRequests = @()
        }
        $trackingTop = (Get-TrackingSection -Facts $tracking -Since $now.AddDays(-3)).items[0].urgency

        $urgent = @($section.items | Where-Object kind -in 'atRiskClaim', 'lapsedClaim')
        $others = @($section.items | Where-Object kind -notin 'atRiskClaim', 'lapsedClaim')
        $urgent.Count | Should -BeGreaterThan 0
        foreach ($u in $urgent) {
            $u.urgency | Should -BeGreaterThan $trackingTop
            foreach ($o in $others) { $u.urgency | Should -BeGreaterThan $o.urgency }
        }
        $section.items[0].kind | Should -BeIn 'atRiskClaim', 'lapsedClaim'
    }
}

Describe 'claims: claimed elsewhere' {
    BeforeAll {
        function Get-Elsewhere($Section, [int]$Ticket) {
            @($Section.items | Where-Object { $_.kind -eq 'claimedElsewhere' -and $_.facts.tickets -contains $Ticket })
        }
    }

    It 'reports a counterpart upstream does not have as not found, with nothing to draft' {
        $item = Get-Elsewhere (Get-Section) 34

        $item.facts.status | Should -Be 'notFound'
        $item.facts.nextStep | Should -Be 'none'
    }

    It 'reports a comment claim from three hours ago as live, with nothing to do' {
        $item = Get-Elsewhere (Get-Section) 20

        $item.facts.claimant | Should -Be 'alice'
        $item.facts.status | Should -Be 'live'
        $item.facts.nextStep | Should -Be 'none'
    }

    It 'reports a comment-only claim with no progress after 24 hours as lapsed, open to take over' {
        $item = Get-Elsewhere (Get-Section) 21

        $item.facts.status | Should -Be 'lapsed'
        $item.facts.nextStep | Should -Be 'takeOver'
        $item.facts.issue | Should -Be 201
    }

    It 'renews a claim elsewhere by <what>' -TestCases @(
        @{ ticket = 26; what = 'an update comment' }
        @{ ticket = 29; what = 'a draft pull request' }
        @{ ticket = 31; what = 'a pushed commit' }
    ) {
        (Get-Elsewhere (Get-Section) $ticket).facts.status | Should -Be 'live'
    }

    It 'reports a claim backed by an open pull request as live until its author is asked' {
        $item = Get-Elsewhere (Get-Section) 22

        $item.facts.status | Should -Be 'openPullRequest'
        $item.facts.pullRequest | Should -Be 400
        $item.facts.nextStep | Should -Be 'ask'
    }

    It 'waits until 24 hours after the question to an author who has not answered yet' {
        $item = Get-Elsewhere (Get-Section) 25

        $item.facts.nextStep | Should -Be 'wait'
        ([DateTimeOffset]::Parse($item.facts.waitEndsAt)) | Should -BeGreaterThan $now
    }

    It 'opens a claim with a pull request to take over once its author has left the question unanswered for 24 hours' {
        $item = Get-Elsewhere (Get-Section) 23

        $item.facts.nextStep | Should -Be 'takeOver'
        ([DateTimeOffset]::Parse($item.facts.waitEndsAt)) | Should -BeLessThan $now
    }

    It 'reports one item for an upstream counterpart that two fork tickets name' {
        $items = @(Get-Elsewhere (Get-Section) 23)

        $items.Count | Should -Be 1
        $items[0].facts.tickets | Should -Contain 24
    }

    It 'reports a merged pull request as an ended claim, with nothing to do here' {
        $item = Get-Elsewhere (Get-Section) 27

        $item.facts.status | Should -Be 'ended'
        $item.facts.nextStep | Should -Be 'none'
    }

    It 'leaves out <what>' -TestCases @(
        @{ ticket = 28; what = 'a ticket whose upstream-counterpart line names no claimant' }
        @{ ticket = 30; what = 'a converged ticket' }
        @{ ticket = 32; what = 'a ticket whose claimant is named below its first line' }
    ) {
        @(Get-Elsewhere (Get-Section) $ticket).Count | Should -Be 0
    }

    It 'asks nothing of a claimant whose work the fork has already judged to supersede its own' {
        $item = Get-Elsewhere (Get-Section) 33

        $item.facts.status | Should -Be 'openPullRequest'
        $item.facts.nextStep | Should -Be 'none'
    }

    It 'sorts a claim elsewhere that needs a step above one that needs none' {
        $section = Get-Section

        (Get-Elsewhere $section 21).urgency | Should -BeGreaterThan (Get-Elsewhere $section 20).urgency
    }
}
