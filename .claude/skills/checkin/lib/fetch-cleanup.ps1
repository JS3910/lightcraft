# Fetch for the cleanup section: thin calls to git, gh and the file system that return raw facts.
# Reads only. Uses native.ps1 (Invoke-Native, Get-RevCount, Get-WorktreeList, Get-LocalBranchList)
# and Test-WorktreeDirty (fetch-tracking.ps1). Not unit-tested: the first real check-in verifies them.

function Get-CleanupWorktreeFacts {
    # Every worktree whose folder exists (git worktree prune drops the rest), with its branch, how far
    # it is ahead of main, whether it has uncommitted changes, its folder's times, and whether a
    # process runs from it. Times are read before `git status`, which can touch the folder.
    param([Parameter(Mandatory)] [string] $Repo, [string[]] $Running)
    foreach ($w in @(Get-WorktreeList $Repo)) {
        if (-not (Test-Path $w.path)) { continue }
        $item = Get-Item -LiteralPath $w.path -Force
        [pscustomobject]@{
            path        = $w.path
            branch      = $w.branch
            head        = $w.head
            created     = ConvertTo-IsoTime ([DateTimeOffset]$item.CreationTime)
            lastWrite   = ConvertTo-IsoTime ([DateTimeOffset]$item.LastWriteTime)
            running     = Test-RunningFrom $w.path $Running
            aheadOfMain = Get-RevCount $Repo "main..$($w.head)"
            dirty       = Test-WorktreeDirty $w.path
        }
    }
}

function Get-CleanupBranchFacts {
    param([Parameter(Mandatory)] [string] $Repo)
    foreach ($b in @(Get-LocalBranchList $Repo)) {
        [pscustomobject]@{
            name        = $b.name
            tip         = $b.tip
            worktree    = $b.worktree
            aheadOfMain = Get-RevCount $Repo "main..$($b.tip)"
        }
    }
}

function Get-LooseLogFacts {
    # Log-like files loose in the work folder's root. Notes (*.md) and scripts are not logs.
    param([Parameter(Mandatory)] [string] $WorkFolder, [string[]] $Extensions = @('.log', '.err', '.out', '.diff'))
    foreach ($f in @(Get-ChildItem -LiteralPath $WorkFolder -File -Force | Where-Object { $Extensions -contains $_.Extension.ToLowerInvariant() })) {
        [pscustomobject]@{
            name      = $f.Name
            path      = ConvertTo-SlashPath $f.FullName
            lastWrite = ConvertTo-IsoTime ([DateTimeOffset]$f.LastWriteTime)
        }
    }
}

function Get-UpstreamItemState {
    # An upstream issue or pull request by number, or nothing when there is none. Any other failure
    # (auth, network) throws: a log must not be judged by a state that was never read.
    param([string] $Upstream, [int] $Number)
    $json = Invoke-Native { gh api "repos/$Upstream/issues/$Number" } -NotFound $script:GhNotFound
    if (-not $json) { return }
    $i = ($json -join "`n") | ConvertFrom-Json -DateKind String
    $isPr = $null -ne $i.pull_request
    $state = if ($isPr -and $i.pull_request.merged_at) { 'MERGED' } else { ([string]$i.state).ToUpperInvariant() }
    [pscustomobject]@{ repo = $Upstream; number = $Number; headRefName = $null; state = $state; isPullRequest = $isPr }
}

function Get-CleanupPullRequestFacts {
    # Our pull requests on upstream and on the fork, any state, plus any upstream number a loose
    # log's name holds (pr3315.diff), so a log of someone else's pull request is judged too.
    param([string] $Fork, [string] $Upstream, $LooseLogs, [AllowEmptyCollection()] $OurPullRequests = @())
    $prs = [Collections.Generic.List[object]]::new()
    foreach ($pr in @($OurPullRequests)) {
        $prs.Add([pscustomobject]@{ repo = $Upstream; number = $pr.number; headRefName = $pr.headRefName; state = $pr.state; isPullRequest = $true })
    }
    $json = Invoke-Native { gh pr list -R $Fork --state all --limit 1000 --json number,headRefName,state }
    foreach ($pr in @(($json -join "`n") | ConvertFrom-Json -DateKind String)) {
        $prs.Add([pscustomobject]@{ repo = $Fork; number = $pr.number; headRefName = $pr.headRefName; state = $pr.state; isPullRequest = $true })
    }
    $known = @($prs.number)
    $numbers = @($LooseLogs | ForEach-Object {
            [regex]::Matches([IO.Path]::GetFileNameWithoutExtension($_.name), '(?<![0-9])[0-9]{3,6}(?![0-9])') | ForEach-Object { [int]$_.Value }
        } | Sort-Object -Unique)
    foreach ($n in $numbers) {
        if ($known -contains $n) { continue }
        $item = Get-UpstreamItemState $Upstream $n
        if ($item) { $prs.Add($item) }
    }
    @($prs)
}

function Get-CleanupFacts {
    param(
        [Parameter(Mandatory)] [string] $Repo,
        [Parameter(Mandatory)] [string] $Fork,
        [Parameter(Mandatory)] [string] $Upstream,
        [AllowEmptyCollection()] $OurPullRequests = @(),
        [string] $WorkFolder = 'C:\Code\lightcraft-work'
    )
    $running = Get-RunningCommandLines
    $logs = @(Get-LooseLogFacts $WorkFolder)
    [pscustomobject]@{
        workFolder   = ConvertTo-SlashPath $WorkFolder
        mainCheckout = ConvertTo-SlashPath $Repo
        worktrees    = @(Get-CleanupWorktreeFacts $Repo $running)
        branches     = @(Get-CleanupBranchFacts $Repo)
        pullRequests = @(Get-CleanupPullRequestFacts $Fork $Upstream $logs $OurPullRequests)
        looseLogs    = $logs
    }
}
