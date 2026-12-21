# The sync's target search: how far along upstream's main the fork's main can merge without a conflict
# and onto a commit whose upstream CI passed. Reads git only (`git merge-tree --write-tree`, no checkout,
# no ref moves; the trees it writes are loose objects git's gc drops). Tested on a repository built in the test.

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
    Candidates: upstream main's commits after the merge base, oldest first. The first conflict is found by
    bisection, which takes "merges cleanly" to hold for a stretch from the merge base and stop at the first
    conflicting commit (a later commit rarely undoes a conflict); a long gap then costs a dozen merge-trees
    instead of one per commit. The target is the furthest commit before the first conflict whose CI passed,
    looked up from the furthest clean commit backwards, stopping at the first that passed.
    #>
    param(
        [Parameter(Mandatory)] [string] $Repo,
        [Parameter(Mandatory)] [string] $Fork,
        [string[]] $Candidates,
        $CiConclusions,
        [int] $MaxCiLookups = 40
    )
    $list = @($Candidates | Where-Object { $_ })
    $firstConflict = $null
    $cleanCount = $list.Count
    if ($list.Count) {
        $tip = Test-SyncMerge $Repo $Fork $list[-1]
        if (-not $tip.clean) {
            # Invariant: every index below $lo is clean, $hi conflicts.
            $lo = 0; $hi = $list.Count - 1; $hiFiles = $tip.files
            while ($lo -lt $hi) {
                $mid = [int][math]::Floor(($lo + $hi) / 2)
                $m = Test-SyncMerge $Repo $Fork $list[$mid]
                if ($m.clean) { $lo = $mid + 1 } else { $hi = $mid; $hiFiles = $m.files }
            }
            $cleanCount = $hi
            $firstConflict = [pscustomobject]@{ hash = $list[$hi]; files = @($hiFiles) }
        }
    }
    $checked = [Collections.Generic.List[object]]::new()
    $target = $null
    for ($i = $cleanCount - 1; $i -ge 0 -and $checked.Count -lt $MaxCiLookups; $i--) {
        $ci = Get-SyncCiConclusion $CiConclusions $list[$i]
        $checked.Add([pscustomobject]@{ hash = $list[$i]; ci = $ci })
        if ($ci -eq 'success') { $target = [pscustomobject]@{ hash = $list[$i]; ci = $ci }; break }
    }
    [pscustomobject]@{
        candidates    = $list.Count
        cleanUpTo     = if ($cleanCount) { $list[$cleanCount - 1] } else { $null }
        target        = $target
        firstConflict = $firstConflict
        checked       = @($checked)
    }
}
