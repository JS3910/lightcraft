# Fetch for the tracking section: thin calls to git and gh that return raw facts.
# Reads only; the one change is `git fetch`, which updates remote-tracking refs.
# Not unit-tested: the first real check-in verifies them.

function Invoke-Native {
    # Runs a native command and throws if it fails, so a check-in never classifies half the facts.
    param([Parameter(Mandatory)] [scriptblock] $Command)
    $out = & $Command
    if ($LASTEXITCODE -ne 0) { throw "Failed ($LASTEXITCODE): $Command" }
    $out
}

function Get-ForkCheckout {
    # The main checkout of the repository at $From (a worktree shares its refs and worktree list).
    param([string] $From = (Get-Location).Path)
    $common = Invoke-Native { git -C $From rev-parse --path-format=absolute --git-common-dir }
    Split-Path ([string]$common).Trim()
}

function Update-ForkRemotes {
    param([Parameter(Mandatory)] [string] $Repo)
    Invoke-Native { git -C $Repo fetch --quiet origin } | Out-Null
    Invoke-Native { git -C $Repo fetch --quiet upstream } | Out-Null
}

function ConvertFrom-CommitLines {
    # Lines of "<hash>\t<subject>" or "<hash>\t<committed>\t<subject>" as commit facts.
    param([string[]] $Lines, [switch] $WithTime)
    foreach ($line in @($Lines | Where-Object { $_ })) {
        if ($WithTime) {
            $hash, $committed, $subject = $line -split "`t", 3
            [pscustomobject]@{ hash = $hash; committed = $committed; subject = $subject }
        } else {
            $hash, $subject = $line -split "`t", 2
            [pscustomobject]@{ hash = $hash; subject = $subject }
        }
    }
}

function Get-ForkCommitFacts {
    # Every fork commit on main (main less upstream's main), merges left out.
    param([Parameter(Mandatory)] [string] $Repo)
    $lines = Invoke-Native { git -C $Repo log --no-merges --format='%H%x09%cI%x09%s' upstream/main..main }
    @(ConvertFrom-CommitLines $lines -WithTime)
}

function Get-CommitsOutsideBothMains {
    param([string] $Repo, [string] $Rev, [int] $Max = 50)
    $lines = Invoke-Native { git -C $Repo log "--max-count=$Max" --format='%H%x09%s' $Rev --not main upstream/main }
    @(ConvertFrom-CommitLines $lines)
}

function Test-WorktreeDirty {
    param([string] $Path)
    if (-not $Path -or -not (Test-Path $Path)) { return $null }
    [bool](Invoke-Native { git -C $Path status --porcelain })
}

function Get-BranchFacts {
    # Local branches with their worktree, whether it has uncommitted changes, whether the branch
    # is pushed (has an upstream it is not ahead of), and its commits outside both mains.
    param([Parameter(Mandatory)] [string] $Repo)
    $lines = Invoke-Native {
        git -C $Repo for-each-ref refs/heads --format='%(refname:short)%09%(objectname)%09%(worktreepath)%09%(upstream:short)%09%(upstream:track)'
    }
    foreach ($line in @($lines | Where-Object { $_ })) {
        $name, $tip, $worktree, $upstreamRef, $track = $line -split "`t", 5
        $worktree = if ($worktree) { $worktree } else { $null }
        [pscustomobject]@{
            name     = $name
            tip      = $tip
            worktree = $worktree
            dirty    = Test-WorktreeDirty $worktree
            pushed   = [bool]$upstreamRef -and ($track -notmatch 'ahead|gone')
            commits  = @(Get-CommitsOutsideBothMains $Repo $name)
        }
    }
}

function Get-DetachedWorktreeFacts {
    param([Parameter(Mandatory)] [string] $Repo)
    $entries = (Invoke-Native { git -C $Repo worktree list --porcelain }) -join "`n" -split "`n`n"
    foreach ($entry in $entries) {
        if ($entry -notmatch '(?m)^detached$') { continue }
        $path = [regex]::Match($entry, '(?m)^worktree (.+)$').Groups[1].Value
        $head = [regex]::Match($entry, '(?m)^HEAD (\w+)$').Groups[1].Value
        [pscustomobject]@{
            path    = $path
            head    = $head
            dirty   = Test-WorktreeDirty $path
            commits = @(Get-CommitsOutsideBothMains $Repo $head)
        }
    }
}

function Get-ForkTicketFacts {
    # Every fork ticket, open and closed, with its body and comments joined as its text.
    param([Parameter(Mandatory)] [string] $Fork)
    $json = Invoke-Native { gh issue list -R $Fork --state all --limit 2000 --json number,title,state,labels,body,comments }
    foreach ($t in ($json | ConvertFrom-Json -DateKind String)) {
        [pscustomobject]@{
            number = $t.number
            title  = $t.title
            state  = $t.state
            labels = @($t.labels.name)
            text   = (@($t.body) + @($t.comments.body)) -join "`n`n"
        }
    }
}

function Get-UpstreamPullRequestFacts {
    # Our pull requests on upstream, any state, with the fork branch each one is made from.
    param([Parameter(Mandatory)] [string] $Upstream)
    $json = Invoke-Native { gh pr list -R $Upstream --author '@me' --state all --limit 1000 --json number,headRefName,state }
    @($json | ConvertFrom-Json -DateKind String)
}

function Get-TrackingFacts {
    param(
        [Parameter(Mandatory)] [string] $Repo,
        [Parameter(Mandatory)] [string] $Fork,
        [Parameter(Mandatory)] [string] $Upstream
    )
    [pscustomobject]@{
        forkCommits          = @(Get-ForkCommitFacts $Repo)
        tickets              = @(Get-ForkTicketFacts $Fork)
        branches             = @(Get-BranchFacts $Repo)
        detachedWorktrees    = @(Get-DetachedWorktreeFacts $Repo)
        upstreamPullRequests = @(Get-UpstreamPullRequestFacts $Upstream)
    }
}
