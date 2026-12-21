#Requires -Modules @{ ModuleName = 'Pester'; ModuleVersion = '5.0' }

Describe 'lib: one namespace' {
    It 'defines each function name once across lib/ (load.ps1 dot-sources every file into one scope)' {
        $definitions = foreach ($file in Get-ChildItem "$PSScriptRoot/../lib/*.ps1") {
            $ast = [Management.Automation.Language.Parser]::ParseFile($file.FullName, [ref]$null, [ref]$null)
            # Top-level functions only: a function inside another is local to it.
            foreach ($f in $ast.EndBlock.Statements | Where-Object { $_ -is [Management.Automation.Language.FunctionDefinitionAst] }) {
                [pscustomobject]@{ name = $f.Name.ToLowerInvariant(); file = $file.Name }
            }
        }

        $twice = @($definitions | Group-Object name | Where-Object Count -gt 1 |
                ForEach-Object { "$($_.Name) in $(($_.Group.file | Sort-Object) -join ', ')" })

        @($definitions).Count | Should -BeGreaterThan 0
        $twice | Should -BeNullOrEmpty
    }
}
