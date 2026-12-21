# Shapes every section shares. Pure.

function ConvertTo-Instant {
    # An ISO time (string, DateTime or DateTimeOffset) as a DateTimeOffset.
    param($Value)
    if ($Value -is [DateTimeOffset]) { return $Value }
    if ($Value -is [DateTime]) { return [DateTimeOffset]$Value }
    [DateTimeOffset]::Parse([string]$Value, [Globalization.CultureInfo]::InvariantCulture)
}

function ConvertTo-IsoTime {
    param([DateTimeOffset]$Value)
    $Value.ToString("yyyy-MM-dd'T'HH:mm:sszzz", [Globalization.CultureInfo]::InvariantCulture)
}

function ConvertTo-SlashPath {
    # A path with forward slashes and no trailing one, as git prints worktree paths.
    param([string] $Path)
    if ($Path) { ($Path -replace '\\', '/').TrimEnd('/') }
}

function Test-RunningFrom {
    # Whether a process runs from a folder: a command line or executable (Get-RunningCommandLines) that
    # names a path inside it. -Except: subfolders whose processes don't count (the agent's own scripts).
    param([string] $Path, [string[]] $Running, [string[]] $Except = @())
    $needle = "$(ConvertTo-SlashPath $Path)/"
    foreach ($line in @($Running)) {
        $text = "$line"
        foreach ($e in $Except) { $text = $text -replace ('(?i)' + [regex]::Escape("$needle$e/")), '' }
        if ($text.IndexOf($needle, [StringComparison]::OrdinalIgnoreCase) -ge 0) { return $true }
    }
    $false
}

function Test-NonWorkBranch {
    # Branches that hold no work of ours to ticket or to compare areas with: main itself, the fork's
    # agent files, and the sync's branches (they merge upstream into main). One list for every section.
    param([string] $Name, [string[]] $Patterns = @('main', 'agent-local', 'sync/*'))
    foreach ($p in $Patterns) { if ($Name -like $p) { return $true } }
    $false
}

function Get-CommonFilePatterns {
    # Files every kind of change touches (lock files, manifests, docs, translations, tests): sharing one
    # says little about which piece of work a change belongs to. Activity and the sync's conflict naming use it.
    @('Cargo.lock', '*Cargo.toml', '*.md', 'docs/*', '.github/*', '*/locales/*',
        '*/tests.rs', '*/tests/*', '*_tests.rs', '*/tests_*')
}

function Test-CommonFile {
    # Whether a path matches one of the common-file patterns (Get-CommonFilePatterns).
    param([string] $Path, [string[]] $Patterns = (Get-CommonFilePatterns))
    foreach ($p in $Patterns) { if ($Path -like $p) { return $true } }
    $false
}

function Get-UrgencyLevels {
    # The one urgency scale every section uses, so "most urgent first" holds across sections:
    #   count    0  counted only
    #   report   1  reported; nothing to do
    #   act      2  the agent acts on it in this check-in (fork-side writes)
    #   needsYou 3  waits for the user: a decision, or a draft's yes
    #   urgent   4  before anything else: a claim of ours about to lapse, failing checks or a change request
    [ordered]@{ count = 0; report = 1; act = 2; needsYou = 3; urgent = 4 }
}

function New-DigestItem {
    # One item of a section: a kind (camelCase glossary noun), an urgency level (Get-UrgencyLevels; the
    # digest holds its number, higher sorting first) and its facts.
    param(
        [string]$Kind,
        [ValidateSet('count', 'report', 'act', 'needsYou', 'urgent')] [string]$Urgency,
        [hashtable]$Facts
    )
    [pscustomobject]@{ kind = $Kind; urgency = (Get-UrgencyLevels)[$Urgency]; facts = [pscustomobject]$Facts }
}

function New-DigestSection {
    # A section: its items, most urgent first, and their count.
    param([object[]]$Items)
    $sorted = @($Items | Where-Object { $null -ne $_ } | Sort-Object urgency -Descending -Stable)
    [pscustomobject]@{ count = $sorted.Count; items = $sorted }
}

function Test-BotLogin {
    # Whether a GitHub login is a bot's: GitHub's own Bot accounts ($IsBot), app/ and [bot] logins,
    # and the review and CI bots that post as users.
    param([string]$Login, [bool]$IsBot = $false)
    if ($IsBot) { return $true }
    $Login -match '(?i)^app/|\[bot\]$|-bot$|^(copilot|copilot-pull-request-reviewer|github-actions|coderabbitai|codecov|dependabot|sonarqubecloud|gemini-code-assist)$'
}

function Get-FeatureCodes {
    # The feature codes in a text ("LRC-LIB-PEOPLE: ...", "LR-FILT-PEOPLE"), without their LR or LRC
    # prefix, so the fork's LRC- and upstream's LR- spellings of one area match: "LIB-PEOPLE".
    param([string]$Text)
    [regex]::Matches($Text, '\bLRC?-([A-Z][A-Z0-9]*(?:-[A-Z0-9]+)+)\b') | ForEach-Object { $_.Groups[1].Value } | Select-Object -Unique
}

function Test-FeatureCodesMatch {
    # Two codes name one area when one is the other or a narrower part of it (LIB-PEOPLE, LIB-PEOPLE-SORT).
    param([string]$A, [string]$B)
    $A -eq $B -or $A.StartsWith("$B-") -or $B.StartsWith("$A-")
}

$script:TitleFiller = [Collections.Generic.HashSet[string]]@(
    'the', 'and', 'nor', 'but', 'for', 'with', 'without', 'from', 'into', 'onto', 'out', 'off', 'over', 'under', 'via',
    'per', 'that', 'this', 'these', 'those', 'when', 'where', 'while', 'what', 'which', 'who', 'whom', 'how', 'their',
    'there', 'them', 'they', 'should', 'would', 'could', 'will', 'does', 'doesn', 'did', 'done', 'not', 'never', 'any',
    'all', 'each', 'some', 'every', 'one', 'two', 'its', 'are', 'was', 'been', 'have', 'has', 'had', 'get', 'gets',
    'can', 'cannot', 'also', 'more', 'most', 'less', 'than', 'then', 'only', 'after', 'before', 'about', 'again',
    'like', 'make', 'makes', 'keep', 'keeps', 'way', 'new', 'use', 'uses', 'allow', 'support', 'feature', 'bug', 'fix',
    'issue', 'lightcraft', 'photo', 'picture', 'image', 'file', 'work', 'show', 'say', 'own', 'whole', 'same',
    'still', 'instead', 'between', 'whatever', 'too', 'very')

function Get-TitleWords {
    # The one title tokeniser: the telling words of a title, each once, lower case and singular, without
    # a feature-code prefix (LR-LIB-PEOPLE:), filler, words every LightCraft title shares, or anything
    # under three letters. Activity matches titles by them; contribute weighs them.
    param([string]$Title)
    $text = $Title -replace '^\s*\[?[A-Za-z]+(-[A-Za-z0-9]+)+\]?:\s*', ''
    $seen = [Collections.Generic.HashSet[string]]::new()
    foreach ($w in ($text.ToLowerInvariant() -split "[^\p{L}\p{N}]+")) {
        if ($w.Length -lt 3 -or $w -match '^\d+$' -or $script:TitleFiller.Contains($w)) { continue }
        if ($w.Length -gt 3 -and $w.EndsWith('s') -and -not $w.EndsWith('ss')) { $w = $w.Substring(0, $w.Length - 1) }
        if ($script:TitleFiller.Contains($w)) { continue }
        if ($seen.Add($w)) { $w }
    }
}
