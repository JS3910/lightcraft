#Requires -Modules @{ ModuleName = 'Pester'; ModuleVersion = '5.0' }

BeforeAll {
    . "$PSScriptRoot/../lib/load.ps1"

    function Get-Fixture {
        Get-Content "$PSScriptRoot/fixtures/pullRequests/facts.json" -Raw | ConvertFrom-Json -DateKind String
    }
    function Get-Section {
        Get-PullRequestSection -Facts ([pscustomobject]@{ pullRequests = (Get-Fixture) }) -Since $since
    }
    function Get-PullRequest($Section, [int]$Number) {
        @($Section.items | Where-Object { $_.kind -eq 'openPullRequest' -and $_.facts.number -eq $Number })[0]
    }
    $since = [DateTimeOffset]::Parse('2026-12-19T00:00:00+01:00')
}

Describe 'pullRequests: CI' {
    It 'tells a run waiting for a maintainer''s approval apart from one that passed' {
        $section = Get-Section

        (Get-PullRequest $section 6060).facts.ci | Should -Be 'awaitingApproval'
        (Get-PullRequest $section 6067).facts.ci | Should -Be 'passed'
    }

    It 'reports failing checks by name and still-running ones as pending' {
        $section = Get-Section

        $failing = Get-PullRequest $section 6070
        $failing.facts.ci | Should -Be 'failing'
        $failing.facts.failingChecks | Should -Contain 'gate / test 2/4'
        $failing.facts.failingChecks | Should -Not -Contain 'gate / lint'
        (Get-PullRequest $section 6174).facts.ci | Should -Be 'pending'
    }

    It 'sorts a pull request with failing checks and change requests above one that waits on nobody' {
        $section = Get-Section

        (Get-PullRequest $section 6070).urgency | Should -BeGreaterThan (Get-PullRequest $section 6067).urgency
        (Get-PullRequest $section 6070).urgency | Should -BeGreaterThan (Get-PullRequest $section 6060).urgency
        $section.items[0].facts.number | Should -Be 6070
    }
}

Describe 'pullRequests: reviews' {
    It 'lists unresolved review threads from people and from bots, and leaves resolved ones out' {
        $section = Get-Section

        $threads = (Get-PullRequest $section 6070).facts.unresolvedThreads
        $threads.url | Should -Contain 'https://example.invalid/r/2'
        ($threads | Where-Object url -eq 'https://example.invalid/r/3').bot | Should -BeTrue
        $threads.url | Should -Not -Contain 'https://example.invalid/r/4'
        (Get-PullRequest $section 6067).facts.unresolvedThreads.Count | Should -Be 0
    }

    It 'carries the review decision' {
        $section = Get-Section

        (Get-PullRequest $section 6070).facts.reviewDecision | Should -Be 'CHANGES_REQUESTED'
    }
}

Describe 'pullRequests: conflicts, drafts and the merge bot' {
    It 'flags a pull request that conflicts with upstream''s main, and no other' {
        $section = Get-Section

        (Get-PullRequest $section 6095).facts.conflicting | Should -BeTrue
        (Get-PullRequest $section 6067).facts.conflicting | Should -BeFalse
    }

    It 'flags a draft whose base pull request merged as able to leave draft, and not one whose base is open' {
        $section = Get-Section

        $merged = Get-PullRequest $section 6097
        $merged.facts.canLeaveDraft | Should -BeTrue
        $merged.facts.bases | Should -Contain 6090
        (Get-PullRequest $section 6098).facts.canLeaveDraft | Should -BeFalse
        $merged.urgency | Should -BeGreaterThan (Get-PullRequest $section 6098).urgency
    }

    It 'marks a pull request handed to the merge bot <how> as not to be pushed to' -TestCases @(
        @{ number = 6174; how = 'by its approval reply' }
        @{ number = 6251; how = 'in an open integration batch' }
    ) {
        $section = Get-Section

        (Get-PullRequest $section $number).facts.handedToMergeBot | Should -BeTrue
    }

    It 'does not mark a pull request the merge bot has not taken' {
        $section = Get-Section

        (Get-PullRequest $section 6067).facts.handedToMergeBot | Should -BeFalse
    }
}

Describe 'pullRequests: merged and closed since the last check-in' {
    It 'reports one that merged in the span as merged and one closed unmerged as closed' {
        $section = Get-Section

        (@($section.items | Where-Object kind -eq 'mergedPullRequest')).facts.number | Should -Contain 6061
        (@($section.items | Where-Object kind -eq 'closedPullRequest')).facts.number | Should -Contain 6062
        (@($section.items | Where-Object kind -eq 'mergedPullRequest')).facts.number | Should -Not -Contain 6062
    }

    It 'leaves out one that merged before the span' {
        $section = Get-Section

        $section.items.facts.number | Should -Not -Contain 5900
    }
}

Describe 'pullRequests: in the digest' {
    It 'is a section of the digest, covering upstream activity since upstreamSince' {
        $facts = [pscustomobject]@{
            forkCommits = @(); tickets = @(); branches = @(); detachedWorktrees = @(); upstreamPullRequests = @()
            pullRequests = Get-Fixture
        }
        $now = [DateTimeOffset]::Parse('2026-12-21T12:00:00+01:00')

        $digest = New-CheckinDigest -Facts $facts -State $null -Now $now

        $digest.sections.pullRequests.items.facts.number | Should -Contain 6061
        $digest.sections.pullRequests.items.facts.number | Should -Not -Contain 5900
    }
}
