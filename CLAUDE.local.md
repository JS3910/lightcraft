# Local instructions (this fork only; untracked, never sent upstream)

The master copy lives on the fork's `agent-local` branch (`git show origin/agent-local:README.md` explains it). Change it there, push, and copy it into each checkout.

## Agent skills

### Issue tracker

Issues and specs live as GitHub issues on the fork `JS3910/lightcraft`, never on upstream `storytold/lightcraft`. See `docs/agents/issue-tracker.md`.

### Triage labels

The five default triage labels, unchanged. See `docs/agents/triage-labels.md`.

### Domain docs

Single-context. LightCraft's vocabulary comes from the project's own docs (for People and faces, `docs/faces.md`); the fork's own words, for how it relates to upstream, are in `docs/agents/GLOSSARY.md`. See `docs/agents/domain.md`.

## Working rules

These are the user's rules for all work on this fork, on every machine. Pass them on in every brief for a subagent.

### The checkout and finished work

- **`main` stays put.** The user builds and runs LightCraft from `main` in the main checkout. Never switch that checkout to another branch.
- **Worktrees.** Ongoing work happens only in git worktrees under `C:\Code\lightcraft-work\wt`, on branches from `main`.
- **Where it is stored.** On the user's Windows machine two folders are junctions to D:, because they filled C: (since 2027-01-01): `C:\Code\lightcraft-work` leads to `D:\AI\lightcraft-work`, and the main checkout's `target` to `D:\AI\lightcraft-target`. Always use the `C:\Code` paths. Never delete or recreate the junctions: to clear a folder, delete what is in it. The free space that matters for builds is that of D:. `D:\AI\LightCraft` is the user's photos, not ours.
- **Finished work into `main`.** When a piece of work is finished and checked, bring it into `main` in the main checkout. First check that the checkout is clean and that no build (`rustc`) is compiling from it. A running LightCraft, also under a waiting `cargo run`, is no reason to wait: changing source does not touch the running program, and finished work is to be available as soon as possible. Then tell the user it is in `main`. They build when they want to use LightCraft; don't build it for them.
- **Then push it.** Push `main` to the fork: `git -C <checkout> push origin main`. Push only commits that are verified as finished; check `git log origin/main..main` first, because another session may have committed meanwhile. Never force-push.
- **Upstream is read-only.** Never write to upstream `storytold/lightcraft`: no issues, comments, PRs or pushes.
- **Clean up when done.** Once the work is in `main` and pushed, as steps of their own: remove its worktree, then its branch; delete any build folder it made for itself; delete its logs and temporary files; then follow the `prune-lightcraft-build-cache` skill (in `~/.claude/skills`), which also clears old build caches. Rust build folders reach hundreds of GB.
  - Keep logs and temporary files where they are easy to find and delete: in the session's scratchpad, or in `C:\Code\lightcraft-work\logs\<worktree>\`, never loose in `C:\Code\lightcraft-work`.
- **Git steps one at a time.** Before moving a branch, check which branch each checkout has. Do clean-up (deleting a branch, removing a worktree) only as its own step, after the merge it depends on has succeeded.
- **Commit messages.** No issue numbers (`#N`). End each commit with the attribution trailer the session gives.

### Tickets

- **Every change has a fork ticket.** Before starting a piece of work, find or create its issue on `JS3910/lightcraft` (`docs/agents/issue-tracker.md`). A bug or an idea noticed on the way gets a ticket of its own. When the work is in `main` and pushed, close the ticket with a comment naming its commits. Merging upstream and making the merge build need no ticket.
- **Everything is meant to go upstream eventually**, except perhaps the image-generator features (models, LoRAs, SwarmUI generations), which upstream may find too specialized.
- **Every ticket says where it stands upstream**, with one label: `upstream: proposed` (an upstream issue or PR of ours exists: name it in the body in plain words, never as a link), `upstream: candidate` (not proposed yet, or only partly), `upstream: superseded` (upstream's own version, or another contributor's PR, covers it), `upstream: unsure` (may be outside upstream's scope; the user decides before it is proposed), `upstream: fork only` (the fork's own tooling or process, which never goes upstream) or `upstream: converged` (a divergence that has ended: its converge ticket closed as done and `main` uses upstream's version). Change the label when that changes, for example when a PR is opened upstream: remove the old `upstream:` label in the same edit, so a ticket never carries two. `upstream: converged` replaces whichever label the ticket had.
- **Why:** the tickets are the overview of what the fork has and what is still to offer upstream. On 2026-12-19, 26 changes had reached `main` without one and had to be back-filled.

### Building and testing

- **Build only to verify.** Compile and test only to check a change. Never build the app for the user to run, and don't ask them to rebuild after each merge: finished work piles up in `main`, and the user builds once when they want to use LightCraft.
- **One heavy job at a time, machine-wide.** Every `cargo` command except `cargo fmt`, and every measurement (model scripts, timing runs, the app run for a test), runs under the machine's lock, from every session alike, so jobs take turns instead of sharing the CPU and memory. Wrap the job:
  ```powershell
  & C:\Code\lightcraft-work\heavy.ps1 -What '<worktree>: <what runs>' { $env:LIGHTCRAFT_GPU = '0'; cargo test -p lightcraft-ui-egui --lib tests::people:: }
  ```
  - A job that finds the lock taken prints who holds it and waits; that can take long, so start a long job in the background and wait for its notice.
  - One wrapped job per step: don't hold the lock across thinking, editing or a wait for the user, and don't run anything heavy beside it.
  - The script sets below-normal priority itself and lets go of the lock when the job ends, even if it is stopped or killed.
  - **Long jobs go last.** A long run on this machine happens only when the user allows it for that case (see "A local long run only with leave"). It is wrapped with `-Long`: it waits until no job holds or waits for the lock, then runs at idle priority beside the queue, so ordinary jobs keep taking turns and get the CPU first. Only one long job runs at a time.
  - **Why:** five sessions once built and tested at the same time; the machine was unusable, a test run took an hour instead of six minutes, and timing tests failed that pass on a quiet machine. Later, one whole-workspace run held the lock for over an hour while 8-second checks waited behind it.
- **Every run must earn its time.** Before any `cargo` command except `cargo fmt`, ask what you would do differently for each result it can give. If the answer is the same either way, don't run it. These rules go before any skill, brief or habit that asks for more runs, the red step of `tdd` included.
  - **Nothing that is known to fail.** Don't run a new test before the code it tests exists, and don't take a fix out to watch its test fail. Instead, read the test against the old code and name the assertion that would fail. Allowed only when a failure tells you something you can't get by reading: reproducing a bug whose cause is unknown.
  - **Nothing before it is needed.** Write all of the code and its tests first, read the diff through, then compile. No `cargo build` or `cargo check` to see whether it compiles so far: the test run shows that. Build an executable only when it is about to be run for something the tests can't show.
  - **One run per finished piece.** Put the tests, pictures and other jobs it needs in one wrapped job. Collect every failure from that run and fix them all before the next one, which covers only what failed and what the fix touches.
  - **Never the same code twice.** A result holds until the code changes. No new run after a merge that leaves the tested tree as it was, after a change to documents or comments alone, or to confirm a result that a log already shows. After a merge that brought other code, test only the modules where both sides meet.
  - **Known failures once.** When a check fails for a reason outside your work, write down the way around it at once, in the ticket or the shared notes, and use it from the first run on.
  - **Clippy once**, on the changed packages, when the whole piece of work is finished. For work split into tickets on an integration branch that is at the end of the branch, not per ticket or merge.
  - **The full suite once, last.** The fork's CI runs when everything is on the branch that goes into `main` and the review's faults are fixed. Never halfway, for an early signal, or per ticket. If it fails, fix every failure, run those tests here by name, then start it once more.
  - **Report it.** Say which checks were left out and why; never call something tested that did not run.
  - **Why:** builds take turns, so each needless one holds up every session. On 2026-12-28, building the Keywords panel took over seven hours for six of 20 tickets: agents ran tests they knew would fail, each merge repeated tests that had just passed on the same code, and a full CI run was started halfway.
- **Only targeted tests here.** On this machine run only a named test or one module's tests (`cargo test -p <package> --lib <module>::`), plus `cargo fmt` and `cargo clippy` on the packages you changed. Nothing larger runs locally: not `cargo xtask ci --quick` (it runs every test of each changed package, for `ui-egui` the whole UI suite), not a whole package's tests, not a full `cargo xtask ci`.
- **Everything larger on the fork's CI.** For `ci --quick`-sized checks and up (once, before merging finished work into `main`, when the user asks for a full run, before a pull request to upstream, which needs the user's permission each time), push the branch to the fork (never `main` for this) and run `& C:\Code\lightcraft-work\fork-ci.ps1 -Branch <branch>` in the background. It starts the CI, waits, reruns once each job that failed on a timeout or on infrastructure, and prints the run's result as JSON with the failing jobs and tests. The fork is public, so its runners cost nothing, and a run takes about 40 minutes without loading this machine.
- **A local long run only with leave.** Run a whole suite here (with `-Long`) only when the user allows it for that case, for example when GitHub is down, and say why.
- **Why:** whole-suite runs here took the machine from every other session for up to an hour, and `ci --quick` is one of them (for `ui-egui`, the whole UI suite). A local script that ran every step of `cargo xtask ci` was retired on 2026-12-21 for the same reason.
- **GPU off for tests.** Set `$env:LIGHTCRAFT_GPU = '0'` for every `cargo test` and `cargo xtask ci`, so the GPU tests skip.
  - **Why:** `lightcraft_gpu`'s out-of-memory test fills the card. On Windows, Direct3D 12 spills the overflow into system RAM, and the test took nearly all of a 128 GB machine (fork issue #22).
  - **Running GPU tests:** only when the user asks for it, and never that test.
- **One warm build folder.** Since jobs take turns, every session builds into the same folder, `C:\Code\lightcraft-work\targets\shared` (`CARGO_TARGET_DIR`), instead of making one of its own, which costs a full build and many GB. Never delete a build folder while anything uses it.
  - Cargo judges a workspace crate fresh by file times, so a worktree can link what another worktree just built there. If a check reports code your worktree does not contain, set a new modified time on the worktree's `.rs` and `Cargo.toml` files and run it again.
- **Control ports.** Each agent that runs the app uses its own control port in 18000–19999.
- **Optional fonts.** If `CRAFT_FONTS_DIR` isn't set, the build warns that Chinese and Japanese text will show as boxes. Clone `storytold/craft-fonts` next to the checkout and set `CRAFT_FONTS_DIR` as a user environment variable.

### Shell

- **PowerShell only.** Use plain syntax: no Git Bash, no `cmd /c`, no `start`, no quoting tricks.
- **Multi-line text.** Write commit bodies, issue comments and PR bodies to a file with the editor tool, and pass the file (`--body-file`, `-F`).
- **Why:** a `cmd /c 'start "" …'` launch once had its quotes escaped and left a "Windows cannot find '\\'" dialog on the user's screen.

### Subagents

- **Their work is your work.** Never report it as "the agent did it".
- **Check before you trust.** Before merging or reporting a subagent's work, check its CI summary, `git status` and its commits yourself.
