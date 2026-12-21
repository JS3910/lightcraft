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

### contribute

What could go upstream next. This section changes no label, and neither do you: every item here is the user's decision.

- `possiblySuperseded`: a closed `upstream: candidate` ticket whose title shares its keywords, the rarer ones weighing more, with the titles of upstream issues or pull requests that are not ours. `facts.matches` holds each one: number, title, state, whether it is a pull request, the `shared` words, its `score` (the share of the keywords' weight it carries), and `namedByTicket` when the ticket names it itself (often the upstream issue that asked for the work, not a duplicate). Open the likeliest (`gh issue view <n> -R storytold/lightcraft`, `gh pr view`) and say in the report what upstream has and how it compares with the ticket. Never relabel it `upstream: superseded`: a wrong guess would hide our work.
- `readyToContribute`: a closed `upstream: candidate` ticket with no likely duplicate upstream. List it. `searched: false` means the upstream items were not fetched: say so, it was not checked.
- `unsureTicket`: a ticket labelled `upstream: unsure` (`facts.state` says whether its work is done). List it apart, as the user's call whether it goes upstream.

`upstream: fork only` tickets never appear. In the report, the possibly superseded tickets go under **Needs you**, with what was found; the ready and unsure ones go there too, in their own groups, as one line each (number and title). Counts line: `contribute: 2 possibly superseded, 25 ready, 4 unsure`. This section brings no drafts: proposing a ticket upstream is separate work the user picks from the list.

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
