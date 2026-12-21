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

function Get-LocalBranchList {
    # Every local branch: name, tip, the worktree that has it checked out (slash path, or null), its
    # upstream branch and how it tracks it ("[ahead 1]", "[gone]").
    param([Parameter(Mandatory)] [string] $Repo)
    $lines = Invoke-Native {
        git -C $Repo for-each-ref refs/heads --format='%(refname:short)%09%(objectname)%09%(worktreepath)%09%(upstream:short)%09%(upstream:track)'
    }
    foreach ($line in @($lines | Where-Object { $_ })) {
        $name, $tip, $worktree, $upstreamRef, $track = $line -split "`t", 5
        [pscustomobject]@{
            name     = $name
            tip      = $tip
            worktree = if ($worktree) { ConvertTo-SlashPath $worktree } else { $null }
            upstream = $upstreamRef
            track    = $track
        }
    }
}

function Get-WorktreeList {
    # Every worktree git knows: path (slash path), head, branch (null when detached), detached.
    param([Parameter(Mandatory)] [string] $Repo)
    $entries = (Invoke-Native { git -C $Repo worktree list --porcelain }) -join "`n" -split "`n`n"
    foreach ($entry in @($entries | Where-Object { $_.Trim() })) {
        $path = [regex]::Match($entry, '(?m)^worktree (.+)$').Groups[1].Value
        if (-not $path) { continue }
        $branch = [regex]::Match($entry, '(?m)^branch refs/heads/(.+)$').Groups[1].Value
        [pscustomobject]@{
            path     = ConvertTo-SlashPath $path
            head     = [regex]::Match($entry, '(?m)^HEAD (\w+)$').Groups[1].Value
            branch   = if ($branch) { $branch } else { $null }
            detached = $entry -match '(?m)^detached$'
        }
    }
}

function Get-RunningCommandLines {
    # The command lines and executables of every process, for Test-RunningFrom.
    @(Get-CimInstance Win32_Process | ForEach-Object { ConvertTo-SlashPath "$($_.ExecutablePath) $($_.CommandLine)" } |
        Where-Object { $_ })
}

function Get-GitHubLogin {
    # The login gh is signed in as: the one that counts as ours upstream.
    ([string](Invoke-Native { gh api user --jq .login })).Trim()
}

function Get-OurUpstreamPullRequests {
    # Our pull requests on upstream, any state, read once per check-in for every section that needs them.
    param([Parameter(Mandatory)] [string] $Upstream)
    $json = Invoke-Native {
        gh pr list -R $Upstream --author '@me' --state all --limit 1000 --json 'number,title,url,state,isDraft,author,createdAt,closedAt,mergedAt,body,headRefName'
    }
    @(($json -join "`n") | ConvertFrom-Json -DateKind String)
}

function Get-UpstreamItemFacts {
    # Every upstream issue and pull request, any state, read once per check-in (about 35 s): number, title,
    # state, isPullRequest, author, authorIsBot, createdAt, updatedAt. Contribute searches their titles;
    # activity takes those updated in its span.
    param([Parameter(Mandatory)] [string] $Upstream, [int] $Limit = 50000)
    $fields = 'number,title,state,author,createdAt,updatedAt'
    $issues = Invoke-Native { gh issue list -R $Upstream --state all --limit $Limit --json $fields }
    $pulls = Invoke-Native { gh pr list -R $Upstream --state all --limit $Limit --json $fields }
    foreach ($set in @(@{ json = $issues; pr = $false }, @{ json = $pulls; pr = $true })) {
        foreach ($i in (($set.json -join "`n") | ConvertFrom-Json -DateKind String)) {
            [pscustomobject]@{
                number = $i.number; title = $i.title; state = $i.state; isPullRequest = $set.pr
                author = [string]$i.author.login; authorIsBot = [bool]$i.author.is_bot
                createdAt = $i.createdAt; updatedAt = $i.updatedAt
            }
        }
    }
}

# What gh says when an issue, pull request or run does not exist.
$script:GhNotFound = 'HTTP 404|Could not resolve to'
