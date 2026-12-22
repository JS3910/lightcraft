#Requires -Modules @{ ModuleName = 'Pester'; ModuleVersion = '5.0' }

BeforeAll {
    . "$PSScriptRoot/../lib/load.ps1"

    function Invoke-TestGit {
        param([string] $Repo)
        $out = & git -C $Repo @args 2>&1
        if ($LASTEXITCODE -ne 0) { throw "git $($args -join ' ') failed: $out" }
        $out
    }

    function Add-TestCommit {
        # Writes the files (name = content) and commits them; returns the commit's hash.
        param([string] $Repo, [string] $Message, [hashtable] $Files)
        foreach ($name in $Files.Keys) { Set-Content -LiteralPath (Join-Path $Repo $name) -Value $Files[$name] -Encoding utf8 }
        Invoke-TestGit $Repo add -A | Out-Null
        Invoke-TestGit $Repo commit -q -m $Message | Out-Null
        ([string](Invoke-TestGit $Repo rev-parse HEAD)).Trim()
    }

    function New-SyncTestRepo {
        # A fork side (main) and an upstream side (branch up) from one base. Upstream's u3 changes the
        # line the fork changed in shared.txt, so it conflicts; u1, u2 and u4 touch files of their own.
        param([string] $Path)
        New-Item -ItemType Directory -Force $Path | Out-Null
        Invoke-TestGit $Path init -q -b main | Out-Null
        Invoke-TestGit $Path config user.name 'Test' | Out-Null
        Invoke-TestGit $Path config user.email 'test@example.invalid' | Out-Null
        Invoke-TestGit $Path config core.autocrlf false | Out-Null
        $base = Add-TestCommit $Path 'base' @{ 'shared.txt' = 'base line'; 'readme.txt' = 'readme' }
        Invoke-TestGit $Path branch up | Out-Null
        $fork = Add-TestCommit $Path 'fork: our change to the shared line' @{ 'shared.txt' = 'fork line'; 'fork.txt' = 'ours' }
        Invoke-TestGit $Path checkout -q up | Out-Null
        $u = [ordered]@{}
        $u.u1 = Add-TestCommit $Path 'u1' @{ 'u1.txt' = 'one' }
        $u.u2 = Add-TestCommit $Path 'u2' @{ 'u2.txt' = 'two' }
        $u.u3 = Add-TestCommit $Path 'u3: upstream changes the shared line' @{ 'shared.txt' = 'upstream line' }
        $u.u4 = Add-TestCommit $Path 'u4' @{ 'u4.txt' = 'four' }
        Invoke-TestGit $Path checkout -q main | Out-Null
        [pscustomobject]@{ path = $Path; base = $base; fork = $fork; up = $u }
    }
}

Describe 'sync: the target search' {
    BeforeAll {
        $repo = New-SyncTestRepo (Join-Path $TestDrive 'search')
        $candidates = @($repo.up.Values)
    }

    It 'takes the furthest clean commit with passing CI, before the first conflict' {
        $ci = @{ $repo.up.u1 = 'success'; $repo.up.u2 = 'success'; $repo.up.u3 = 'success'; $repo.up.u4 = 'success' }

        $result = Find-SyncTarget -Repo $repo.path -Fork main -Candidates $candidates -CiConclusions $ci

        $result.target.hash | Should -Be $repo.up.u2
        $result.firstConflict.hash | Should -Be $repo.up.u3
        $result.firstConflict.files | Should -Be @('shared.txt')
    }

    It 'passes over a clean commit whose CI did not pass' {
        $ci = @{ $repo.up.u1 = 'success'; $repo.up.u2 = 'failure' }

        $result = Find-SyncTarget -Repo $repo.path -Fork main -Candidates $candidates -CiConclusions $ci

        $result.target.hash | Should -Be $repo.up.u1
        ($result.checked | Where-Object hash -eq $repo.up.u2).ci | Should -Be 'failure'
    }

    It 'finds no target when no clean commit passed CI, and still reports the conflict' {
        $ci = @{ $repo.up.u1 = 'failure'; $repo.up.u4 = 'success' }

        $result = Find-SyncTarget -Repo $repo.path -Fork main -Candidates $candidates -CiConclusions $ci

        $result.target | Should -BeNullOrEmpty
        $result.firstConflict.hash | Should -Be $repo.up.u3
    }

    It 'asks for CI conclusions only back to the first that passed, before the conflict and past it' {
        $asked = [Collections.Generic.List[string]]::new()
        $lookup = { param($Hash) $asked.Add($Hash); 'success' }.GetNewClosure()

        Find-SyncTarget -Repo $repo.path -Fork main -Candidates $candidates -CiConclusions $lookup | Out-Null

        @($asked) | Should -Be @($repo.up.u2, $repo.up.u4)
    }

    It 'finds the first conflict even when a later commit undoes it' {
        $undo = New-SyncTestRepo (Join-Path $TestDrive 'undo')
        Invoke-TestGit $undo.path checkout -q up | Out-Null
        $u5 = Add-TestCommit $undo.path 'u5: upstream puts the shared line back' @{ 'shared.txt' = 'base line' }
        Invoke-TestGit $undo.path checkout -q main | Out-Null
        $all = @($undo.up.Values) + $u5
        $ci = @{}; foreach ($h in $all) { $ci[$h] = 'success' }

        $result = Find-SyncTarget -Repo $undo.path -Fork main -Candidates $all -CiConclusions $ci

        $result.firstConflict.hash | Should -Be $undo.up.u3
        $result.target.hash | Should -Be $undo.up.u2
    }

    It 'offers a target past the first conflict: the furthest commit with passing CI whose merge conflicts in no other file' {
        $ci = @{ $repo.up.u1 = 'success'; $repo.up.u2 = 'success'; $repo.up.u3 = 'success'; $repo.up.u4 = 'success' }

        $result = Find-SyncTarget -Repo $repo.path -Fork main -Candidates $candidates -CiConclusions $ci

        $result.conflictTarget.hash | Should -Be $repo.up.u4
        $result.conflictTarget.files | Should -Be @('shared.txt')
    }

    It 'ends the stretch past the first conflict where a commit brings a conflict in another file' {
        $more = New-SyncTestRepo (Join-Path $TestDrive 'more')
        Invoke-TestGit $more.path checkout -q up | Out-Null
        $u5 = Add-TestCommit $more.path 'u5: upstream adds the fork''s file its own way' @{ 'fork.txt' = 'theirs' }
        Invoke-TestGit $more.path checkout -q main | Out-Null
        $all = @($more.up.Values) + $u5
        $ci = @{}; foreach ($h in $all) { $ci[$h] = 'success' }

        $result = Find-SyncTarget -Repo $more.path -Fork main -Candidates $all -CiConclusions $ci

        $result.conflictTarget.hash | Should -Be $more.up.u4
    }

    It 'offers no target past the conflict when no commit in its stretch passed CI' {
        $ci = @{ $repo.up.u1 = 'success'; $repo.up.u2 = 'success'; $repo.up.u3 = 'failure' }

        $result = Find-SyncTarget -Repo $repo.path -Fork main -Candidates $candidates -CiConclusions $ci

        $result.conflictTarget | Should -BeNullOrEmpty
    }

    It 'takes upstream''s tip when nothing conflicts' {
        $ci = @{ $repo.up.u1 = 'success'; $repo.up.u2 = 'success' }

        $result = Find-SyncTarget -Repo $repo.path -Fork main -Candidates @($repo.up.u1, $repo.up.u2) -CiConclusions $ci

        $result.target.hash | Should -Be $repo.up.u2
        $result.firstConflict | Should -BeNullOrEmpty
    }
}

Describe 'sync: finishing a sync' {
    BeforeEach {
        $root = Join-Path $TestDrive ([guid]::NewGuid().ToString('n').Substring(0, 8))
        $repo = New-SyncTestRepo (Join-Path $root 'repo')
        $origin = Join-Path $root 'origin.git'
        Invoke-TestGit $root init -q --bare $origin | Out-Null
        Invoke-TestGit $repo.path remote add origin $origin | Out-Null
        Invoke-TestGit $repo.path push -q origin main | Out-Null
        $statePath = Join-Path $root 'checkin/state.json'

        function Get-Ref([string] $Rev) { ([string](Invoke-TestGit $repo.path rev-parse $Rev)).Trim() }
        function Get-OriginMain { ([string](Invoke-TestGit $origin rev-parse main)).Trim() }
    }

    Context 'a sync the previous check-in left running' {
        BeforeEach {
            # What the previous check-in did: merged u2 on a sync branch, pushed it, started its run.
            Invoke-TestGit $repo.path checkout -q -b sync/2026-12-20 main | Out-Null
            Invoke-TestGit $repo.path merge -q --no-ff --no-edit $repo.up.u2 | Out-Null
            $merge = Get-Ref HEAD
            Invoke-TestGit $repo.path push -q origin sync/2026-12-20 | Out-Null
            Invoke-TestGit $repo.path checkout -q main | Out-Null
            Write-CheckinState -Path $statePath -State ([pscustomobject]@{
                    lastCheckin = '2026-12-20T08:00:00+01:00'
                    sync        = [pscustomobject]@{ branch = 'sync/2026-12-20'; runId = 4242; target = $repo.up.u2; base = $repo.fork; merge = $merge; startedAt = '2026-12-20T08:05:00+01:00' }
                })
            $asked = [Collections.Generic.List[object]]::new()
            $passing = { param($Branch, $RunId) $asked.Add(@($Branch, $RunId)); [pscustomobject]@{ runId = $RunId; conclusion = 'success'; failingJobs = @() } }.GetNewClosure()
            $failing = { param($Branch, $RunId) [pscustomobject]@{ runId = $RunId; conclusion = 'failure'; failingJobs = @([pscustomobject]@{ name = 'test (engine)'; kind = 'test'; tests = @('faces::sorts'); errors = @() }) } }
        }

        It 'follows the recorded run, then fast-forwards main and pushes it when every job passed' {
            $result = Complete-UpstreamSync -Repo $repo.path -StatePath $statePath -ForkCi $passing -Running @()

            $result.kind | Should -Be 'syncMerged'
            $asked[0] | Should -Be @('sync/2026-12-20', 4242)
            Get-Ref main | Should -Be $merge
            Get-OriginMain | Should -Be $merge
            (Read-CheckinState -Path $statePath).sync | Should -BeNullOrEmpty
        }

        It 'moves main while the app runs from the main checkout' {
            $root = ConvertTo-SlashPath $repo.path
            $app = @("C:/tools/cargo.exe run --manifest-path $root/Cargo.toml", "$root/target/release/lightcraft.exe")

            $result = Complete-UpstreamSync -Repo $repo.path -StatePath $statePath -ForkCi $passing -Running $app

            $result.kind | Should -Be 'syncMerged'
        }

        It 'leaves main alone and reports the failing jobs when the run failed' {
            $result = Complete-UpstreamSync -Repo $repo.path -StatePath $statePath -ForkCi $failing -Running @()

            $result.kind | Should -Be 'syncFailed'
            $result.facts.failingJobs.name | Should -Contain 'test (engine)'
            Get-Ref main | Should -Be $repo.fork
            Get-OriginMain | Should -Be $repo.fork
            (Read-CheckinState -Path $statePath).sync | Should -BeNullOrEmpty
        }

        It 'keeps the sync for the next check-in when the main checkout <why>' -TestCases @(
            @{ why = 'has uncommitted changes'; reason = 'dirty'; running = @() }
            @{ why = 'has a build compiling from it'; reason = 'building' }
        ) {
            if ($reason -eq 'dirty') { Set-Content (Join-Path $repo.path 'readme.txt') 'edited' }
            $lines = if ($reason -eq 'building') { @("C:/tools/rustc.exe --crate-name x --out-dir $(ConvertTo-SlashPath $repo.path)/target/release/deps") } else { @() }

            $result = Complete-UpstreamSync -Repo $repo.path -StatePath $statePath -ForkCi $passing -Running $lines

            $result.kind | Should -Be 'syncWaiting'
            $result.facts.reasons | Should -Contain $reason
            Get-Ref main | Should -Be $repo.fork
            (Read-CheckinState -Path $statePath).sync.branch | Should -Be 'sync/2026-12-20'
        }

        It 'does not push main while main holds commits the fork''s main lacks, and keeps the sync' {
            # Work committed to main and not pushed yet: the sync's push would publish it unchecked.
            $unpushed = Add-TestCommit $repo.path 'fork: work not pushed yet' @{ 'more.txt' = 'more' }
            $s = Read-CheckinState -Path $statePath
            $s.sync.base = $unpushed
            Write-CheckinState -Path $statePath -State $s

            $result = Complete-UpstreamSync -Repo $repo.path -StatePath $statePath -ForkCi $passing -Running @()

            $result.kind | Should -Be 'syncWaiting'
            $result.facts.reasons | Should -Contain 'mainNotPushed'
            Get-Ref main | Should -Be $unpushed
            Get-OriginMain | Should -Be $repo.fork
            (Read-CheckinState -Path $statePath).sync | Should -Not -BeNullOrEmpty
        }

        It 'records the target of a failed sync, and forgets it once a sync merges' {
            Complete-UpstreamSync -Repo $repo.path -StatePath $statePath -ForkCi $failing -Running @() | Out-Null
            $failed = (Read-CheckinState -Path $statePath).failedSync
            $failed.target | Should -Be $repo.up.u2
            $failed.branch | Should -Be 'sync/2026-12-20'

            $s = Read-CheckinState -Path $statePath
            $s.sync = [pscustomobject]@{ branch = 'sync/2026-12-20'; runId = 4243; target = $repo.up.u2; base = $repo.fork; merge = $merge; startedAt = '2026-12-21T08:05:00+01:00' }
            Write-CheckinState -Path $statePath -State $s
            (Complete-UpstreamSync -Repo $repo.path -StatePath $statePath -ForkCi $passing -Running @()).kind | Should -Be 'syncMerged'

            (Read-CheckinState -Path $statePath).failedSync | Should -BeNullOrEmpty
        }

        It 'drops the sync when main moved since it was merged' {
            Add-TestCommit $repo.path 'fork: more work' @{ 'more.txt' = 'more' } | Out-Null
            $moved = Get-Ref main

            $result = Complete-UpstreamSync -Repo $repo.path -StatePath $statePath -ForkCi $passing -Running @()

            $result.kind | Should -Be 'syncStale'
            Get-Ref main | Should -Be $moved
            (Read-CheckinState -Path $statePath).sync | Should -BeNullOrEmpty
        }
    }

    It 'merges a target in the sync worktree, pushes the sync branch and records it before the run' {
        $worktree = Join-Path $root 'wt/upstream-sync'
        $recorded = $null
        $ci = { param($Branch, $RunId) $script:recorded = (Read-CheckinState -Path $statePath).sync; [pscustomobject]@{ runId = 7; conclusion = 'success'; failingJobs = @() } }

        $result = Start-UpstreamSync -Repo $repo.path -Worktree $worktree -Target $repo.up.u2 -StatePath $statePath `
            -Now ([DateTimeOffset]::Parse('2026-12-21T12:00:00+01:00')) -ForkCi $ci -Running @() -TempDir $root

        $script:recorded.branch | Should -Match '^sync/2026-12-21'
        $script:recorded.target | Should -Be $repo.up.u2
        $result.kind | Should -Be 'syncMerged'
        Invoke-TestGit $repo.path merge-base --is-ancestor $repo.up.u2 main | Out-Null
        Invoke-TestGit $repo.path merge-base --is-ancestor $repo.fork main | Out-Null
        Get-OriginMain | Should -Be (Get-Ref main)
        ([string](Invoke-TestGit $origin rev-parse $script:recorded.branch)).Trim() | Should -Be (Get-Ref main)
    }

    Context 'a conflict settled by a recorded decision' {
        BeforeEach {
            $worktree = Join-Path $root 'wt/upstream-sync'
            $at = [DateTimeOffset]::Parse('2026-12-21T12:00:00+01:00')
            $ci = { param($Branch, $RunId) [pscustomobject]@{ runId = 8; conclusion = 'success'; failingJobs = @() } }
            $start = @{ Repo = $repo.path; Worktree = $worktree; StatePath = $statePath; Now = $at; ForkCi = $ci; Running = @(); TempDir = $root }
        }

        It 'leaves the conflicted merge in the sync worktree, records it as resolving and pushes nothing' {
            $result = Start-UpstreamSync @start -Target $repo.up.u4 -AllowConflict

            $result.kind | Should -Be 'syncResolving'
            $result.facts.files | Should -Contain 'shared.txt'
            $recorded = (Read-CheckinState -Path $statePath).sync
            $recorded.phase | Should -Be 'resolving'
            Get-Ref main | Should -Be $repo.fork
            @(Invoke-TestGit $origin for-each-ref --format='%(refname)' refs/heads/sync) | Should -BeNullOrEmpty
        }

        It 'will not go on while a file is still unmerged' {
            Start-UpstreamSync @start -Target $repo.up.u4 -AllowConflict | Out-Null

            { Continue-UpstreamSync -Repo $repo.path -StatePath $statePath -ForkCi $ci -Running @() -TempDir $root } | Should -Throw '*shared.txt*'
            (Read-CheckinState -Path $statePath).sync.phase | Should -Be 'resolving'
        }

        It 'commits the resolved merge, pushes the sync branch and finishes the sync like a clean one' {
            Start-UpstreamSync @start -Target $repo.up.u4 -AllowConflict | Out-Null
            # The agent resolves by the decision: keep the fork's line.
            Set-Content -LiteralPath (Join-Path $worktree 'shared.txt') -Value 'fork line' -Encoding utf8
            Invoke-TestGit $worktree add shared.txt | Out-Null

            $result = Continue-UpstreamSync -Repo $repo.path -StatePath $statePath -ForkCi $ci -Running @() -TempDir $root

            $result.kind | Should -Be 'syncMerged'
            Invoke-TestGit $repo.path merge-base --is-ancestor $repo.up.u4 main | Out-Null
            Get-OriginMain | Should -Be (Get-Ref main)
            (Read-CheckinState -Path $statePath).sync | Should -BeNullOrEmpty
        }

        It 'is refused by -Resume, which only finishes a merged sync' {
            Start-UpstreamSync @start -Target $repo.up.u4 -AllowConflict | Out-Null

            { Complete-UpstreamSync -Repo $repo.path -StatePath $statePath -ForkCi $ci -Running @() } | Should -Throw '*-Continue*'
        }

        It 'can be dropped with -Abort, leaving main, the worktree and the state as before the merge' {
            Start-UpstreamSync @start -Target $repo.up.u4 -AllowConflict | Out-Null

            $result = Stop-UpstreamSync -Repo $repo.path -StatePath $statePath

            $result.kind | Should -Be 'syncAborted'
            (Read-CheckinState -Path $statePath).sync | Should -BeNullOrEmpty
            @(Invoke-TestGit $worktree status --porcelain) | Should -BeNullOrEmpty
            @(Invoke-TestGit $repo.path for-each-ref --format='%(refname)' refs/heads/sync) | Should -BeNullOrEmpty
            Get-Ref main | Should -Be $repo.fork
        }
    }
}

Describe 'sync: the section' {
    BeforeAll {
        function Get-Facts { Get-Content "$PSScriptRoot/fixtures/sync/facts.json" -Raw | ConvertFrom-Json -DateKind String }
        function Get-SyncItem($Section, $Kind) { @($Section.items | Where-Object kind -eq $Kind) }
    }

    It 'names the divergence a conflict touches, by its commits and by its files' {
        $conflict = Get-SyncItem (Get-SyncSection -Facts (Get-Facts)) 'syncConflict'

        $conflict.facts.tickets.number | Should -Contain 40
        $conflict.facts.tickets.number | Should -Contain 85
        ($conflict.facts.tickets | Where-Object number -eq 85).divergence | Should -BeTrue
    }

    It 'lists files most changes touch apart, as shared files, and names no ticket by them alone' {
        $conflict = Get-SyncItem (Get-SyncSection -Facts (Get-Facts)) 'syncConflict'

        $conflict.facts.sharedFiles | Should -Contain 'docs/parity-checklist.md'
        $conflict.facts.sharedFiles | Should -Contain 'crates/ui-egui/src/app.rs'
        $conflict.facts.sharedFiles | Should -Not -Contain 'crates/catalog/src/journal.rs'
        $conflict.facts.tickets.number | Should -Not -Contain 12
    }

    It 'says when a file''s list of fork commits was cut' {
        $conflict = Get-SyncItem (Get-SyncSection -Facts (Get-Facts)) 'syncConflict'

        $app = $conflict.facts.files | Where-Object path -eq 'crates/ui-egui/src/app.rs'
        $app.cut | Should -BeTrue
        $app.forkCommitCount | Should -BeGreaterThan @($app.forkCommits).Count
        ($conflict.facts.files | Where-Object path -eq 'crates/catalog/src/journal.rs').cut | Should -BeFalse
    }

    It 'offers the furthest passing commit of the conflict''s stretch, for a resolution by a recorded decision' {
        $conflict = Get-SyncItem (Get-SyncSection -Facts (Get-Facts)) 'syncConflict'

        $conflict.facts.target.hash | Should -Be 'c0ffee0000000000000000000000000000000004'
        $conflict.facts.target.files | Should -Contain 'crates/catalog/src/journal.rs'
    }

    Context 'a target whose sync failed before' {
        BeforeAll {
            function Get-FailedFacts([string] $TicketState = 'OPEN', [bool] $Covers = $true) {
                $facts = Get-Facts
                ($facts.tickets | Where-Object number -eq 61).state = $TicketState
                $facts.sync.failed = [pscustomobject]@{
                    target = 'c0ffee0000000000000000000000000000000001'; branch = 'sync/2026-12-20'; runId = 99
                    at = '2026-12-20T09:00:00+01:00'; coversTarget = $Covers; coversConflictTarget = $false
                }
                $facts
            }
        }

        It 'is not offered again while the ticket for its failure is open, and is reported as still failing' {
            $section = Get-SyncSection -Facts (Get-FailedFacts)

            Get-SyncItem $section 'syncTarget' | Should -BeNullOrEmpty
            $still = Get-SyncItem $section 'syncStillFailing'
            $still.facts.tickets.number | Should -Be @(61)
            $still.facts.branch | Should -Be 'sync/2026-12-20'
        }

        It 'is offered again once the ticket for its failure is closed' {
            $section = Get-SyncSection -Facts (Get-FailedFacts -TicketState 'CLOSED')

            (Get-SyncItem $section 'syncTarget').facts.hash | Should -Be 'c0ffee0000000000000000000000000000000001'
            Get-SyncItem $section 'syncStillFailing' | Should -BeNullOrEmpty
        }

        It 'does not hold back a later target' {
            $section = Get-SyncSection -Facts (Get-FailedFacts -Covers $false)

            Get-SyncItem $section 'syncTarget' | Should -Not -BeNullOrEmpty
        }
    }

    It 'puts the conflict above the target, and the target above the gap' {
        $kinds = @((Get-SyncSection -Facts (Get-Facts)).items.kind)

        $kinds.IndexOf('syncConflict') | Should -BeLessThan $kinds.IndexOf('syncTarget')
        $kinds.IndexOf('syncTarget') | Should -BeLessThan $kinds.IndexOf('syncGap')
    }

    It 'reports a sync left running instead of a new target' {
        $facts = Get-Facts
        $facts.sync.running = [pscustomobject]@{ branch = 'sync/2026-12-20'; runId = 4242; target = 'c0ffee'; startedAt = '2026-12-20T08:05:00+01:00' }
        $facts.sync.search = $null

        $section = Get-SyncSection -Facts $facts

        (Get-SyncItem $section 'syncInProgress').facts.runId | Should -Be 4242
        Get-SyncItem $section 'syncTarget' | Should -BeNullOrEmpty
    }
}
