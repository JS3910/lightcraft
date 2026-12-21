# The one way the scripts run git and gh: stdout is the data, stderr only goes into the error message,
# so a warning on stderr never mixes into what is parsed. Not unit-tested apart from what the sync tests run.

function Invoke-NativeResult {
    # Runs a native command and returns { exitCode, out (stdout lines), err (stderr as one line) }; never throws.
    param([Parameter(Mandatory)] [scriptblock] $Command)
    $errors = [Collections.Generic.List[string]]::new()
    $out = @(& $Command 2>&1 | ForEach-Object {
            if ($_ -is [Management.Automation.ErrorRecord]) { $errors.Add("$_") } else { $_ }
        })
    [pscustomobject]@{ exitCode = $LASTEXITCODE; out = $out; err = ($errors -join ' ').Trim() }
}

function Invoke-Native {
    # Runs a native command and returns its stdout; throws if it fails, so a check-in never classifies
    # half the facts. -NotFound: a failure whose stderr matches it (the item does not exist: HTTP 404,
    # "Could not resolve to ...") returns $null instead; any other failure (auth, network) still throws.
    param([Parameter(Mandatory)] [scriptblock] $Command, [string] $NotFound)
    $r = Invoke-NativeResult $Command
    if ($r.exitCode -ne 0) {
        if ($NotFound -and $r.err -match $NotFound) { return $null }
        throw "Failed ($($r.exitCode)): $($Command.ToString().Trim()): $($r.err)"
    }
    $r.out
}

function Get-RevCount {
    # The number of commits in a git range ("main..upstream/main", or several revs with --not).
    param([Parameter(Mandatory)] [string] $Repo, [Parameter(Mandatory)] [string[]] $Range)
    [int]([string](Invoke-Native { git -C $Repo rev-list --count @Range })).Trim()
}

# What gh says when an issue, pull request or run does not exist.
$script:GhNotFound = 'HTTP 404|Could not resolve to'
