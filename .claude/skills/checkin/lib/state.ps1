# The state file and the saved report. Every path is a parameter, so tests use a temp folder.
# State: { lastCheckin: <ISO time of the last completed check-in>, sync: <the sync in progress, or null>,
# failedSync: <the target of the last sync whose CI failed, or null> }.
# A run: { digest: <stamp>.digest.json, report: <stamp>.md }, side by side in the log folder.

function Read-CheckinState {
    param([Parameter(Mandatory)] [string] $Path)
    if (-not (Test-Path $Path)) { return [pscustomobject]@{ lastCheckin = $null; sync = $null; failedSync = $null } }
    $state = Get-Content $Path -Raw | ConvertFrom-Json -DateKind String
    foreach ($key in 'lastCheckin', 'sync', 'failedSync') {
        if (-not ($state.PSObject.Properties.Name -contains $key)) { $state | Add-Member $key $null }
    }
    $state
}

function Write-CheckinState {
    # Written whole to a temp file first, so an interrupted write leaves the old state.
    param([Parameter(Mandatory)] [string] $Path, [Parameter(Mandatory)] $State)
    New-Item -ItemType Directory -Force (Split-Path $Path) | Out-Null
    $tmp = "$Path.tmp"
    $State | ConvertTo-Json -Depth 20 | Set-Content -Path $tmp -Encoding utf8
    Move-Item -Force $tmp $Path
}

function Get-CheckinRun {
    # The run a digest file belongs to: the digest and, beside it, the report the agent writes.
    param([Parameter(Mandatory)] [string] $DigestPath)
    [pscustomobject]@{
        digest = $DigestPath
        report = $DigestPath -replace '\.digest\.json$', '.md'
    }
}

function Save-CheckinDigest {
    # Saves the digest as <yyyy-MM-dd-HHmm>.digest.json, stamped with the time its facts were gathered.
    param([Parameter(Mandatory)] $Digest, [Parameter(Mandatory)] [string] $LogDir)
    New-Item -ItemType Directory -Force $LogDir | Out-Null
    $stamp = (ConvertTo-Instant $Digest.now).ToLocalTime().ToString('yyyy-MM-dd-HHmm', [Globalization.CultureInfo]::InvariantCulture)
    $path = Join-Path $LogDir "$stamp.digest.json"
    $Digest | ConvertTo-Json -Depth 20 | Set-Content -Path $path -Encoding utf8
    Get-CheckinRun -DigestPath $path
}

function Complete-Checkin {
    # Once the agent has saved the report: append the digest to it, then record the time the facts
    # were gathered as the last check-in. Without a saved report the state stays as it was.
    param([Parameter(Mandatory)] [string] $StatePath, [Parameter(Mandatory)] $Run)
    if (-not (Test-Path $Run.report) -or -not (Get-Content $Run.report -Raw).Trim()) {
        throw "The report $($Run.report) is not saved yet; the last check-in stays as it was."
    }
    $json = Get-Content $Run.digest -Raw
    $digest = $json | ConvertFrom-Json -DateKind String
    if (-not ((Get-Content $Run.report -Raw) -match '(?m)^## Digest$')) {
        Add-Content -Path $Run.report -Encoding utf8 -Value "`n## Digest`n`n``````json`n$($json.TrimEnd())`n```````n"
    }
    $state = Read-CheckinState -Path $StatePath
    $state.lastCheckin = $digest.now
    Write-CheckinState -Path $StatePath -State $state
}
