#Requires -Modules @{ ModuleName = 'Pester'; ModuleVersion = '5.0' }

BeforeAll {
    . "$PSScriptRoot/../lib/load.ps1"

    function Get-Fixture {
        Get-Content "$PSScriptRoot/fixtures/divergences/divergences.json" -Raw | ConvertFrom-Json -DateKind String
    }
    function Get-Items($Section, $Kind) {
        @($Section.items | Where-Object kind -eq $Kind)
    }
    function Get-ItemFor($Section, $Kind, [int]$Ticket) {
        Get-Items $Section $Kind | Where-Object { @($_.facts.tickets) -contains $Ticket }
    }
}

Describe 'divergences: end conditions' {
    It 'meets the end condition of a divergence whose counterpart pull request of ours merged' {
        $section = Get-DivergencesSection -Facts (Get-Fixture)

        $item = Get-ItemFor $section 'endConditionMet' 2
        $item.facts.endCondition | Should -Be 'ourPullRequestMerged'
        $item.facts.counterpart.number | Should -Be 6067
    }

    It 'meets the end condition of divergences whose counterpart is someone else''s merged pull request, in one item' {
        $section = Get-DivergencesSection -Facts (Get-Fixture)

        $item = @(Get-ItemFor $section 'endConditionMet' 13)
        $item.Count | Should -Be 1
        $item[0].facts.endCondition | Should -Be 'upstreamVersionMerged'
        $item[0].facts.tickets | Should -Contain 14
    }

    It 'counts an upstream issue closed as done, with no pull request of ours merged, as upstream''s version merged' {
        $section = Get-DivergencesSection -Facts (Get-Fixture)

        (Get-ItemFor $section 'endConditionMet' 5).facts.endCondition | Should -Be 'upstreamVersionMerged'
    }

    It 'meets the end condition of a divergence upstream declined' {
        $section = Get-DivergencesSection -Facts (Get-Fixture)

        (Get-ItemFor $section 'endConditionMet' 9).facts.endCondition | Should -Be 'declined'
    }

    It 'meets no end condition for ticket <ticket> while <why>' -TestCases @(
        @{ ticket = 11; why = 'its counterparts are open' }
        @{ ticket = 23; why = 'our pull request closed but its issue is still open' }
    ) {
        $section = Get-DivergencesSection -Facts (Get-Fixture)

        Get-ItemFor $section 'endConditionMet' $ticket | Should -BeNullOrEmpty
        Get-ItemFor $section 'divergence' $ticket | Should -Not -BeNullOrEmpty
    }
}

Describe 'divergences: an upstream-counterpart line that names nothing' {
    It 'reports the ticket and the number upstream does not have, and still checks the rest of its line' {
        $section = Get-DivergencesSection -Facts (Get-Fixture)

        $bad = @(Get-ItemFor $section 'badUpstreamLine' 26)
        $bad.Count | Should -Be 1
        $bad[0].facts.missing | Should -Be @(99999)
        $bad[0].facts.line | Should -BeLike 'Upstream:*99999*'
        Get-ItemFor $section 'divergence' 26 | Should -Not -BeNullOrEmpty
    }

    It 'reports no bad line for a ticket whose counterparts all exist' {
        $section = Get-DivergencesSection -Facts (Get-Fixture)

        @(Get-Items $section 'badUpstreamLine' | Where-Object { @($_.facts.tickets) -contains 2 }) | Should -BeNullOrEmpty
    }
}

Describe 'divergences: converge tickets' {
    It 'reports a met end condition that an open converge ticket covers, and asks for no new one' {
        $section = Get-DivergencesSection -Facts (Get-Fixture)

        Get-ItemFor $section 'endConditionMet' 18 | Should -BeNullOrEmpty
        (Get-ItemFor $section 'convergeOpen' 18).facts.converge | Should -Be 90
    }

    It 'asks for upstream: converged on a divergence whose converge ticket closed as done with its commits in main' {
        $section = Get-DivergencesSection -Facts (Get-Fixture)

        Get-ItemFor $section 'endConditionMet' 20 | Should -BeNullOrEmpty
        (Get-ItemFor $section 'converged' 20).facts.converge | Should -Be 91
    }

    It 'does not take a converge ticket closed as not planned for converged' {
        $section = Get-DivergencesSection -Facts (Get-Fixture)

        Get-ItemFor $section 'converged' 24 | Should -BeNullOrEmpty
        (Get-ItemFor $section 'convergeNotPlanned' 24).facts.converge | Should -Be 92
    }

    It 'does not take a converge ticket closed as done for converged while none of its commits is in main' {
        $section = Get-DivergencesSection -Facts (Get-Fixture)

        Get-ItemFor $section 'converged' 25 | Should -BeNullOrEmpty
        (Get-ItemFor $section 'convergeNotInMain' 25).facts.converge | Should -Be 93
    }

    It 'leaves out a divergence already labelled upstream: converged' {
        $section = Get-DivergencesSection -Facts (Get-Fixture)

        @($section.items | Where-Object { @($_.facts.tickets) -contains 21 }) | Should -BeNullOrEmpty
    }

    It 'leaves out a declined divergence the user chose to keep as the fork''s own (upstream: fork only)' {
        $section = Get-DivergencesSection -Facts (Get-Fixture)

        @($section.items | Where-Object { @($_.facts.tickets) -contains 50 }) | Should -BeNullOrEmpty
    }

    It 'does not take a converge ticket for a divergence of its own' {
        $section = Get-DivergencesSection -Facts (Get-Fixture)

        @($section.items | Where-Object { @($_.facts.tickets) -contains 90 -or @($_.facts.tickets) -contains 91 }) | Should -BeNullOrEmpty
    }
}
