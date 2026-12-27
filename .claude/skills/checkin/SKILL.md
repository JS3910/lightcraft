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

Every section uses one urgency scale, so items compare across sections: **4** urgent (before anything else: a claim of ours about to lapse, a failing check or a change request on our pull request), **3** needs you (a decision or a draft for the user), **2** act (your own fork-side work in this check-in), **1** report, **0** count only. **Needs you** in the report is every item at 3 or 4 plus what your acting turns up, most urgent first.

The script changes nothing apart from the digest it saves and `git fetch` (deliberately: the facts must be read against the fork's and upstream's current refs; a fetch only moves remote-tracking refs). If it fails, stop and report the error; the last check-in stays as it was.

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

### pullRequests

Our upstream pull requests. Findings are only listed: no code work, rebase or push happens in a check-in; each fix is separate work the user picks from the report.

- `openPullRequest`: one per open pull request. `facts.ci` is `failing` (with `failingChecks`), `pending`, `passed`, `awaitingApproval` (the runs wait for a maintainer to approve them: not run, never "passed") or `notRun` (no CI on the head: normal, not reported). Also `reviewDecision`, `unresolvedThreads` (each with `author`, `bot`, `path`, `url`, the first comment's `body`), `updateRequest` (set only when a person asked us to merge `main`, rebase or resolve conflicts and the branch still conflicts: `author`, `createdAt`, `body`), `bases` and `canLeaveDraft` (a draft whose base pull requests have all merged), and `handedToMergeBot` (upstream's merge bot has approved it or holds it in an integration batch: **not to be pushed to**).
- `mergedPullRequest`, `closedPullRequest`: ours that merged or closed unmerged since `upstreamSince`.

Urgent items (failing checks, change requests) go at the top of **Needs you** with the other most urgent items. In the report, a line only for an open pull request that something happened to or that waits for us: a failing or approval-waiting CI, a review decision, unresolved threads (people and bots apart, the people's threads named), an `updateRequest`, `canLeaveDraft`, or "merge bot: don't push". The rest are one count ("9 others open, nothing to do"). A conflict with upstream's `main` is normal and never mentioned by itself: upstream's rules say to update only when a reviewer or maintainer asks. List what merged and closed under its own heading.

**Drafts**: for each `canLeaveDraft`, "take upstream PR N out of draft" (`gh pr ready N -R storytold/lightcraft`); for one with an `updateRequest`, "push the updated branch to upstream PR N". Never for a pull request with `handedToMergeBot`. Each waits for the user's yes like any other public change.

### activity

Upstream activity since `upstreamSince`. Reading it leaves the user's GitHub notifications as they are; never mark one read.

- `followedActivity`: an upstream issue or pull request we opened, commented on or claimed, with its `events` by others: comments and reviews by people (not us, not bots), state changes (`closed`, `merged`, `reopened`, `labeled`, by anyone but us) and `crossReferenced` pull requests by others (`facts.newPullRequests`). Read each comment (`facts.events[].url`). When `needsReply` is set and an answer is due, **draft** the reply in the public-comment style and put it in the drafts with the item's number; a new pull request or a claim by someone else on an issue we claimed goes under Needs you.
- `relevantActivity`: upstream activity that doesn't involve us but touches our area; `facts.matchedBy` says how: `counterpart` (the upstream counterpart of open fork ticket(s) `tickets`: always relevant, since a ticket's own upstream item is the first place its fate shows; a deliberate addition to the spec's feature-code and file rules), `featureCode` (the title's feature code matches one of `ours`) or `files` (the pull request changes `files` that `ours` change). Judge each: report those that affect our work in one line each with what they touch, and say which you left out as not relevant. If one affects an open fork ticket, comment on that ticket naming the upstream item in plain words ("upstream PR 6400", never `#6400` or a URL).
- `chanceToContribute`: a new upstream issue that asks for something the fork built (`facts.tickets`, with the words or feature code they share). Read the issue; if it is a real match, list it under Needs you with the fork ticket and draft a reply offering the work. If not, say so in one line.
- `otherActivity`: everything else, as one count (`count`, `issues`, `pullRequests`). Report the count only.
- `activityCut`: the search for the items we follow found `total` but could list only `listed` (GitHub lists at most 1000). Say so in the report: the followed activity is incomplete for this span.

In the report: the counts line (`activity: 3 followed (2 need a reply), 5 relevant, 1 chance to contribute, 412 other`), followed and chance items under Needs you or the report body by urgency, and every reply under Drafts.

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
- `status = notFound`: the line names a number upstream has no issue or pull request for; the divergences section reports it as `badUpstreamLine`, fix it there.
- `status = noClaim` or `unknown`: the line names a claimant, but no claim of theirs was found. Check the issue, and correct the ticket's upstream-counterpart line if the claim is gone (a fork write, done and reported).

In **Counts**: `claims: 1 at risk, 0 lapsed, 14 live; claimed elsewhere: 3 (2 to ask, 1 waiting)`.

### divergences

Every **divergence** (a fork ticket with an `Upstream:` line, not labelled `upstream: converged` or `upstream: fork only`) checked against its **end condition**. One item can hold several tickets (`facts.tickets`, `facts.titles`) when one upstream item or one converge ticket ties them together.

- `endConditionMet`: `facts.endCondition` is `ourPullRequestMerged`, `upstreamVersionMerged` (someone else's pull request merged, or the issue closed as done) or `declined` (closed as not planned, or our pull request closed, with nothing left open); `facts.counterpart` is the upstream item that decided it. Open one **converge** ticket for the item, even when the sync merges cleanly:
  - Title: `Converge: take upstream's version of <what the tickets change>` (for `declined`: `Converge: upstream declined <what>`).
  - Body, first line `Converges: #13, #14, #15` (the fork tickets, as `#N`: this line is how the check-in finds the converge ticket). No `Upstream:` line. Then a "What": which upstream item ended the divergence and how, in plain words (`upstream PR 2640, merged 2026-12-18 by another contributor`), never `#N` or a URL for it; "take upstream's version of X, keep only what our pull request left out" (for `ourPullRequestMerged`: what our fork commits have beyond the merged pull request); and acceptance criteria: compare the two, list what ours has that upstream's lacks, replace ours with upstream's in `main`, keep or ticket the rest.
  - For `declined` the "What" says the user decides: drop the fork's change (then converge as above) or keep it as the fork's own (label the original `upstream: fork only` and close the converge ticket as not planned).
  - Label `upstream: fork only`.
- `convergeOpen`: a converge ticket (`facts.converge`) is open for it. Report it; open nothing.
- `converged`: its converge ticket closed as done and a commit it names is on `main`. Label each ticket `upstream: converged` in place of its current `upstream:` label, in one edit, so it never carries two: `gh issue edit <n> -R JS3910/lightcraft --remove-label "<its upstream: label>" --add-label "upstream: converged"`. It drops out of later check-ins.
- `convergeNotPlanned`: its converge ticket closed as not planned. For a `declined` divergence the user chose to keep, label the original `upstream: fork only` (replacing its label) when the converge ticket says so; otherwise put it under **Needs you**.
- `convergeNotInMain`: its converge ticket closed as done, but none of the commits it names is on `main`. Read it: if its commits are in `main` under hashes it does not name, comment the hashes on the converge ticket (the next check-in then sees it converged); otherwise put it under **Needs you**.
- `badUpstreamLine`: the ticket's `Upstream:` line (`facts.line`) names numbers upstream has no issue or pull request for (`facts.missing`). Find the right counterpart from the ticket's text and correct the line (a fork write), or remove the wrong part; report it.
- `divergence`: no end condition met; `facts.counterparts` gives each counterpart's upstream state. Count them only.

Report: "divergences: 1 end condition met, 1 converge open, 30 watched"; each converge ticket opened and each label added under "Done on its own"; a `declined` converge's keep-or-drop under "Needs you". No drafts: all of this is on the fork.

### contribute

What could go upstream next. This section changes no label, and neither do you: every item here is the user's decision.

- `possiblySuperseded`: a closed `upstream: candidate` ticket whose title shares its keywords, the rarer ones weighing more, with the titles of upstream issues or pull requests that are not ours. `facts.matches` holds each one: number, title, state, whether it is a pull request, the `shared` words, its `score` (the share of the keywords' weight it carries), and `namedByTicket` when the ticket names it itself (often the upstream issue that asked for the work, not a duplicate). Open the likeliest (`gh issue view <n> -R storytold/lightcraft`, `gh pr view`) and say in the report what upstream has and how it compares with the ticket. Never relabel it `upstream: superseded`: a wrong guess would hide our work.
- `readyToContribute`: a closed `upstream: candidate` ticket with no likely duplicate upstream. List it. `searched: false` means the upstream items were not fetched: say so, it was not checked.
- `unsureTicket`: a ticket labelled `upstream: unsure` (`facts.state` says whether its work is done). List it apart, as the user's call whether it goes upstream.

`upstream: fork only` tickets never appear. In the report, the possibly superseded tickets go under **Needs you**, with what was found; the ready and unsure ones go there too, in their own groups, as one line each (number and title). Counts line: `contribute: 2 possibly superseded, 25 ready, 4 unsure`. This section brings no drafts: proposing a ticket upstream is separate work the user picks from the list.

### sync

A check-in brings the fork **level with upstream**: `main` takes in everything up to upstream's newest commit whose CI passed, and a conflict is work to do, not a reason to stop. Checked only on the fork's GitHub CI: nothing is tested as a whole on this machine. Act on it first, before the other sections, so its CI runs while you work on them. The acting script is `sync.ps1` beside `checkin.ps1`; it waits for the CI run (about 40 minutes), so start it in the background and read its JSON when it ends.

The candidates are the tips upstream's `main` was pushed to and upstream's CI ran on (`gh run list --event push`), not `main`'s first-parent history: upstream's merge bot fast-forwards `main` onto "Merge main into #N" commits, whose first parent is the pull request's branch.

- `syncInProgress`: a sync the previous check-in left (`facts.branch`, `facts.runId`, `facts.run` with its status, `facts.phase`). With `phase = ci`, finish it: `& "<this skill's folder>\sync.ps1" -Resume`. With `phase = resolving`, a conflicted merge waits in the sync worktree (`facts.files`): resolve it as under `syncTarget` and run `-Continue`. Once it is in `main`, run the gather again and take the next target, when there is one, in the same check-in.
- `syncTarget`: upstream's newest commit whose CI passed (`facts.hash`, `facts.brings` commits, `facts.behindAfter`). It merges in `C:\Code\lightcraft-work\wt\upstream-sync`, pushes a dated `sync/` branch to the fork, records the sync in the state file, and runs `fork-ci.ps1` on it (which reruns once a job that failed on a timeout or on infrastructure).
  - **No `facts.files`**, a clean merge: `& "<this skill's folder>\sync.ps1" -Target <facts.hash>`.
  - **With `facts.files`**, the files that conflict: `& "<this skill's folder>\sync.ps1" -Target <facts.hash> -AllowConflict`. It prints `syncResolving` and leaves the merge in the sync worktree, unpushed. Resolve every file as below, `git -C <worktree> add` it, then run `-Continue`, which commits the merge, pushes the `sync/` branch and runs the fork's CI.
  - Each file comes with the fork commits on `main` that change it (`forkCommitCount`, the latest 30 in `forkCommits`, `cut` when the list is shorter) and `shared` for a file most changes touch. `facts.tickets` names the fork tickets the other files tie to (`divergence` set for a divergence).
- **Resolving**: the resolution comes from what has been decided already, in this order: the fork's divergence and converge tickets, the notes of earlier syncs (`C:\Code\lightcraft-work\logs\upstream-sync\notes*.md`), then these rules:
  - both sides added something: keep both;
  - upstream changed code the fork did not mean to change: upstream's version, with the fork's addition carried into it;
  - the fork replaced a feature on purpose (its ticket says so): the fork's version, plus what is new and independent in upstream's;
  - a catalog format number upstream took: the fork's own formats move above upstream's newest, and a library stamped with an old fork number still opens (a test shows it).
  - Git merges silently where only one side changed. What the fork had **removed** from upstream stays removed, and what upstream built on it since then does not compile or does nothing: compare the merged file with upstream's version, not only the conflicts.
  - Before `-Continue`: `cargo check` and clippy on the changed packages with their tests, and the tests of the modules you resolved, under the machine's rules for heavy jobs.
  - Write down per file what settled it, in `notes-<date>.md` beside the earlier notes, and report the decisions under **Done on its own**.
- **A new decision** is the only thing that stops the sync: two behaviours that cannot both stay, with no ticket, note or rule that says which. Resolve everything else first, then ask the user right away, with what each choice means for them in plain words and a recommendation; finish the sync with the answer. Never guess, and never settle for an earlier commit because a merge is large. Only when the answer has to wait beyond this check-in: `-Abort`, merge `facts.fallback` (the furthest commit that merges cleanly) and put the question under **Needs you**, with how far behind upstream the fork stays because of it.
- `syncStillFailing`: the target (or an earlier one) is the one whose sync failed at `facts.at` (`facts.branch`, `facts.runId`), and the fork ticket for that failure (`facts.tickets`) is still open, or there is none: it is not merged again until that ticket is closed or upstream offers a later target. With no ticket, open one as for `syncFailed`. Put it under **Needs you**.
- `syncNoTarget`: upstream is ahead, but none of its newest commits passed its CI (`facts.checked` lists what was looked at). Report it.
- `syncGap`: how far behind (`behind`) and ahead (`ahead`) of upstream's `main` the fork's `main` is, and `behindAfter` when there is a target.

`sync.ps1` prints one item when it ends:

- `syncMerged`: `main` was fast-forwarded in the main checkout and pushed to the fork. Report it under **Done on its own** with `behindBefore` and `behindAfter`.
- `syncFailed`: a job failed for another reason than a timeout or infrastructure (`facts.failingJobs`, with their kind, tests and errors; kind `unknown` when its log could not be read, never rerun). `main` is untouched, and the state keeps the target as failed, so later check-ins hold it back while its ticket is open. Open a fork ticket for the failure (`upstream: fork only` unless the failure is upstream's own code), naming the `sync/` branch in backticks, the target's hash and the run URL, and report it. Close the ticket when the failure is fixed in `main` or upstream; the next check-in then tries again.
- `syncWaiting`: CI passed, but `main` can't move now (`facts.reasons`: `dirty`, `building` (a compile, never a running app), `notOnMain` for the main checkout; `mainNotPushed` when `main` holds commits the fork's `main` lacks, which the push would publish unchecked; `forkMainMoved` when the fork's `main` has commits `main` lacks). The sync stays recorded; the next check-in finishes it. Under **Needs you** only when the user has to act (uncommitted changes in their checkout, or unpushed work on `main` nobody owns).
- `syncStale`: `main` moved since the merge; the sync was dropped and the next check-in merges onto the new `main`. Report it.
- `syncResolving`, `syncAborted`: see `syncTarget`.

Never fast-forward or push `main` yourself, never `--force`, and never push to the `upstream` remote (its push URL is disabled and stays so). The `sync/` branches stay on the fork; locally, clean-up removes a `sync/` branch once it is fully in `main` and not the sync the state records.

In **Counts**: `sync: 1,829 behind, 162 ahead; target brings 1,818 (11 behind after); 61 files conflicted`.

### cleanup

Do this section last, after every other section has acted, so nothing still needs a worktree it removes. Each `cleanupCandidate` has a `facts.what`:

- `worktree`: clean, fully in `main`, no open pull request on its branch, untouched for a day (a deliberate hold beyond the spec: a running session may still write to a recent worktree or log), nothing running from it. Check it once more by hand right before removing it (`git -C <path> status --porcelain` empty, `git -C <repo> rev-list --count main..<head>` 0, no `cargo`/`rustc` naming the path in `Get-CimInstance Win32_Process`), then `git -C <repo> worktree remove <path>`, as its own step. Never `--force`.
- `branch`: in `main`, no open pull request. When `facts.afterWorktree` is set, only after that worktree is gone. `git -C <repo> branch -d <name>` (never `-D`), as its own step.
- `log`: `facts.action` is `delete` (every pull request it belongs to merged or closed) or `move` (into `facts.to`, created if missing; `logs/unsorted` when nothing owns it). Delete with `Remove-Item -LiteralPath`; move with `Move-Item -LiteralPath`.

A check that fails turns the candidate into a kept item: leave it, and say why in the report. `cleanupKept` items say why something stays (`facts.reasons`: `protected`, `recent`, `running`, `dirty`, `aheadOfMain`, `openPullRequest`); act on none of them. Only `main`, `agent-local` and the sync the state records (its branch and the worktree on it) are never candidates; `sync/` branches and `checkin-` worktrees are cleaned like any other once they are fully in `main`.

Then follow the `prune-lightcraft-build-cache` skill for the build folders, with the free space on C: before and after.

Report under **Done on its own** every worktree, branch and log removed or moved (logs may be counted per folder), and the prune's result. Under **Needs you**, only worktrees kept for `dirty` or `aheadOfMain` whose branch's pull request merged or closed: the user decides whether that work is still wanted. Clean-up makes no drafts.

## 3. Report

Write the report, in Markdown, to the report path the gather printed (`<log folder>\<stamp>.md`):

**Every number gets a summary and a link.** The user does not know pull requests, issues and tickets by number. At its first mention, each one carries a very brief summary in plain words and a link: `[upstream PR 6251](https://github.com/storytold/lightcraft/pull/6251) (a rejected name is never suggested for that face again)`. Never a bare row of numbers: group a long list by topic, one linked entry each. This is for the report and the chat, and goes before any shorter form named in section 2; what you write on the fork (tickets, comments, commits) still names upstream items in plain words without a link.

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
