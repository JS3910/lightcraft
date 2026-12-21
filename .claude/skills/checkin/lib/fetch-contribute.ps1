# Fetch for the contribute section: every upstream issue and pull request by title (Get-UpstreamItemFacts,
# native.ps1, read once and shared with activity) and our login, so the classifier can search them for
# duplicates by keywords with no search rate limit. Reads only.

function Get-ContributeFacts {
    param([Parameter(Mandatory)] [string] $Login, [Parameter(Mandatory)] [AllowEmptyCollection()] $UpstreamItems)
    [pscustomobject]@{ login = $Login; upstreamItems = @($UpstreamItems) }
}
