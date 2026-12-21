#Requires -Modules @{ ModuleName = 'Pester'; ModuleVersion = '5.0' }

BeforeAll {
    . "$PSScriptRoot/../lib/load.ps1"

    function Get-Fixture {
        Get-Content "$PSScriptRoot/fixtures/activity/activity.json" -Raw | ConvertFrom-Json -DateKind String
    }
    function Get-Section {
        Get-ActivitySection -Facts (Get-Fixture) -Since ([DateTimeOffset]::Parse('2026-12-14T12:00:00+01:00'))
    }
    function Get-Item($Section, $Kind, $Number) {
        @($Section.items | Where-Object { $_.kind -eq $Kind -and $_.facts.number -eq $Number })
    }
}

Describe 'the upstream-counterpart line' {
    It 'names every upstream counterpart of a ticket, and who else claimed it' {
        $ticket = [pscustomobject]@{ number = 31; text = "Upstream: issue 6052, PR 2305, claimed by danielspruce`n`nMore text names PR 9999." }

        $line = Get-TicketCounterparts $ticket

        @($line.counterparts | ForEach-Object { "$($_.kind) $($_.number)" }) | Should -Be @('issue 6052', 'pr 2305')
        $line.claimedBy | Should -Be @('danielspruce')
    }

    It 'finds nothing in a ticket without the line' {
        $ticket = [pscustomobject]@{ number = 62; text = "**Upstream:** Proposed: upstream issue 2496, PR 6174." }

        @((Get-TicketCounterparts $ticket).counterparts).Count | Should -Be 0
    }
}

Describe 'activity on upstream items we opened, commented on or claimed' {
    It 'takes no bot comment and none of our own as activity' {
        $section = Get-Section

        Get-Item $section 'followedActivity' 6251 | Should -BeNullOrEmpty
    }

    It 'reports a comment by someone else in the span as needing a reply, and leaves older ones out' {
        $item = Get-Item (Get-Section) 'followedActivity' 6047

        $item.facts.needsReply | Should -BeTrue
        $item.facts.events.actor | Should -Contain 'tabasko78'
        $item.facts.events.actor | Should -Not -Contain 'lostwald'
    }

    It 'reports a new pull request by someone else on an issue we follow, and its labels' {
        $item = Get-Item (Get-Section) 'followedActivity' 6050

        $item.facts.newPullRequests.number | Should -Contain 6300
        $item.facts.events.label | Should -Contain 'needs-design'
    }

    It 'reports a merge of our pull request, even by a bot, below the items that need a reply' {
        $section = Get-Section
        $merged = Get-Item $section 'followedActivity' 6060
        $reply = Get-Item $section 'followedActivity' 6047

        $merged.facts.events.type | Should -Contain 'merged'
        $merged.urgency | Should -BeLessThan $reply.urgency
    }
}

Describe 'a chance to contribute' {
    It 'reports a new upstream issue that asks for what a closed fork ticket built' {
        $item = Get-Item (Get-Section) 'chanceToContribute' 6435

        $item.facts.tickets.number | Should -Contain 66
    }

    It 'does not offer a fork-only ticket''s work' {
        $facts = Get-Fixture
        $facts.activity.upstreamItems += [pscustomobject]@{ number = 6600; isPullRequest = $false; state = 'OPEN'
            title = 'Generated pictures: read the model, refiner and LoRAs as keywords'; createdAt = '2026-12-20T16:00:00Z'
            author = 'someone'; authorIsBot = $false; files = @() }

        $section = Get-ActivitySection -Facts $facts -Since ([DateTimeOffset]::Parse('2026-12-14T12:00:00+01:00'))

        @($section.items | Where-Object { $_.kind -eq 'chanceToContribute' -and $_.facts.number -eq 6600 }) | Should -BeNullOrEmpty
    }
}

Describe 'upstream activity that touches our work' {
    It 'reports an item whose title has the feature code of an open pull request of ours' {
        $item = Get-Item (Get-Section) 'relevantActivity' 6400

        $item.facts.matchedBy.by | Should -Contain 'featureCode'
        ($item.facts.matchedBy | Where-Object by -eq 'featureCode').ours | Should -Contain 'upstream PR 6174'
    }

    It 'reports a pull request that changes a file a divergence commit changes' {
        $item = Get-Item (Get-Section) 'relevantActivity' 6401

        $files = $item.facts.matchedBy | Where-Object by -eq 'files'
        $files.files | Should -Contain 'crates/engine/src/person_suggestions.rs'
        $files.ours | Should -Contain 'fork ticket 85'
    }

    It 'reports a pull request that changes a file an open branch changes' {
        $item = Get-Item (Get-Section) 'relevantActivity' 6437

        ($item.facts.matchedBy | Where-Object by -eq 'files').ours | Should -Contain 'branch sidecar-search'
    }

    It 'reports activity on the upstream counterpart of an open fork ticket' {
        $item = Get-Item (Get-Section) 'relevantActivity' 6500

        ($item.facts.matchedBy | Where-Object by -eq 'counterpart').tickets | Should -Contain 70
    }

    It 'reports an item we take part in only once, as followed activity' {
        $section = Get-Section

        Get-Item $section 'relevantActivity' 6300 | Should -BeNullOrEmpty
        Get-Item $section 'relevantActivity' 6060 | Should -BeNullOrEmpty
    }

    It 'takes no overlap from a hub file that many upstream pull requests change' {
        $facts = Get-Fixture
        foreach ($n in 7001..7010) {
            $facts.activity.upstreamItems += [pscustomobject]@{ number = $n; isPullRequest = $true; state = 'OPEN'
                title = "Change $n"; createdAt = '2026-12-20T16:00:00Z'; author = "person$n"; authorIsBot = $false
                files = @('crates/engine/src/person_suggestions.rs') }
        }

        $section = Get-ActivitySection -Facts $facts -Since ([DateTimeOffset]::Parse('2026-12-14T12:00:00+01:00'))

        @($section.items | Where-Object { $_.kind -eq 'relevantActivity' -and $_.facts.number -eq 7001 }) | Should -BeNullOrEmpty
    }

    It 'takes no overlap from a hub file that many of our own branches change' {
        $facts = Get-Fixture
        foreach ($n in 1..8) {
            $facts.activity.branchFiles += [pscustomobject]@{ name = "contrib/$n"; subjects = @("change $n"); files = @('crates/catalog/src/sidecar.rs') }
        }

        $section = Get-ActivitySection -Facts $facts -Since ([DateTimeOffset]::Parse('2026-12-14T12:00:00+01:00'))

        @($section.items | Where-Object { $_.kind -eq 'relevantActivity' -and $_.facts.number -eq 6437 }) | Should -BeNullOrEmpty
    }

    It 'only counts <what>' -TestCases @(
        @{ number = 6403; what = 'an unrelated upstream issue' }
        @{ number = 6402; what = 'a pull request that shares only a file every change touches' }
        @{ number = 6436; what = 'a bot''s pull request, whatever files it changes' }
    ) {
        $section = Get-Section

        @($section.items | Where-Object { $_.facts.number -eq $number }) | Should -BeNullOrEmpty
        $others = @($section.items | Where-Object kind -eq 'otherActivity')
        $others.facts.numbers | Should -Contain $number
        $others.facts.count | Should -BeGreaterThan 2
    }
}
