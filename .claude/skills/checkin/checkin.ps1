<#
.SYNOPSIS
    The /checkin gather script: fetch the facts, classify them into the digest, save and print it.

.DESCRIPTION
    Gather (no -Complete): fetches facts with git and gh, classifies them into the digest, saves it
    as <LogDir>\<yyyy-MM-dd-HHmm>.digest.json and prints it as JSON. It changes nothing on GitHub,
    in git (apart from `git fetch`) or in files, apart from that digest.

    Complete (-Complete <digest path>): once the agent has saved the report beside the digest
    (<stamp>.md), appends the digest to it and records the digest's time as the last check-in.
    A check-in that never completes leaves the last check-in as it was.

    -NoSave gathers and prints the digest without saving it: a check that the agent's acting
    worked, which leaves no run behind.

.EXAMPLE
    & .claude\skills\checkin\checkin.ps1
    & .claude\skills\checkin\checkin.ps1 -Complete C:\Code\lightcraft-work\logs\checkin\2026-12-21-1200.digest.json
#>
param(
    [string] $Complete,
    [switch] $NoSave,
    [string] $StatePath = 'C:\Code\lightcraft-work\checkin\state.json',
    [string] $LogDir = 'C:\Code\lightcraft-work\logs\checkin',
    [string] $Repo,
    [string] $Fork = 'JS3910/lightcraft',
    [string] $Upstream = 'storytold/lightcraft'
)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot/lib/load.ps1"

if ($Complete) {
    $run = Get-CheckinRun -DigestPath $Complete
    Complete-Checkin -StatePath $StatePath -Run $run
    Write-Host "Check-in complete. Last check-in: $((Read-CheckinState -Path $StatePath).lastCheckin)"
    Write-Host "Report: $($run.report)"
    return
}

if (-not $Repo) { $Repo = Get-ForkCheckout }
$now = [DateTimeOffset]::Now
Update-ForkRemotes -Repo $Repo
$facts = Get-TrackingFacts -Repo $Repo -Fork $Fork -Upstream $Upstream
$facts | Add-Member pullRequests (Get-PullRequestFacts -Upstream $Upstream)
$facts | Add-Member claims (Get-ClaimsFacts -Upstream $Upstream -Tickets $facts.tickets)
$facts | Add-Member divergences (Get-DivergenceFacts -Tickets $facts.tickets -Upstream $Upstream)
$facts | Add-Member activity (Get-ActivityFacts -Repo $Repo -Upstream $Upstream -Facts $facts -Now $now -Since (Get-CheckinSpan -State (Read-CheckinState -Path $StatePath) -Now $now).upstreamSince)
$facts | Add-Member contribute (Get-ContributeFacts -Upstream $Upstream)
$facts | Add-Member cleanup (Get-CleanupFacts -Repo $Repo -Fork $Fork -Upstream $Upstream)
$facts | Add-Member sync (Get-SyncFacts -Repo $Repo -Upstream $Upstream -Fork $Fork -State (Read-CheckinState -Path $StatePath))
$state = Read-CheckinState -Path $StatePath
$digest = New-CheckinDigest -Facts $facts -State $state -Now $now
if ($NoSave) { $digest | ConvertTo-Json -Depth 20; return }
$run = Save-CheckinDigest -Digest $digest -LogDir $LogDir

Write-Host "Digest: $($run.digest)"
Write-Host "Report: $($run.report)  (write it, then run: checkin.ps1 -Complete '$($run.digest)')"
$digest | ConvertTo-Json -Depth 20
