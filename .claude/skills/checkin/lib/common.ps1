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

function New-DigestItem {
    # One item of a section: a kind (camelCase glossary noun), an urgency (higher sorts first) and its facts.
    param([string]$Kind, [int]$Urgency, [hashtable]$Facts)
    [pscustomobject]@{ kind = $Kind; urgency = $Urgency; facts = [pscustomobject]$Facts }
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

function Get-TitleWords {
    # The telling words of a title, lower case and singular, without filler and words every LightCraft
    # title shares, for matching titles by what they are about.
    param([string]$Title)
    $filler = @('the', 'and', 'for', 'with', 'from', 'into', 'that', 'this', 'when', 'what', 'which', 'their', 'there',
        'them', 'they', 'should', 'would', 'could', 'does', 'doesn', 'not', 'any', 'all', 'every', 'one', 'its', 'are',
        'was', 'been', 'have', 'has', 'can', 'cannot', 'out', 'also', 'more', 'than', 'only', 'after', 'before', 'about',
        'over', 'under', 'like', 'make', 'makes', 'keep', 'keeps', 'way', 'new', 'use', 'uses', 'allow', 'support',
        'feature', 'bug', 'fix', 'issue', 'lightcraft', 'photo', 'photos', 'picture', 'image', 'images', 'file', 'files',
        'work', 'works', 'show', 'shows', 'say', 'says', 'my', 'own', 'whole', 'same', 'still', 'instead', 'between')
    $words = [regex]::Matches($Title.ToLowerInvariant(), '[a-z][a-z0-9]+') | ForEach-Object { $_.Value }
    foreach ($w in $words) {
        if ($w.Length -lt 3 -or $filler -contains $w) { continue }
        $stem = if ($w.Length -gt 4 -and $w.EndsWith('s') -and -not $w.EndsWith('ss')) { $w.Substring(0, $w.Length - 1) } else { $w }
        if ($filler -contains $stem) { continue }
        $stem
    }
}
