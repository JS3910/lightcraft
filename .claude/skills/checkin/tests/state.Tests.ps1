#Requires -Modules @{ ModuleName = 'Pester'; ModuleVersion = '5.0' }

BeforeAll {
    . "$PSScriptRoot/../lib/load.ps1"

    function New-Digest($Now) {
        [pscustomobject]@{ since = '2026-12-19T00:00:00+01:00'; now = $Now; firstRun = $false; sections = [pscustomobject]@{} }
    }
}

Describe 'the state file and the saved report' {
    BeforeEach {
        $root = Join-Path ([IO.Path]::GetTempPath()) ("checkin-test-" + [guid]::NewGuid())
        $statePath = Join-Path $root 'checkin/state.json'
        $logDir = Join-Path $root 'logs/checkin'
        New-Item -ItemType Directory -Force (Split-Path $statePath) | Out-Null
        Set-Content $statePath '{ "lastCheckin": "2026-12-20T08:00:00+01:00", "sync": { "branch": "sync/2026-12-20" } }'
    }
    AfterEach { Remove-Item -Recurse -Force $root }

    It 'reads a missing state file as no check-in yet' {
        (Read-CheckinState -Path (Join-Path $root 'nothing.json')).lastCheckin | Should -BeNullOrEmpty
    }

    It 'leaves the last check-in unchanged when a run stops before its report is saved' {
        $run = Save-CheckinDigest -Digest (New-Digest '2026-12-21T12:00:00+01:00') -LogDir $logDir

        { Complete-Checkin -StatePath $statePath -Run $run } | Should -Throw
        (Read-CheckinState -Path $statePath).lastCheckin | Should -Be '2026-12-20T08:00:00+01:00'
    }

    It 'records the time the facts were gathered once the report is saved, and keeps the sync' {
        $run = Save-CheckinDigest -Digest (New-Digest '2026-12-21T12:00:00+01:00') -LogDir $logDir
        Set-Content $run.report "# Check-in`n`nNothing new."

        Complete-Checkin -StatePath $statePath -Run $run

        $state = Read-CheckinState -Path $statePath
        (ConvertTo-Instant $state.lastCheckin) | Should -Be ([DateTimeOffset]::Parse('2026-12-21T12:00:00+01:00'))
        $state.sync.branch | Should -Be 'sync/2026-12-20'
        Get-Content $run.report -Raw | Should -Match '2026-12-21T12:00:00'
    }
}
