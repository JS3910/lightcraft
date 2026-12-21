# The cleanup section: finished worktrees, branches and loose logs the check-in tidies away.
# Pure: raw facts in, digest section out. Uses common.ps1.
# Facts: workFolder, mainCheckout, worktrees, branches, pullRequests, looseLogs (fetch-cleanup.ps1).

function Test-CleanupProtected {
    # Branches and worktrees clean-up never touches: main, the fork's agent files, the /checkin work.
    param([string]$Name, [string[]]$ProtectedNames, [string[]]$ProtectedPrefixes)
    if (-not $Name) { return $false }
    if ($ProtectedNames -contains $Name) { return $true }
    foreach ($p in $ProtectedPrefixes) { if ($Name.StartsWith($p)) { return $true } }
    $false
}

function Test-OpenPullRequestOn {
    param([string]$Branch, $PullRequests)
    if (-not $Branch) { return $false }
    [bool]@($PullRequests | Where-Object { $_.headRefName -eq $Branch -and $_.state -eq 'OPEN' }).Count
}

function Get-WorktreeKeepReasons {
    # Why a worktree stays; none means it is a clean-up candidate.
    param($Worktree, $Facts, [DateTimeOffset]$Now, [int]$RecentHours, [string[]]$ProtectedNames, [string[]]$ProtectedPrefixes)
    $cut = $Now.AddHours(-$RecentHours)
    $folder = Split-Path $Worktree.path -Leaf
    if ((Test-CleanupProtected $Worktree.branch $ProtectedNames $ProtectedPrefixes) -or
        (Test-CleanupProtected $folder @() $ProtectedPrefixes)) { 'protected' }
    if ((ConvertTo-Instant $Worktree.created) -gt $cut -or (ConvertTo-Instant $Worktree.lastWrite) -gt $cut) { 'recent' }
    if ($Worktree.running) { 'running' }
    if ($Worktree.dirty -ne $false) { 'dirty' }
    if ([int]$Worktree.aheadOfMain -gt 0) { 'aheadOfMain' }
    if (Test-OpenPullRequestOn $Worktree.branch $Facts.pullRequests) { 'openPullRequest' }
}

function Get-CleanupWorktreeItems {
    param($Facts, [DateTimeOffset]$Now, [int]$RecentHours, [string[]]$ProtectedNames, [string[]]$ProtectedPrefixes)
    foreach ($w in @($Facts.worktrees)) {
        if ($w.path -eq $Facts.mainCheckout) { continue }
        $reasons = @(Get-WorktreeKeepReasons $w $Facts $Now $RecentHours $ProtectedNames $ProtectedPrefixes)
        if ($reasons.Count) {
            New-DigestItem 'cleanupKept' 'count' @{ what = 'worktree'; path = $w.path; branch = $w.branch; reasons = $reasons }
        } else {
            New-DigestItem 'cleanupCandidate' 'act' @{ what = 'worktree'; path = $w.path; branch = $w.branch; head = $w.head }
        }
    }
}

function Get-CleanupBranchItems {
    # A branch goes after its worktree, when the worktree is a candidate; a branch without one goes
    # when it holds nothing main lacks and has no open pull request. Kept branches are not listed:
    # most hold work outside main, which the tracking section reports.
    param($Facts, $WorktreeItems, [string[]]$ProtectedNames, [string[]]$ProtectedPrefixes)
    $goingWorktrees = @($WorktreeItems | Where-Object kind -eq 'cleanupCandidate' | ForEach-Object { $_.facts.path })
    foreach ($b in @($Facts.branches)) {
        if (Test-CleanupProtected $b.name $ProtectedNames $ProtectedPrefixes) { continue }
        if ($b.worktree) {
            if ($goingWorktrees -notcontains $b.worktree) { continue }
        } elseif ([int]$b.aheadOfMain -gt 0 -or (Test-OpenPullRequestOn $b.name $Facts.pullRequests)) {
            continue
        }
        New-DigestItem 'cleanupCandidate' 'act' @{ what = 'branch'; name = $b.name; tip = $b.tip; afterWorktree = $b.worktree }
    }
}

function Get-CompactName {
    param([string]$Name)
    ($Name.ToLowerInvariant() -replace '[^a-z0-9]', '')
}

function Test-Subsequence {
    # Whether every letter of $Short appears in $Long in order (pr-nametile in pr-name-on-tile).
    param([string]$Short, [string]$Long)
    $i = 0
    foreach ($ch in $Long.ToCharArray()) {
        if ($i -lt $Short.Length -and $Short[$i] -eq $ch) { $i++ }
    }
    $i -eq $Short.Length
}

function Get-LogOwners {
    # What a log can belong to: each worktree (named by its folder) and each pull request's branch.
    param($Facts)
    $owners = [Collections.Generic.List[object]]::new()
    foreach ($w in @($Facts.worktrees)) {
        if ($w.path -eq $Facts.mainCheckout) { continue }
        $folder = Split-Path $w.path -Leaf
        $owners.Add([pscustomobject]@{ folder = $folder; branch = $w.branch; names = @((Get-CompactName $folder), (Get-CompactName $w.branch)) })
    }
    foreach ($pr in @($Facts.pullRequests | Where-Object headRefName)) {
        if (@($owners | Where-Object branch -eq $pr.headRefName).Count) { continue }
        $owners.Add([pscustomobject]@{ folder = ($pr.headRefName -replace '[\\/]', '-'); branch = $pr.headRefName; names = @(Get-CompactName $pr.headRefName) })
    }
    $owners
}

function Find-LogOwner {
    # The one worktree or branch a log's name points to: the longest leading part of its name
    # (pr-cardrename of pr-cardrename-checks) that one owner's name holds, in order. Several
    # owners: the one whose name starts with it, else none, rather than a guess.
    param([string]$Stem, $Owners, [int]$MinLength = 6)
    $parts = @($Stem -split '[-_.]' | Where-Object { $_ })
    for ($n = $parts.Count; $n -ge 1; $n--) {
        $key = Get-CompactName ($parts[0..($n - 1)] -join '')
        if ($key.Length -lt $MinLength) { break }
        $hits = @($Owners | Where-Object { $o = $_; @($o.names | Where-Object { $_ -and (Test-Subsequence $key $_) }).Count })
        if ($hits.Count -gt 1) { $hits = @($hits | Where-Object { @($_.names | Where-Object { $_ -and $_.StartsWith($key) }).Count }) }
        if ($hits.Count -eq 1) { return $hits[0] }
        if ($hits.Count -gt 1) { return $null }
    }
    $null
}

function Get-LogPullRequests {
    # The pull requests a log belongs to: by a number in its name (pr3315, timing-5464), else by its owner's branch.
    param([string]$Stem, $Owner, $PullRequests)
    $numbers = @([regex]::Matches($Stem, '(?<![0-9])[0-9]{3,6}(?![0-9])') | ForEach-Object { [int]$_.Value })
    $byNumber = @($PullRequests | Where-Object { $numbers -contains [int]$_.number -and $_.isPullRequest -ne $false })
    if ($byNumber.Count) { return $byNumber }
    if ($Owner -and $Owner.branch) { return @($PullRequests | Where-Object headRefName -eq $Owner.branch) }
    @()
}

function Get-CleanupLogItems {
    # A log of pull requests that all merged or closed is deleted; any other loose log moves into
    # <work folder>/logs/<worktree>, or logs/unsorted when nothing owns it. A recent log stays.
    param($Facts, [DateTimeOffset]$Now, [int]$RecentHours)
    $cut = $Now.AddHours(-$RecentHours)
    $owners = Get-LogOwners $Facts
    $logs = ($Facts.workFolder -replace '[\\/]+$', '') + '/logs'
    foreach ($log in @($Facts.looseLogs)) {
        if ((ConvertTo-Instant $log.lastWrite) -gt $cut) {
            New-DigestItem 'cleanupKept' 'count' @{ what = 'log'; name = $log.name; path = $log.path; reasons = @('recent') }
            continue
        }
        $stem = [IO.Path]::GetFileNameWithoutExtension($log.name)
        $owner = Find-LogOwner $stem $owners
        $prs = @(Get-LogPullRequests $stem $owner $Facts.pullRequests)
        $refs = @($prs | ForEach-Object { [pscustomobject]@{ repo = $_.repo; number = $_.number; state = $_.state } })
        if ($prs.Count -and -not @($prs | Where-Object state -eq 'OPEN').Count) {
            New-DigestItem 'cleanupCandidate' 'act' @{ what = 'log'; name = $log.name; path = $log.path; action = 'delete'; pullRequests = $refs }
            continue
        }
        $folder = if ($owner) { $owner.folder } else { 'unsorted' }
        New-DigestItem 'cleanupCandidate' 'act' @{
            what = 'log'; name = $log.name; path = $log.path; action = 'move'; to = "$logs/$folder"; pullRequests = $refs
        }
    }
}

function Get-CleanupSection {
    param(
        # The check-in's facts, like every other section; this one reads facts.cleanup.
        [Parameter(Mandatory)] $Facts,
        [Parameter(Mandatory)] [DateTimeOffset] $Now,
        # Nothing touched more recently than this is removed: another session may still use it.
        [int] $RecentHours = 24,
        [string[]] $ProtectedNames = @('main', 'agent-local'),
        [string[]] $ProtectedPrefixes = @('checkin', 'sync/')
    )
    $Facts = if ($Facts.PSObject.Properties.Name -contains 'cleanup') { $Facts.cleanup }
    if (-not $Facts) { return New-DigestSection @() }
    $worktrees = @(Get-CleanupWorktreeItems $Facts $Now $RecentHours $ProtectedNames $ProtectedPrefixes)
    New-DigestSection @(
        $worktrees
        Get-CleanupBranchItems $Facts $worktrees $ProtectedNames $ProtectedPrefixes
        Get-CleanupLogItems $Facts $Now $RecentHours
    )
}
