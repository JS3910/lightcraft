#Requires -Modules @{ ModuleName = 'Pester'; ModuleVersion = '5.0' }

BeforeAll {
    . "$PSScriptRoot/../lib/load.ps1"

    function Get-Fixture {
        Get-Content "$PSScriptRoot/fixtures/cleanup/facts.json" -Raw | ConvertFrom-Json -DateKind String
    }
    function Get-Section {
        # The state records sync/2026-12-21 as the sync in progress (facts.sync.running).
        $facts = [pscustomobject]@{
            cleanup = (Get-Fixture)
            sync    = [pscustomobject]@{ running = [pscustomobject]@{ branch = 'sync/2026-12-21' } }
        }
        Get-CleanupSection -Facts $facts -Now ([DateTimeOffset]::Parse('2026-12-21T12:00:00+01:00'))
    }
    function Get-Candidates($Section, $What) {
        @($Section.items | Where-Object { $_.kind -eq 'cleanupCandidate' -and $_.facts.what -eq $What })
    }
}

Describe 'cleanup: worktrees' {
    It 'marks a clean worktree fully in main, with no open pull request, as a clean-up candidate' {
        (Get-Candidates (Get-Section) 'worktree').facts.path | Should -Contain 'C:/work/wt/done-in-main'
    }

    It 'keeps <path> because <reason>' -TestCases @(
        @{ path = 'C:/work/wt/beyond-main'; reason = 'aheadOfMain' }
        @{ path = 'C:/work/wt/half-done'; reason = 'dirty' }
        @{ path = 'C:/work/wt/pr-in-review'; reason = 'openPullRequest' }
        @{ path = 'C:/work/wt/just-cut'; reason = 'recent' }
        @{ path = 'C:/work/wt/building'; reason = 'running' }
        @{ path = 'C:/work/wt/upstream-sync'; reason = 'protected' }
    ) {
        $section = Get-Section

        (Get-Candidates $section 'worktree').facts.path | Should -Not -Contain $path
        $kept = @($section.items | Where-Object { $_.kind -eq 'cleanupKept' -and $_.facts.path -eq $path })
        $kept.facts.reasons | Should -Contain $reason
    }

    It 'treats a checkin- worktree fully in main like any other worktree' {
        (Get-Candidates (Get-Section) 'worktree').facts.path | Should -Contain 'C:/work/wt/checkin-90'
    }

    It 'never lists the main checkout' {
        $section = Get-Section

        @($section.items | Where-Object { $_.facts.path -eq 'C:/repo' }).Count | Should -Be 0
    }

    It 'marks a clean detached worktree whose head is in main as a candidate with no branch' {
        $item = Get-Candidates (Get-Section) 'worktree' | Where-Object { $_.facts.path -eq 'C:/work/wt/old-base' }

        $item | Should -Not -BeNullOrEmpty
        $item.facts.branch | Should -BeNullOrEmpty
    }
}

Describe 'cleanup: loose logs' {
    BeforeAll {
        function Get-Log($Name) {
            Get-Candidates (Get-Section) 'log' | Where-Object { $_.facts.name -eq $Name }
        }
    }

    It 'deletes <name>, a log of a pull request that <how>' -TestCases @(
        @{ name = 'pr-taken-checks.log'; how = 'merged (found by its worktree''s name)' }
        @{ name = 'pr3315.diff'; how = 'closed (found by its number)' }
    ) {
        (Get-Log $name).facts.action | Should -Be 'delete'
    }

    It 'moves <name>, a log of <what>, into the logs folder of the worktree it belongs to' -TestCases @(
        @{ name = 'pr-inreview-fix1-clippy.log'; what = 'an open pull request'; worktree = 'C:/work/wt/pr-in-review' }
        @{ name = 'pr-review-ui1.log'; what = 'an open pull request, named in short'; worktree = 'C:/work/wt/pr-in-review' }
        @{ name = 'beyondmain-look.log'; what = 'a worktree with no pull request'; worktree = 'C:/work/wt/beyond-main' }
    ) {
        $log = Get-Log $name
        $logs = (Get-Fixture).workFolder + '/logs'

        $log.facts.action | Should -Be 'move'
        Split-Path $log.facts.to -Parent | ForEach-Object { $_ -replace '\\', '/' } | Should -Be $logs
        Split-Path $log.facts.to -Leaf | Should -Be (Split-Path $worktree -Leaf)
    }

    It 'moves a log it can tie to nothing (or to an issue, not a pull request) out of the work folder''s root' -TestCases @(
        @{ name = 'stray.log' }
        @{ name = 'timing-5464.log' }
    ) {
        $log = Get-Log $name

        $log.facts.action | Should -Be 'move'
        $log.facts.to | Should -BeLike 'C:/work/logs/*'
    }

    It 'leaves a log written in the last day where it is' {
        Get-Log 'pr-taken-now.log' | Should -BeNullOrEmpty
        $kept = @((Get-Section).items | Where-Object { $_.kind -eq 'cleanupKept' -and $_.facts.name -eq 'pr-taken-now.log' })
        $kept.facts.reasons | Should -Contain 'recent'
    }
}

Describe 'cleanup: branches' {
    It 'marks <branch> as a candidate (<why>)' -TestCases @(
        @{ branch = 'done-in-main'; why = 'its worktree is a candidate' }
        @{ branch = 'old-idea-merged'; why = 'no worktree, fully in main' }
        @{ branch = 'sync/2026-12-20'; why = 'a sync branch fully in main that no sync in progress holds' }
    ) {
        (Get-Candidates (Get-Section) 'branch').facts.name | Should -Contain $branch
    }

    It 'keeps <branch> (<why>)' -TestCases @(
        @{ branch = 'old-idea-open'; why = 'commits beyond main' }
        @{ branch = 'half-done'; why = 'its worktree stays' }
        @{ branch = 'pr/in-review'; why = 'an open pull request' }
        @{ branch = 'agent-local'; why = 'the fork''s agent files' }
        @{ branch = 'main'; why = 'main itself' }
        @{ branch = 'sync/2026-12-21'; why = 'the sync the state records as in progress' }
    ) {
        (Get-Candidates (Get-Section) 'branch').facts.name | Should -Not -Contain $branch
    }

    It 'lists a worktree before the branch it holds, so the worktree goes first' {
        $items = @((Get-Section).items)
        $worktree = [array]::FindIndex($items, [Predicate[object]] { param($i) $i.facts.what -eq 'worktree' -and $i.facts.branch -eq 'done-in-main' })
        $branch = [array]::FindIndex($items, [Predicate[object]] { param($i) $i.facts.what -eq 'branch' -and $i.facts.name -eq 'done-in-main' })

        $worktree | Should -BeLessThan $branch
        $items[$branch].facts.afterWorktree | Should -Be 'C:/work/wt/done-in-main'
    }
}
