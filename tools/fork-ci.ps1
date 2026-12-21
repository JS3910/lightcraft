<#
Runs the fork's GitHub CI on a branch, so whole-suite checks never run on this machine.

Starts the CI workflow on the branch (or follows a run already started, with -RunId), waits for it with one
look a minute, reruns once each job that failed on a timeout or on infrastructure, and prints the result as
JSON: run id, conclusion, and the failing jobs with their kind, failing tests and error lines.

  & C:\Code\lightcraft-work\fork-ci.ps1 -Branch pr/people-sort
  & C:\Code\lightcraft-work\fork-ci.ps1 -Branch sync/2026-12-21 -RunId 50617675355
  & C:\Code\lightcraft-work\fork-ci.ps1 -Branch pr/reject-names -RunId 50483616073 -NoRerun   # only report

The branch must be pushed to the fork first. Progress goes to the host; only the JSON goes to the output,
so `$r = & fork-ci.ps1 ... | ConvertFrom-Json` works. Exit code 0 when the run passed, 1 otherwise.
#>
param(
    [Parameter(Mandatory)][string]$Branch,
    [long]$RunId,
    [string]$Repo = 'JS3910/lightcraft',
    [string]$Workflow = 'CI',
    [int]$PollSeconds = 60,
    [switch]$NoRerun
)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'fork-ci-classify.ps1')

function Write-Status([string]$Text) { Write-Host "fork-ci: $Text" }

function Invoke-GhResult {
    # gh <args> as { exitCode, out, err }: stdout is the data, stderr kept apart for the error message
    # (the policy of the /checkin skill's Invoke-Native; this script stands alone, so it has its own copy).
    $errors = [Collections.Generic.List[string]]::new()
    $out = @(& gh @args 2>&1 | ForEach-Object {
            if ($_ -is [Management.Automation.ErrorRecord]) { $errors.Add("$_") } else { $_ }
        })
    [pscustomobject]@{ exitCode = $LASTEXITCODE; out = $out; err = ($errors -join ' ').Trim() }
}

function Invoke-Gh {
    $r = Invoke-GhResult @args
    if ($r.exitCode -ne 0) { throw "gh $($args -join ' ') failed: $($r.err)" }
    $r.out
}

function Start-ForkRun {
    $started = (Get-Date).ToUniversalTime().AddSeconds(-30)
    $out = Invoke-Gh workflow run $Workflow -R $Repo --ref $Branch
    if ("$out" -match '/actions/runs/(\d+)') { return [long]$Matches[1] }
    # Older gh prints no URL: find the dispatched run on the branch.
    for ($i = 0; $i -lt 12; $i++) {
        Start-Sleep -Seconds 15
        $runs = Invoke-Gh run list -R $Repo --workflow $Workflow --branch $Branch --event workflow_dispatch -L 5 --json 'databaseId,createdAt' | ConvertFrom-Json
        $run = $runs | Where-Object { ([datetime]$_.createdAt).ToUniversalTime() -ge $started } | Select-Object -First 1
        if ($run) { return [long]$run.databaseId }
    }
    throw "the $Workflow run started on $Branch did not show up within 3 minutes"
}

function Get-Run([long]$Id) {
    Invoke-Gh run view $Id -R $Repo --json 'status,conclusion,url,attempt,jobs' | ConvertFrom-Json
}

function Wait-Run([long]$Id, [int]$AfterAttempt = 0) {
    while ($true) {
        $run = Get-Run $Id
        if (Test-RunDone $run -AfterAttempt $AfterAttempt) { return $run }
        $done = @($run.jobs | Where-Object status -eq 'completed').Count
        Write-Status "run $Id $($run.status): $done of $(@($run.jobs).Count) jobs done"
        Start-Sleep -Seconds $PollSeconds
    }
}

function Get-FailedJobs($Run) {
    foreach ($job in @($Run.jobs | Where-Object { $_.conclusion -in 'failure', 'timed_out', 'cancelled', 'startup_failure' })) {
        $read = Invoke-GhResult run view -R $Repo --job $job.databaseId --log-failed
        $failure = Get-JobFailure -Conclusion $job.conclusion -Log ($read.out -join "`n") -LogUnavailable:($read.exitCode -ne 0)
        [pscustomobject]@{
            id     = [long]$job.databaseId
            name   = $job.name
            kind   = $failure.kind
            tests  = @($failure.tests)
            errors = @($failure.errors | Select-Object -First 10)
        }
    }
}

if (-not $RunId) {
    $RunId = Start-ForkRun
    Write-Status "started run $RunId on $Branch"
}
$run = Wait-Run $RunId
$reruns = @()
if ($run.conclusion -ne 'success' -and -not $NoRerun) {
    $failed = @(Get-FailedJobs $run)
    $plan = Get-RerunPlan $failed
    $reruns = @($plan.jobs | ForEach-Object { [pscustomobject]@{ name = $_.name; kind = $_.kind } })
    if ($plan.mode -eq 'failed') {
        Write-Status "rerunning the failed jobs: $(($plan.jobs.name) -join ', ')"
        Invoke-Gh run rerun $RunId -R $Repo --failed | Out-Null
        Start-Sleep -Seconds 15
        $run = Wait-Run $RunId -AfterAttempt $run.attempt
    } elseif ($plan.mode -eq 'jobs') {
        foreach ($job in $plan.jobs) {
            Write-Status "rerunning $($job.name) ($($job.kind))"
            Invoke-Gh run rerun $RunId -R $Repo --job $job.id | Out-Null
            Start-Sleep -Seconds 15
            $run = Wait-Run $RunId -AfterAttempt $run.attempt
        }
    }
}
$failing = @()
if ($run.conclusion -ne 'success') { $failing = @(Get-FailedJobs $run | Select-Object name, kind, tests, errors) }
[pscustomobject]@{
    repo        = $Repo
    branch      = $Branch
    runId       = $RunId
    url         = $run.url
    attempt     = $run.attempt
    conclusion  = $run.conclusion
    reruns      = $reruns
    failingJobs = $failing
} | ConvertTo-Json -Depth 5
if ($run.conclusion -ne 'success') { exit 1 }
