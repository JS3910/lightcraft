# The sync's target search: the newest commit of upstream's main whose CI passed, with the files its merge
# into the fork's main conflicts in, and how far main could go without a conflict. Reads git only (`git merge-tree --write-tree`, no checkout, no ref moves; the trees it writes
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

function Find-SyncPassing {
    # The last of $List whose CI passed, from the end backwards; each one looked at goes into $Checked.
    param([string[]] $List, $CiConclusions, [int] $MaxCiLookups, $Checked)
    for ($i = $List.Count - 1; $i -ge 0 -and $List.Count - $i -le $MaxCiLookups; $i--) {
        $ci = Get-SyncCiConclusion $CiConclusions $List[$i]
        if ($null -ne $Checked) { $Checked.Add([pscustomobject]@{ hash = $List[$i]; ci = $ci }) }
        if ($ci -eq 'success') { return $List[$i] }
    }
}

function Find-SyncTarget {
    <#
    Candidates: the tips upstream's main was pushed to (with a CI run), after the merge base, oldest first.

    target: the newest one whose CI passed, with the files its merge into $Fork conflicts in (none: a clean
    merge). A conflict never makes the target an earlier one: the sync brings the fork level with upstream,
    and the agent resolves the files by the recorded decisions (sync.ps1 -Target <hash> -AllowConflict).

    fallback: only when the target conflicts, the furthest commit with passing CI before the first conflict,
    for a conflict that has to wait for a new decision. Each candidate is merged with `git merge-tree` from
    the first on, not by bisection, since a later commit can undo a conflict: about half a second each, at
    most $MaxMerges; cut says the scan stopped there.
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
    $checked = [Collections.Generic.List[object]]::new()
    $hash = Find-SyncPassing $list $CiConclusions $MaxCiLookups $checked
    $target = $null
    $fallback = $null
    $cut = $false
    if ($hash) {
        $target = [pscustomobject]@{ hash = $hash; files = @((Test-SyncMerge $Repo $Fork $hash).files) }
        if ($target.files.Count) {
            $clean = 0
            while ($clean -lt $list.Count -and -not $cut) {
                if ($clean -ge $MaxMerges) { $cut = $true }
                elseif (-not (Test-SyncMerge $Repo $Fork $list[$clean]).clean) { break }
                else { $clean++ }
            }
            $before = Find-SyncPassing @($list | Select-Object -First $clean) $CiConclusions $MaxCiLookups
            if ($before) { $fallback = [pscustomobject]@{ hash = $before } }
        }
    }
    [pscustomobject]@{ candidates = $list.Count; target = $target; fallback = $fallback; checked = @($checked); cut = $cut }
}
