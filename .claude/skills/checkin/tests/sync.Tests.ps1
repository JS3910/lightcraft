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

    It 'asks for CI conclusions only from the furthest clean commit back to the first that passed' {
        $asked = [Collections.Generic.List[string]]::new()
        $lookup = { param($Hash) $asked.Add($Hash); 'success' }.GetNewClosure()

        Find-SyncTarget -Repo $repo.path -Fork main -Candidates $candidates -CiConclusions $lookup | Out-Null

        @($asked) | Should -Be @($repo.up.u2)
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

        It 'takes the sync script itself, run from the main checkout''s skill folder, for nothing running there' {
            $self = @("pwsh -File $(ConvertTo-SlashPath $repo.path)/.claude/skills/checkin/sync.ps1 -Resume")

            $result = Complete-UpstreamSync -Repo $repo.path -StatePath $statePath -ForkCi $passing -Running $self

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
            @{ why = 'has something running from it'; reason = 'running' }
        ) {
            if ($reason -eq 'dirty') { Set-Content (Join-Path $repo.path 'readme.txt') 'edited' }
            $lines = if ($reason -eq 'running') { @("C:/tools/cargo.exe run --manifest-path $(ConvertTo-SlashPath $repo.path)/Cargo.toml") } else { @() }

            $result = Complete-UpstreamSync -Repo $repo.path -StatePath $statePath -ForkCi $passing -Running $lines

            $result.kind | Should -Be 'syncWaiting'
            $result.facts.reasons | Should -Contain $reason
            Get-Ref main | Should -Be $repo.fork
            (Read-CheckinState -Path $statePath).sync.branch | Should -Be 'sync/2026-12-20'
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
            -Now ([DateTimeOffset]::Parse('2026-12-21T12:00:00+01:00')) -ForkCi $ci -Running @()

        $script:recorded.branch | Should -Match '^sync/2026-12-21'
        $script:recorded.target | Should -Be $repo.up.u2
        $result.kind | Should -Be 'syncMerged'
        Invoke-TestGit $repo.path merge-base --is-ancestor $repo.up.u2 main | Out-Null
        Invoke-TestGit $repo.path merge-base --is-ancestor $repo.fork main | Out-Null
        Get-OriginMain | Should -Be (Get-Ref main)
        ([string](Invoke-TestGit $origin rev-parse $script:recorded.branch)).Trim() | Should -Be (Get-Ref main)
    }
}

Describe 'sync: the section' {
    BeforeAll {
        function Get-Facts { Get-Content "$PSScriptRoot/fixtures/sync/facts.json" -Raw | ConvertFrom-Json -DateKind String }
        function Get-SyncItem($Section, $Kind) { @($Section.items | Where-Object kind -eq $Kind) }
    }

    It 'names the divergence a conflict touches, by its commits and by its files' {
        $conflict = Get-SyncItem (Get-SyncSection -Facts (Get-Facts)) 'syncConflict'

        $conflict.facts.tickets.number | Should -Be @(40, 85)
        ($conflict.facts.tickets | Where-Object number -eq 85).divergence | Should -BeTrue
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
