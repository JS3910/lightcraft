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

### activity

Upstream activity since `upstreamSince`. Reading it leaves the user's GitHub notifications as they are; never mark one read.

- `followedActivity`: an upstream issue or pull request we opened, commented on or claimed, with its `events` by others: comments and reviews by people (not us, not bots), state changes (`closed`, `merged`, `reopened`, `labeled`, by anyone but us) and `crossReferenced` pull requests by others (`facts.newPullRequests`). Read each comment (`facts.events[].url`). When `needsReply` is set and an answer is due, **draft** the reply in the public-comment style and put it in the drafts with the item's number; a new pull request or a claim by someone else on an issue we claimed goes under Needs you.
- `relevantActivity`: upstream activity that doesn't involve us but touches our area; `facts.matchedBy` says how: `counterpart` (the upstream counterpart of open fork ticket(s) `tickets`), `featureCode` (the title's feature code matches one of `ours`) or `files` (the pull request changes `files` that `ours` change). Judge each: report those that affect our work in one line each with what they touch, and say which you left out as not relevant. If one affects an open fork ticket, comment on that ticket naming the upstream item in plain words ("upstream PR 6400", never `#6400` or a URL).
- `chanceToContribute`: a new upstream issue that asks for something the fork built (`facts.tickets`, with the words or feature code they share). Read the issue; if it is a real match, list it under Needs you with the fork ticket and draft a reply offering the work. If not, say so in one line.
- `otherActivity`: everything else, as one count (`count`, `issues`, `pullRequests`). Report the count only.

In the report: the counts line (`activity: 3 followed (2 need a reply), 5 relevant, 1 chance to contribute, 412 other`), followed and chance items under Needs you or the report body by urgency, and every reply under Drafts.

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
