# Pure functions for fork-ci.ps1: no gh or git calls here.

# The text of each log line, without the "job<TAB>step<TAB>timestamp " prefix of `gh run view --log-failed`.
function Get-LogText([string]$Log) {
    foreach ($line in ($Log -split "\r?\n")) {
        $text = $line -replace '^(?:[^\t]*\t){0,2}\uFEFF?\d{4}-\d\d-\d\dT[\d:.]+Z ?', ''
        $text
    }
}

# Error annotations that say the job ran out of time: the gate's own limit (exit 124 is `timeout`'s) or the job's.
$script:TimeoutErrors = @(
    '^the gate command ran for over \d+ min and was stopped'
    'exit code 124\.$'
    'exceeded the maximum execution time'
) -join '|'

# Error annotations that say the runner or the network failed, not the code.
$script:InfrastructureErrors = @(
    '^install-apt-packages: '
    'The runner has received a shutdown signal'
    'lost communication with the server'
    'No space left on device'
    'Could not resolve host'
    'failed to download from'
    'spurious network error'
) -join '|'

function Get-JobFailure {
    # -LogUnavailable: gh could not read the job's log. Its kind is then unknown: an empty log read as
    # "the runner went away" (infrastructure) would rerun a real failure.
    param([string]$Conclusion, [AllowEmptyString()][string]$Log, [switch]$LogUnavailable)
    if ($LogUnavailable -and $Conclusion -ne 'timed_out') { return [pscustomobject]@{ kind = 'unknown'; tests = @(); errors = @() } }
    $lines = @(Get-LogText $Log)
    $errors = @($lines | Where-Object { $_ -match '^##\[error\]' } | ForEach-Object { $_.Substring(9) })
    $tests = @($lines | ForEach-Object { if ($_ -match '^test (\S+) \.\.\. FAILED$') { $Matches[1] } } | Sort-Object -Unique)
    $messages = @($errors | Where-Object { $_ -notmatch '^Process completed with exit code' } | Select-Object -Unique)
    # A named failing test is a real failure even if the job then timed out: a rerun won't fix it.
    $kind = 'failure'
    if ($tests.Count -gt 0) {
        $kind = 'failure'
    } elseif ($Conclusion -eq 'timed_out' -or ($errors | Where-Object { $_ -match $script:TimeoutErrors })) {
        $kind = 'timeout'
    } elseif ($messages.Count -gt 0 -and -not ($messages | Where-Object { $_ -notmatch ' did not pass$' })) {
        $kind = 'dependent'
    } elseif ($errors.Count -eq 0 -or ($errors | Where-Object { $_ -match $script:InfrastructureErrors })) {
        # No error annotation at all: the runner went away before it could write one.
        $kind = 'infrastructure'
    }
    [pscustomobject]@{ kind = $kind; tests = $tests; errors = $messages }
}

# Whether a run has finished: completed, and after a rerun on an attempt later than $AfterAttempt, since
# right after `gh run rerun` the run still shows the earlier attempt, completed.
function Test-RunDone {
    param($Run, [int]$AfterAttempt = 0)
    $Run.status -eq 'completed' -and [int]$Run.attempt -gt $AfterAttempt
}

# Which failed jobs to run again, given each one's kind from Get-JobFailure.
# 'failed' reruns every failed job together (`gh run rerun --failed`); 'jobs' reruns the listed ones one by one
# (GitHub reruns one job at a time in a finished run), so real failures are not run twice; 'none' reruns nothing.
# Dependent jobs (the gate summary) are left out: GitHub reruns them with the job they depend on.
function Get-RerunPlan {
    param([object[]]$Jobs)
    $retry = @($Jobs | Where-Object { $_.kind -in 'timeout', 'infrastructure' })
    $real = @($Jobs | Where-Object { $_.kind -eq 'failure' })
    $mode = if ($retry.Count -eq 0) { 'none' } elseif ($real.Count -eq 0) { 'failed' } else { 'jobs' }
    [pscustomobject]@{ mode = $mode; jobs = $retry }
}
