#Requires -Modules @{ ModuleName = 'Pester'; ModuleVersion = '5.0' }
# Run: Invoke-Pester tools/tests -Output Detailed

BeforeAll {
    . (Join-Path $PSScriptRoot '..\fork-ci-classify.ps1')
    function Get-Fixture([string]$Name) {
        Get-Content -Raw (Join-Path $PSScriptRoot "fixtures\$Name")
    }
}

Describe 'Get-JobFailure' {
    It 'calls a shard the gate stopped for running too long a timeout' {
        $failure = Get-JobFailure -Conclusion failure -Log (Get-Fixture 'gate-timeout.log')
        $failure.kind | Should -Be 'timeout'
    }

    It 'names each failing test once and calls the job a real failure' {
        $failure = Get-JobFailure -Conclusion failure -Log (Get-Fixture 'test-failure.log')
        $failure.kind | Should -Be 'failure'
        $failure.tests | Should -Be @('faces::rows::the_row_clicked_in_stays', 'tests::people::unnamed_faces_sort_by_size')
    }

    It 'calls a job whose packages would not download infrastructure' {
        $failure = Get-JobFailure -Conclusion failure -Log (Get-Fixture 'apt-failure.log')
        $failure.kind | Should -Be 'infrastructure'
    }

    It 'calls a lint error a real failure and quotes it' {
        $failure = Get-JobFailure -Conclusion failure -Log (Get-Fixture 'clippy-failure.log')
        $failure.kind | Should -Be 'failure'
        $failure.errors | Should -Contain 'this `if` has identical blocks'
        $failure.errors | Should -Not -Match '^Process completed with exit code'
    }

    It 'calls the gate summary that only reports another job''s failure dependent' {
        $failure = Get-JobFailure -Conclusion failure -Log (Get-Fixture 'gate-summary.log')
        $failure.kind | Should -Be 'dependent'
    }

    It 'keeps a test that failed before the gate stopped the shard a real failure' {
        $log = (Get-Fixture 'test-failure.log') + (Get-Fixture 'gate-timeout.log')
        $failure = Get-JobFailure -Conclusion failure -Log $log
        $failure.kind | Should -Be 'failure'
        $failure.tests | Should -Contain 'tests::people::unnamed_faces_sort_by_size'
    }

    It 'calls a failed job with no log, as when its runner was lost, infrastructure' {
        (Get-JobFailure -Conclusion failure -Log '').kind | Should -Be 'infrastructure'
    }

    It 'calls a job GitHub stopped at its own time limit a timeout' {
        (Get-JobFailure -Conclusion timed_out -Log '').kind | Should -Be 'timeout'
    }

    It 'calls a failed job whose log could not be read unknown, not infrastructure' {
        (Get-JobFailure -Conclusion failure -Log '' -LogUnavailable).kind | Should -Be 'unknown'
    }
}

Describe 'Test-RunDone' {
    It 'waits for the rerun''s attempt, not the completed attempt before it' {
        $old = [pscustomobject]@{ status = 'completed'; attempt = 1 }
        $rerun = [pscustomobject]@{ status = 'completed'; attempt = 2 }
        $running = [pscustomobject]@{ status = 'in_progress'; attempt = 2 }

        Test-RunDone $old -AfterAttempt 1 | Should -BeFalse
        Test-RunDone $running -AfterAttempt 1 | Should -BeFalse
        Test-RunDone $rerun -AfterAttempt 1 | Should -BeTrue
    }

    It 'takes a completed run as done when no rerun is awaited' {
        Test-RunDone ([pscustomobject]@{ status = 'completed'; attempt = 1 }) | Should -BeTrue
    }
}

Describe 'Get-RerunPlan with a job of unknown kind' {
    It 'never reruns a job whose failure is unknown' {
        $plan = Get-RerunPlan @([pscustomobject]@{ id = 1; name = 'job 1'; kind = 'unknown' }, [pscustomobject]@{ id = 2; name = 'job 2'; kind = 'timeout' })
        $plan.jobs.id | Should -Not -Contain 1
    }
}

Describe 'Get-RerunPlan' {
    BeforeAll {
        function New-Job([long]$Id, [string]$Kind) { [pscustomobject]@{ id = $Id; name = "job $Id"; kind = $Kind } }
    }

    It 'reruns every failed job at once when each failed on time or infrastructure' {
        $plan = Get-RerunPlan @((New-Job 1 'timeout'), (New-Job 2 'infrastructure'), (New-Job 9 'dependent'))
        $plan.mode | Should -Be 'failed'
    }

    It 'reruns only the jobs a rerun can fix when a real failure is among them' {
        $plan = Get-RerunPlan @((New-Job 1 'timeout'), (New-Job 2 'failure'), (New-Job 9 'dependent'))
        $plan.mode | Should -Be 'jobs'
        $plan.jobs.id | Should -Be @(1)
    }

    It 'reruns nothing when every failure is real' {
        (Get-RerunPlan @((New-Job 2 'failure'), (New-Job 9 'dependent'))).mode | Should -Be 'none'
    }
}
