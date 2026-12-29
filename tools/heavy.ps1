# Runs one heavy job (a build, a test run, clippy, a measurement) while holding the machine's one lock for such jobs,
# so sessions take turns instead of fighting over the CPU and memory. A job that finds the lock taken waits for it.
#
#   & C:\Code\lightcraft-work\heavy.ps1 -What 'people-drag: ui tests' { cargo test -p lightcraft-ui-egui --lib }
#
# -Long marks a run that takes long (a whole-workspace test run, a full `cargo xtask ci`). A long job goes last: it
# starts only when no other job holds or waits for the lock. Then it lets the lock go and runs at idle priority, so
# ordinary jobs keep taking turns beside it and get the CPU first. Only one long job runs at a time.
#
# The locks are named mutexes: Windows lets one go when the process holding it ends, even when it is killed, so a
# stopped job never leaves it stuck. The script ends with the job's exit code.
param(
    [Parameter(Mandatory, Position = 0)][scriptblock]$Work,
    # Who holds the lock and why, shown to a job that waits for it: '<branch or worktree>: <what runs>'.
    [Parameter(Mandatory)][string]$What,
    [switch]$Long
)

$holder = Join-Path $PSScriptRoot 'heavy.holder'
$longHolder = Join-Path $PSScriptRoot 'heavy.long'
# A job that waits for the lock leaves a file named after its process id here, so a long job knows to wait longer.
$waiting = Join-Path $PSScriptRoot 'heavy.waiting'
$lock = [System.Threading.Mutex]::new($false, 'Global\lightcraft-heavy-job')
$longLock = [System.Threading.Mutex]::new($false, 'Global\lightcraft-heavy-long')
$held = $false
$heldLong = $false
$code = 0

function Enter-Lock([System.Threading.Mutex]$m, [int]$ms) {
    try { return $m.WaitOne($ms) } catch [System.Threading.AbandonedMutexException] { return $true }
}

function Test-Waiting {
    foreach ($f in Get-ChildItem $waiting -File -ErrorAction SilentlyContinue) {
        if (Get-Process -Id ([int]$f.Name) -ErrorAction SilentlyContinue) { return $true }
        Remove-Item $f.FullName -ErrorAction SilentlyContinue
    }
    return $false
}

function Get-Holders {
    $who = Get-Content $holder -Raw -ErrorAction SilentlyContinue
    $long = Get-Content $longHolder -Raw -ErrorAction SilentlyContinue
    if ($long) { "$who; long job beside it: $long" } else { "$who" }
}

$stamp = "$What (pid $PID, since $(Get-Date -Format 'yyyy-MM-dd HH:mm'))"
try {
    if (-not $Long) {
        (Get-Process -Id $PID).PriorityClass = 'BelowNormal'
        $held = Enter-Lock $lock 0
        if (-not $held) {
            Write-Host "heavy: waiting for the lock, held by: $(Get-Holders)"
            $since = Get-Date
            $mark = Join-Path $waiting $PID
            New-Item -ItemType Directory -Force $waiting | Out-Null
            Set-Content $mark $What
            try { $held = Enter-Lock $lock -1 } finally { Remove-Item $mark -ErrorAction SilentlyContinue }
            Write-Host ("heavy: got the lock after {0:N0} min" -f ((Get-Date) - $since).TotalMinutes)
        }
        Set-Content $holder $stamp
    } else {
        (Get-Process -Id $PID).PriorityClass = 'Idle'
        $heldLong = Enter-Lock $longLock 0
        if (-not $heldLong) {
            Write-Host "heavy: waiting for the other long job: $(Get-Content $longHolder -Raw -ErrorAction SilentlyContinue)"
            $heldLong = Enter-Lock $longLock -1
        }
        # Go last: wait until no job holds the lock and none waits for it, then let it go again.
        $said = $false
        while ($true) {
            $held = Enter-Lock $lock 5000
            if ($held -and -not (Test-Waiting)) { break }
            if ($held) { $lock.ReleaseMutex(); $held = $false; Start-Sleep -Seconds 3 }
            if (-not $said) { Write-Host "heavy: long job, waiting for a quiet moment; lock held by: $(Get-Holders)"; $said = $true }
        }
        $lock.ReleaseMutex()
        $held = $false
        Set-Content $longHolder $stamp
        Write-Host "heavy: long job started $(Get-Date -Format 'HH:mm') at idle priority"
    }
    $global:LASTEXITCODE = 0
    # No LTO pass inside a crate in dev and test builds: it rewrites every object of the UI crate for any change
    # (measured: about 5 min instead of 7 for the UI tests, fork issue 165). Release builds are not affected. Every
    # session must build with the same value, or the shared build folder holds two sets of files.
    if (-not $env:CARGO_PROFILE_DEV_LTO) { $env:CARGO_PROFILE_DEV_LTO = 'off' }
    & $Work
    $code = $global:LASTEXITCODE
} finally {
    if ($held) {
        Remove-Item $holder -ErrorAction SilentlyContinue
        $lock.ReleaseMutex()
    }
    if ($heldLong) {
        Remove-Item $longHolder -ErrorAction SilentlyContinue
        $longLock.ReleaseMutex()
    }
    $lock.Dispose()
    $longLock.Dispose()
}
exit $code
