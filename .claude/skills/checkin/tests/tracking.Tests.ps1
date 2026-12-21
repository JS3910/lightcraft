#Requires -Modules @{ ModuleName = 'Pester'; ModuleVersion = '5.0' }

BeforeAll {
    . "$PSScriptRoot/../lib/load.ps1"

    function Get-Fixture {
        Get-Content "$PSScriptRoot/fixtures/tracking.json" -Raw | ConvertFrom-Json -DateKind String
    }
    function Get-Items($Section, $Kind) {
        @($Section.items | Where-Object kind -eq $Kind)
    }
    $since = [DateTimeOffset]::Parse('2026-12-19T00:00:00+01:00')
}

Describe 'tracking: commits on main' {
    It 'reports a commit in the span that no fork ticket names as an untracked commit' {
        $section = Get-TrackingSection -Facts (Get-Fixture) -Since $since

        (Get-Items $section 'untrackedCommit').facts.hash | Should -Contain 'aaaa111100000000000000000000000000000001'
    }

    It 'leaves out a commit that a fork ticket names by a short hash' {
        $section = Get-TrackingSection -Facts (Get-Fixture) -Since $since

        (Get-Items $section 'untrackedCommit').facts.hash | Should -Not -Contain 'bbbb222200000000000000000000000000000002'
    }
}

Describe 'tracking: branches and worktrees' {
    It 'leaves out a sync branch, whose merge of upstream is no work of ours' {
        $facts = Get-Fixture
        $facts.branches += [pscustomobject]@{ name = 'sync/2026-12-21'; tip = 'ffff000000000000000000000000000000000009'; worktree = 'C:/work/wt/upstream-sync'; dirty = $false; pushed = $true; commits = @([pscustomobject]@{ hash = 'ffff000000000000000000000000000000000009'; subject = 'Merge upstream ffff00000 into main' }) }

        (Get-Items (Get-TrackingSection -Facts $facts -Since $since) 'untrackedBranch').facts.name | Should -Not -Contain 'sync/2026-12-21'
    }

    It 'reports a branch with work outside main that no fork ticket names as an untracked branch' {
        $section = Get-TrackingSection -Facts (Get-Fixture) -Since $since

        (Get-Items $section 'untrackedBranch').facts.name | Should -Contain 'loose-idea'
    }

    It 'leaves out <branch>, which a fork ticket names <how>' -TestCases @(
        @{ branch = 'stacks-first-32'; how = 'by the ticket number at the end of its name' }
        @{ branch = 'sidecar-search'; how = 'by its name' }
        @{ branch = 'pr/people-sort'; how = 'as the head of an upstream pull request' }
        @{ branch = 'contrib/01-copy'; how = 'through a commit on main with the same subject' }
    ) {
        $section = Get-TrackingSection -Facts (Get-Fixture) -Since $since

        (Get-Items $section 'untrackedBranch').facts.name | Should -Not -Contain $branch
    }

    It 'reports open fork ticket <ticket> as <progress> (<why>)' -TestCases @(
        @{ ticket = 32; progress = 'inProgress'; why = 'its worktree has uncommitted changes' }
        @{ ticket = 40; progress = 'finishedNotInMain'; why = 'its branch holds commits outside main and no worktree is busy' }
        @{ ticket = 70; progress = 'notStarted'; why = 'no branch or worktree carries it' }
    ) {
        $section = Get-TrackingSection -Facts (Get-Fixture) -Since $since

        $item = Get-Items $section 'forkTicket' | Where-Object { $_.facts.number -eq $ticket }
        $item.facts.progress | Should -Be $progress
    }

    It 'lists no branches for a ticket that no branch carries' {
        $section = Get-TrackingSection -Facts (Get-Fixture) -Since $since

        $item = Get-Items $section 'forkTicket' | Where-Object { $_.facts.number -eq 70 }
        @($item.facts.branches | Where-Object { $true }).Count | Should -Be 0
        ($item.facts | ConvertTo-Json -Compress) | Should -Match '"branches":\[\]'
    }

    It 'does not count an upstream pull request''s branch as work in progress on a ticket that only names the pull request' {
        $section = Get-TrackingSection -Facts (Get-Fixture) -Since $since

        $item = Get-Items $section 'forkTicket' | Where-Object { $_.facts.number -eq 85 }
        $item.facts.branches | Should -Not -Contain 'pr/people-sort'
    }

    It 'leaves closed fork tickets out of the progress list' {
        $section = Get-TrackingSection -Facts (Get-Fixture) -Since $since

        (Get-Items $section 'forkTicket').facts.number | Should -Not -Contain 10
    }

    It 'reports a detached worktree with work outside main as an untracked worktree, and one without as nothing' {
        $section = Get-TrackingSection -Facts (Get-Fixture) -Since $since

        $paths = (Get-Items $section 'untrackedWorktree').facts.path
        $paths | Should -Contain 'C:/wt/try-something'
        $paths | Should -Not -Contain 'C:/wt/upstream-base'
    }

    It 'leaves out the fork''s own agent-local branch' {
        $section = Get-TrackingSection -Facts (Get-Fixture) -Since $since

        (Get-Items $section 'untrackedBranch').facts.name | Should -Not -Contain 'agent-local'
    }
}
