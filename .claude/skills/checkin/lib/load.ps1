# Dot-source this file to load every function in lib/ (fetch, classify, state).
foreach ($file in Get-ChildItem "$PSScriptRoot/*.ps1" | Where-Object Name -ne 'load.ps1' | Sort-Object Name) {
    . $file.FullName
}
