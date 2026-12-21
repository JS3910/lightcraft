#Requires -Modules @{ ModuleName = 'Pester'; ModuleVersion = '5.0' }

BeforeAll {
    . "$PSScriptRoot/../lib/load.ps1"

    function Get-Fixture {
        Get-Content "$PSScriptRoot/fixtures/contribute/facts.json" -Raw | ConvertFrom-Json -DateKind String
    }
    function Get-Items($Section, $Kind) {
        @($Section.items | Where-Object kind -eq $Kind)
    }
    function Get-Numbers($Section) {
        @($Section.items | ForEach-Object { $_.facts.number })
    }
}

Describe 'contribute: ready to contribute' {
    It 'lists a closed candidate ticket as ready to contribute' {
        $section = Get-ContributeSection -Facts (Get-Fixture)

        (Get-Items $section 'readyToContribute').facts.number | Should -Contain 57
    }

    It 'leaves out an open candidate ticket: its work is not finished' {
        $section = Get-ContributeSection -Facts (Get-Fixture)

        Get-Numbers $section | Should -Not -Contain 70
    }

    It 'never lists a fork-only ticket, even one that also carries the candidate label' {
        $section = Get-ContributeSection -Facts (Get-Fixture)

        Get-Numbers $section | Should -Not -Contain 82
        Get-Numbers $section | Should -Not -Contain 77
    }
}

Describe 'contribute: possibly superseded' {
    It 'flags a candidate whose keywords an upstream item''s title shares as possibly superseded, with what was found' {
        $section = Get-ContributeSection -Facts (Get-Fixture)

        $item = Get-Items $section 'possiblySuperseded' | Where-Object { $_.facts.number -eq 28 }
        $item.facts.matches.number | Should -Contain 6201
        (Get-Items $section 'readyToContribute').facts.number | Should -Not -Contain 28
    }

    It 'puts a possibly superseded ticket before those that are only ready' {
        $section = Get-ContributeSection -Facts (Get-Fixture)

        $kinds = @($section.items.kind)
        $kinds | Should -Contain 'readyToContribute'
        $kinds.IndexOf('possiblySuperseded') | Should -BeGreaterOrEqual 0
        $kinds.IndexOf('possiblySuperseded') | Should -BeLessThan $kinds.IndexOf('readyToContribute')
    }

    It 'does not take an upstream item that shares only a word or two for a duplicate' {
        $section = Get-ContributeSection -Facts (Get-Fixture)

        (Get-Items $section 'readyToContribute').facts.number | Should -Contain 57
    }

    It 'does not take an upstream item for a duplicate when the words it shares are ones many upstream titles use' {
        $section = Get-ContributeSection -Facts (Get-Fixture)

        (Get-Items $section 'readyToContribute').facts.number | Should -Contain 64
    }

    It 'does not take our own upstream pull request for a duplicate' {
        $section = Get-ContributeSection -Facts (Get-Fixture)

        (Get-Items $section 'readyToContribute').facts.number | Should -Contain 66
    }

    It 'says which match the ticket itself names as its upstream counterpart' {
        $section = Get-ContributeSection -Facts (Get-Fixture)

        $item = Get-Items $section 'possiblySuperseded' | Where-Object { $_.facts.number -eq 28 }
        ($item.facts.matches | Where-Object number -eq 2496).namedByTicket | Should -BeTrue
        ($item.facts.matches | Where-Object number -eq 6201).namedByTicket | Should -BeFalse
    }

    It 'lists a candidate as ready, marked not searched, when no upstream items were fetched' {
        $facts = Get-Fixture
        $facts.PSObject.Properties.Remove('contribute')

        $section = Get-ContributeSection -Facts $facts

        $item = Get-Items $section 'readyToContribute' | Where-Object { $_.facts.number -eq 28 }
        $item.facts.searched | Should -Be $false
    }
}

Describe 'contribute: the user''s decision' {
    It 'lists an unsure ticket apart, not as ready to contribute' {
        $section = Get-ContributeSection -Facts (Get-Fixture)

        (Get-Items $section 'unsureTicket').facts.number | Should -Contain 58
        (Get-Items $section 'readyToContribute').facts.number | Should -Not -Contain 58
    }
}
