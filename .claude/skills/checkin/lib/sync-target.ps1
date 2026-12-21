# The sync's target search: how far along upstream's main the fork's main can merge without a conflict
# and onto a commit whose upstream CI passed, and how far past the first conflict one stretch of it
# reaches. Reads git only (`git merge-tree --write-tree`, no checkout, no ref moves; the trees it writes
# are loose objects git's gc drops). Tested on a repository built in the test.

function Test-SyncMerge {
    # Whether $Commit merges into $Fork without conflict, and the conflicting files when it does not.
    param([Parameter(Mandatory)] [string] $Repo, [Parameter(Mandatory)] [string] $Fork, [Parameter(Mandatory)] [string] $Commit)
    $r = Invoke-NativeResult { git -C $Repo merge-tree --write-tree --name-only --no-messages $Fork $Commit }
    $code = $r.exitCode
    if ($code -gt 1) { throw "git merge-tree $Fork $Commit failed ($code): $($r.err)" }
    $files = @($r.out | Select-Object -Skip 1 | ForEach-Object { "$_".Trim() } | Where-Object { $_ } | Select-Object -Unique)
    [pscustomobject]@{ clean = ($code -eq 0); files = $files }
}

function Get-SyncCiConclusion {
    # A commit's upstream CI conclusion from a hashtable (hash -> conclusion) or a lookup scriptblock;
    # 'none' when there is none.
    param($CiConclusions, [string] $Hash)
    $c = if ($CiConclusions -is [scriptblock]) { & $CiConclusions $Hash } elseif ($CiConclusions) { $CiConclusions[$Hash] }
    if ($c) { [string]$c } else { 'none' }
}

function Find-SyncTarget {
    <#
    Candidates: the tips upstream's main was pushed to (with a CI run), after the merge base, oldest first.
    Each is merged with `git merge-tree`, one after another from the first, until the first that conflicts:
    a later commit can undo a conflict, so a bisection could name a later conflict than the first. That
    costs one merge-tree (about half a second) per clean candidate.

    target: the furthest commit before the first conflict whose CI passed, looked up from the furthest
    clean commit backwards. conflictTarget: past the first conflict, the scan goes on while each commit's
    merge conflicts in no file but the first conflict's (one conflict stretch), and takes the furthest of
    those whose CI passed, with the files its merge conflicts in: what the agent may resolve by a recorded
    decision (sync.ps1 -Target <hash> -AllowConflict). At most $MaxMerges merge-trees in all; cut says
    the scan stopped there.
    #>
    param(
        [Parameter(Mandatory)] [string] $Repo,
        [Parameter(Mandatory)] [string] $Fork,
        [string[]] $Candidates,
        $CiConclusions,
        [int] $MaxCiLookups = 40,
        [int] $MaxMerges = 400
    )
    $list = @($Candidates | Where-Object { $_ })
    $firstConflict = $null
    $cleanCount = 0
    $merges = 0
    $cut = $false
    for ($i = 0; $i -lt $list.Count; $i++) {
        if ($merges -ge $MaxMerges) { $cut = $true; break }
        $m = Test-SyncMerge $Repo $Fork $list[$i]; $merges++
        if (-not $m.clean) { $firstConflict = [pscustomobject]@{ hash = $list[$i]; files = @($m.files); index = $i }; break }
        $cleanCount = $i + 1
    }

    $checked = [Collections.Generic.List[object]]::new()
    $target = $null
    for ($i = $cleanCount - 1; $i -ge 0 -and $checked.Count -lt $MaxCiLookups; $i--) {
        $ci = Get-SyncCiConclusion $CiConclusions $list[$i]
        $checked.Add([pscustomobject]@{ hash = $list[$i]; ci = $ci })
        if ($ci -eq 'success') { $target = [pscustomobject]@{ hash = $list[$i]; ci = $ci }; break }
    }

    $conflictTarget = $null
    if ($firstConflict) {
        $stretch = [Collections.Generic.List[object]]::new()
        $stretch.Add([pscustomobject]@{ hash = $firstConflict.hash; files = $firstConflict.files })
        for ($i = $firstConflict.index + 1; $i -lt $list.Count; $i++) {
            if ($merges -ge $MaxMerges) { $cut = $true; break }
            $m = Test-SyncMerge $Repo $Fork $list[$i]; $merges++
            if (@($m.files | Where-Object { $firstConflict.files -notcontains $_ }).Count) { break }
            $stretch.Add([pscustomobject]@{ hash = $list[$i]; files = @($m.files) })
        }
        for ($i = $stretch.Count - 1; $i -ge 0; $i--) {
            $ci = Get-SyncCiConclusion $CiConclusions $stretch[$i].hash
            if ($ci -eq 'success') {
                $conflictTarget = [pscustomobject]@{ hash = $stretch[$i].hash; ci = $ci; files = @($stretch[$i].files) }
                break
            }
        }
    }

    [pscustomobject]@{
        candidates     = $list.Count
        cleanUpTo      = if ($cleanCount) { $list[$cleanCount - 1] } else { $null }
        target         = $target
        firstConflict  = if ($firstConflict) { [pscustomobject]@{ hash = $firstConflict.hash; files = $firstConflict.files } } else { $null }
        conflictTarget = $conflictTarget
        checked        = @($checked)
        merges         = $merges
        cut            = $cut
    }
}
