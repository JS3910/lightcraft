# Fetch for the tracking section: thin calls to git and gh that return raw facts.
# Reads only; the one change is `git fetch`, which updates remote-tracking refs.
# Not unit-tested: the first real check-in verifies them. Uses Invoke-Native (native.ps1).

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
    foreach ($b in @(Get-LocalBranchList $Repo)) {
        [pscustomobject]@{
            name     = $b.name
            tip      = $b.tip
            worktree = $b.worktree
            dirty    = Test-WorktreeDirty $b.worktree
            pushed   = [bool]$b.upstream -and ($b.track -notmatch 'ahead|gone')
            commits  = @(Get-CommitsOutsideBothMains $Repo $b.name)
        }
    }
}

function Get-DetachedWorktreeFacts {
    param([Parameter(Mandatory)] [string] $Repo)
    foreach ($w in @(Get-WorktreeList $Repo | Where-Object detached)) {
        [pscustomobject]@{
            path    = $w.path
            head    = $w.head
            dirty   = Test-WorktreeDirty $w.path
            commits = @(Get-CommitsOutsideBothMains $Repo $w.head)
        }
    }
}

function Get-ForkTicketFacts {
    # Every fork ticket, open and closed, with its body and comments joined as its text, and why it
    # closed (stateReason: COMPLETED or NOT_PLANNED).
    param([Parameter(Mandatory)] [string] $Fork)
    $json = Invoke-Native { gh issue list -R $Fork --state all --limit 2000 --json number,title,state,stateReason,labels,body,comments }
    foreach ($t in (($json -join "`n") | ConvertFrom-Json -DateKind String)) {
        [pscustomobject]@{
            number      = $t.number
            title       = $t.title
            state       = $t.state
            stateReason = [string]$t.stateReason
            labels      = @($t.labels.name)
            text        = (@($t.body) + @($t.comments.body)) -join "`n`n"
        }
    }
}

function Get-TrackingFacts {
    param(
        [Parameter(Mandatory)] [string] $Repo,
        [Parameter(Mandatory)] [string] $Fork,
        # Our upstream pull requests (Get-OurUpstreamPullRequests), with the fork branch each is made from.
        [AllowEmptyCollection()] $OurPullRequests = @()
    )
    [pscustomobject]@{
        forkCommits          = @(Get-ForkCommitFacts $Repo)
        tickets              = @(Get-ForkTicketFacts $Fork)
        branches             = @(Get-BranchFacts $Repo)
        detachedWorktrees    = @(Get-DetachedWorktreeFacts $Repo)
        upstreamPullRequests = @($OurPullRequests | ForEach-Object { [pscustomobject]@{ number = $_.number; headRefName = $_.headRefName; state = $_.state } })
    }
}
