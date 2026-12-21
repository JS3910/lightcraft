#Requires -Modules @{ ModuleName = 'Pester'; ModuleVersion = '5.0' }

BeforeAll {
    . "$PSScriptRoot/../lib/tickets.ps1"
    . "$PSScriptRoot/../lib/tracking.ps1"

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
