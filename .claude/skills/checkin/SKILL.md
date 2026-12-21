---
name: checkin
description: One check-in of the fork: everything since the last check-in, fork-side housekeeping done, decisions and public text handed to the user.
disable-model-invocation: true
---

# /checkin

A **check-in** covers everything since the previous completed check-in. The script gathers and classifies the facts; you act on them, report, and record the check-in. Use the words of the fork glossary (`docs/agents/GLOSSARY.md`): fork ticket, upstream counterpart, divergence, check-in, and the rest, never synonyms.

Fork-side writes (`-R JS3910/lightcraft`: tickets, labels, comments) are a go: do them and report them. Anything upstream or public in the user's name is only a **draft**: its full text and where it would go, collected at the end of the report for the user's yes on that exact text. Use PowerShell only, and pass multi-line text through a file (`--body-file`).

## 1. Gather

```powershell
& "<this skill's folder>\checkin.ps1"
```

It prints the paths of the digest and of the report to write, then the **digest** as JSON:

- `since`, `upstreamSince`, `now`, `firstRun`: the span this check-in covers.
- `sections.<name>`: `count` and `items`, most urgent first. Each item has a `kind`, an `urgency` and its `facts`.

The script changes nothing apart from the digest it saves (and `git fetch`). If it fails, stop and report the error; the last check-in stays as it was.

## 2. Act on each section

### tracking

Every untracked item gets a fork ticket that names it, so the next check-in finds it tracked:

- `untrackedCommit`: a commit on `main` in the span that no fork ticket names.
- `untrackedBranch`: a branch with commits outside `main` that no fork ticket names.
- `untrackedWorktree`: a worktree on a detached head with such commits.

For each, read the commits (`git show --stat <hash>`) and decide which piece of work they are:

- **An existing fork ticket covers the work**: comment on it naming the commits by short hash and the branch or worktree by name in backticks (`` `contrib/01-name-box` ``).
- **No ticket covers it**: create one, one ticket per piece of work, several commits or branches together when they are one piece. Body: a short "What" in the fork's ticket style, `**Commits:** <short hash> (<date>), ...` and/or `**Branch:** `<name>``, and the upstream-counterpart line `Upstream: issue N` / `Upstream: PR N` when there is one (plain words, never `#N` or a URL: those leave a trace upstream). Give it exactly one `upstream:` label (`proposed`, `candidate`, `superseded`, `unsure`, `fork only`), as `CLAUDE.local.md` describes under Tickets.

Done when every untracked item is named by a ticket. Check it with a run that saves nothing:

```powershell
& "<this skill's folder>\checkin.ps1" -NoSave
```

Its tracking section holds no `untracked*` item.

`forkTicket` items are the open fork tickets matched with the branches and worktrees that carry them; `facts.progress` is `inProgress`, `finishedNotInMain`, `inMain` (the work is in `main`, the ticket still open) or `notStarted`. Report them; close nothing on your own.

### cleanup

Do this section last, after every other section has acted, so nothing still needs a worktree it removes. Each `cleanupCandidate` has a `facts.what`:

- `worktree`: clean, fully in `main`, no open pull request on its branch, untouched for a day, nothing running from it. Check it once more by hand right before removing it (`git -C <path> status --porcelain` empty, `git -C <repo> rev-list --count main..<head>` 0, no `cargo`/`rustc` naming the path in `Get-CimInstance Win32_Process`), then `git -C <repo> worktree remove <path>`, as its own step. Never `--force`.
- `branch`: in `main`, no open pull request. When `facts.afterWorktree` is set, only after that worktree is gone. `git -C <repo> branch -d <name>` (never `-D`), as its own step.
- `log`: `facts.action` is `delete` (every pull request it belongs to merged or closed) or `move` (into `facts.to`, created if missing; `logs/unsorted` when nothing owns it). Delete with `Remove-Item -LiteralPath`; move with `Move-Item -LiteralPath`.

A check that fails turns the candidate into a kept item: leave it, and say why in the report. `cleanupKept` items say why something stays (`facts.reasons`: `protected`, `recent`, `running`, `dirty`, `aheadOfMain`, `openPullRequest`); act on none of them. Main, `agent-local`, `checkin*` and `sync/*` are never candidates.

Then follow the `prune-lightcraft-build-cache` skill for the build folders, with the free space on C: before and after.

Report under **Done on its own** every worktree, branch and log removed or moved (logs may be counted per folder), and the prune's result. Under **Needs you**, only worktrees kept for `dirty` or `aheadOfMain` whose branch's pull request merged or closed: the user decides whether that work is still wanted. Clean-up makes no drafts.

## 3. Report

Write the report, in Markdown, to the report path the gather printed (`<log folder>\<stamp>.md`):

1. **Span**: the `since` and `now` of the digest, and whether this is the first run.
2. **Counts**: one line per section, `tracking: 3 untracked, 12 open tickets (2 in progress, 1 finished but not in main, ...)`.
3. **Needs you**: the items that wait for the user's decision, most urgent first.
4. **Done on its own**: every fork-side write, each with its ticket number or comment link.
5. **Where open work stands**: the `forkTicket` items, grouped by progress.
6. **Drafts**: every piece of public text, in full, each with where it would go. "None" when there is none.

## 4. Record the check-in

```powershell
& "<this skill's folder>\checkin.ps1" -Complete "<digest path>"
```

It appends the digest to the saved report and records the digest's `now` as the last check-in. A check-in that stops before this step is covered again by the next one.

Then show the report in chat, as saved.
