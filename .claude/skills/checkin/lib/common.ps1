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
