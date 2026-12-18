# Runs one heavy job (a build, a test run, clippy, a measurement) while holding the machine's one lock for such jobs,
# so sessions take turns instead of fighting over the CPU and memory. A job that finds the lock taken waits for it.
#
#   & C:\Code\lightcraft-work\heavy.ps1 -What 'people-drag: ui tests' { cargo test -p lightcraft-ui-egui --lib }
#
# The lock is a named mutex: Windows lets it go when the process holding it ends, even when it is killed, so a
# stopped job never leaves it stuck. The job runs at below-normal priority, and the script ends with its exit code.
param(
    [Parameter(Mandatory, Position = 0)][scriptblock]$Work,
    # Who holds the lock and why, shown to a job that waits for it: '<branch or worktree>: <what runs>'.
    [Parameter(Mandatory)][string]$What
)

$holder = Join-Path $PSScriptRoot 'heavy.holder'
$lock = [System.Threading.Mutex]::new($false, 'Global\lightcraft-heavy-job')
$held = $false
try {
    try { $held = $lock.WaitOne(0) } catch [System.Threading.AbandonedMutexException] { $held = $true }
    if (-not $held) {
        $who = Get-Content $holder -Raw -ErrorAction SilentlyContinue
        Write-Host "heavy: waiting for the lock, held by: $who"
        $since = Get-Date
        try { [void]$lock.WaitOne() } catch [System.Threading.AbandonedMutexException] {}
        $held = $true
        Write-Host ("heavy: got the lock after {0:N0} min" -f ((Get-Date) - $since).TotalMinutes)
    }
    Set-Content $holder "$What (pid $PID, since $(Get-Date -Format 'yyyy-MM-dd HH:mm'))"
    (Get-Process -Id $PID).PriorityClass = 'BelowNormal'
    $global:LASTEXITCODE = 0
    & $Work
    $code = $global:LASTEXITCODE
} finally {
    if ($held) {
        Remove-Item $holder -ErrorAction SilentlyContinue
        $lock.ReleaseMutex()
    }
    $lock.Dispose()
}
exit $code
