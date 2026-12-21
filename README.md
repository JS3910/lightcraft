# agent-local: the fork's local agent files

This branch is not LightCraft code. It holds the agent instructions for this fork, which are kept out of the code so they never go upstream to `storytold/lightcraft`. Never merge it into `main`, and never base other branches on it.

| File here | Goes to, in a LightCraft checkout | Excluded from git there by |
|---|---|---|
| `CLAUDE.local.md` | `CLAUDE.local.md` at the root | `.git/info/exclude` |
| `docs/agents/*.md` | `docs/agents/` | `.git/info/exclude` |
| `.claude/skills/checkin/` | `.claude/skills/checkin/`: the `/checkin` skill, its script and its tests | `.git/info/exclude` |
| `tools/heavy.ps1` | `C:\Code\lightcraft-work\heavy.ps1`, outside the checkout | (not in the checkout) |
| `tools/fork-ci.ps1`, `tools/fork-ci-classify.ps1` | `C:\Code\lightcraft-work\`, outside the checkout | (not in the checkout) |
| `tools/tests/` | stays here: Pester tests for the tools (`Invoke-Pester tools/tests`) | (not copied) |

## Setting up a machine

In PowerShell, with the checkout at `C:\Code\lightcraft`:

```powershell
git clone https://github.com/JS3910/lightcraft C:\Code\lightcraft
git -C C:\Code\lightcraft remote add upstream https://github.com/storytold/lightcraft
git -C C:\Code\lightcraft remote set-url --push upstream DISABLED_no_push_to_upstream
git -C C:\Code\lightcraft fetch origin agent-local
git -C C:\Code\lightcraft worktree add C:\Code\lightcraft-work\wt\agent-local agent-local
Copy-Item C:\Code\lightcraft-work\wt\agent-local\CLAUDE.local.md C:\Code\lightcraft\
New-Item -ItemType Directory -Force C:\Code\lightcraft\docs\agents
Copy-Item C:\Code\lightcraft-work\wt\agent-local\docs\agents\*.md C:\Code\lightcraft\docs\agents\
New-Item -ItemType Directory -Force C:\Code\lightcraft\.claude\skills\checkin
Copy-Item -Recurse -Force C:\Code\lightcraft-work\wt\agent-local\.claude\skills\checkin\* C:\Code\lightcraft\.claude\skills\checkin\
Copy-Item C:\Code\lightcraft-work\wt\agent-local\tools\heavy.ps1 C:\Code\lightcraft-work\
Copy-Item C:\Code\lightcraft-work\wt\agent-local\tools\fork-ci.ps1, C:\Code\lightcraft-work\wt\agent-local\tools\fork-ci-classify.ps1 C:\Code\lightcraft-work\
Add-Content C:\Code\lightcraft\.git\info\exclude "CLAUDE.local.md"
Add-Content C:\Code\lightcraft\.git\info\exclude "docs/agents/"
Add-Content C:\Code\lightcraft\.git\info\exclude ".claude/skills/checkin/"
git -C C:\Code\lightcraft worktree remove C:\Code\lightcraft-work\wt\agent-local
```

On a machine that already has the checkout, skip the clone and the two `remote` lines.

## Changing the files

Change them on this branch, in a worktree as above. Stage them with `git add -f CLAUDE.local.md docs/agents .claude/skills/checkin`: the checkout's `.git/info/exclude` hides them from a plain `git add` here too. Commit and push, then copy them into each checkout again: the `fetch`, `worktree add`, `New-Item`, `Copy-Item` and `worktree remove` lines above. A change made only in a checkout's copy stays on that machine. The `Add-Content` lines are needed once per checkout.

Worktrees of the checkout need no copy: Claude Code loads the main checkout's `.claude/skills` in a worktree that has none of its own.

The `/checkin` tests run without a build: `Invoke-Pester .claude/skills/checkin/tests -Output Detailed` (Pester 5 or later, installed for the current user with `Install-Module Pester -Scope CurrentUser -Force -SkipPublisherCheck`).
