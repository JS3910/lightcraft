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

### claims

Claims follow craft-contrib's claims standard (`gh api repos/storytold/craft-contrib/contents/standards/claims.md --jq .content`, base64): a claim is live while its pull request is open, or while its comment is under 24 hours old or visible progress followed it (a draft pull request, a commit pushed to a linked pull request, an update comment). Every comment below is a **draft** for the user's yes on the exact text, in the public-comment style (matter-of-fact, no pleasantries, no "I think", hypothetical paths only, no offer of further work, nothing about the fork). Name upstream items in drafts as `#N`: they are posted upstream. In the report and in fork writes, name them in plain words ("upstream issue 1449").

Ours (upstream issues we claimed with a comment, read with their pull requests of ours):

- `atRiskClaim`: no visible progress for a while; it lapses at `facts.lapsesAt`. Most urgent. Draft an update comment for the issue that says what is done and what is next, from the work's fork ticket and branch. If the work is not going on, say so in **Needs you** instead: the user decides whether to keep the issue.
- `lapsedClaim`: no longer live. Draft a re-claim (what is done, what comes next) when the work goes on, or a note that we stopped, with what we found, when it does not (standard, "Before you start" point 6). The user picks.
- `claim`: live, by an open pull request of ours (`facts.liveBy = openPullRequest`) or by recent progress. Count them; nothing to do. Claiming with a comment is right when the work starts at once; it needs no pull request yet.

Claimed elsewhere (`claimedElsewhere`, one per claimant and upstream counterpart, from the fork tickets whose upstream-counterpart line says `claimed by <login>`; `facts.tickets` lists them):

- `nextStep = takeOver`: a comment-only claim that has lapsed (`status = lapsed`), or an open pull request whose author left our question unanswered past `facts.waitEndsAt`. Draft a take-over comment for the issue that says we take it over and why under the standard, and that our version builds on or credits theirs where it does.
- `nextStep = ask`: their claim has an open pull request (`facts.pullRequest`) and we have not asked yet. Draft a question to its author (mention them) for the issue, or the pull request when there is no issue: whether they still work on it, and what our version adds. Say in the report that the standard's 24-hour wait ends 24 hours after the question is posted.
- `nextStep = wait`: we asked; the wait ends at `facts.waitEndsAt`. Report it; no draft.
- `nextStep = readAnswer`: the author answered (`facts.answeredAt`). Read the answer and report what it says and what it means for our version.
- `nextStep = none`: live, ended (their pull request merged, or the issue closed: the divergences section judges what follows), or `facts.superseded` (the fork already judged their version to cover ours). Count them.
- `status = noClaim` or `unknown`: the line names a claimant, but no claim of theirs was found. Check the issue, and correct the ticket's upstream-counterpart line if the claim is gone (a fork write, done and reported).

In **Counts**: `claims: 1 at risk, 0 lapsed, 14 live; claimed elsewhere: 3 (2 to ask, 1 waiting)`.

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
