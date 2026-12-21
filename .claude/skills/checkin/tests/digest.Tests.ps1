#Requires -Modules @{ ModuleName = 'Pester'; ModuleVersion = '5.0' }

BeforeAll {
    . "$PSScriptRoot/../lib/load.ps1"

    function New-Facts([object[]]$Commits) {
        [pscustomobject]@{
            forkCommits          = $Commits
            tickets              = @()
            branches             = @()
            detachedWorktrees    = @()
            upstreamPullRequests = @()
        }
    }
    function New-Commit($Hash, $Committed) {
        [pscustomobject]@{ hash = $Hash; committed = $Committed; subject = "commit $Hash" }
    }
    $now = [DateTimeOffset]::Parse('2026-12-21T12:00:00+01:00')
}

Describe 'the span since the last check-in' {
    It 'starts the first run at the ticket back-fill and looks back a week upstream' {
        $facts = New-Facts @(
            (New-Commit 'aaaaaaa1' '2026-12-18T23:00:00+01:00'),
            (New-Commit 'bbbbbbb2' '2026-12-19T09:00:00+01:00'))

        $digest = New-CheckinDigest -Facts $facts -State $null -Now $now

        $digest.firstRun | Should -BeTrue
        $hashes = $digest.sections.tracking.items.facts.hash
        $hashes | Should -Contain 'bbbbbbb2'
        $hashes | Should -Not -Contain 'aaaaaaa1'
        ([DateTimeOffset]::Parse($digest.upstreamSince)) | Should -BeLessThan $now.AddDays(-6)
    }

    It 'covers everything since the last check-in, however long ago it was' {
        $state = [pscustomobject]@{ lastCheckin = '2027-01-02T08:00:00+01:00'; sync = $null }
        $later = [DateTimeOffset]::Parse('2027-03-01T12:00:00+01:00')
        $facts = New-Facts @(
            (New-Commit 'ccccccc1' '2027-01-01T08:00:00+01:00'),
            (New-Commit 'ddddddd2' '2027-01-03T08:00:00+01:00'),
            (New-Commit 'eeeeeee3' '2027-02-28T08:00:00+01:00'))

        $digest = New-CheckinDigest -Facts $facts -State $state -Now $later

        $digest.firstRun | Should -BeFalse
        $hashes = $digest.sections.tracking.items.facts.hash
        $hashes | Should -Contain 'ddddddd2'
        $hashes | Should -Contain 'eeeeeee3'
        $hashes | Should -Not -Contain 'ccccccc1'
        $digest.upstreamSince | Should -Be $digest.since
    }
}
