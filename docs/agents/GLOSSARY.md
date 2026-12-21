# The fork and upstream

The words for how this fork (`JS3910/lightcraft`) relates to upstream (`storytold/lightcraft`): what it keeps, what it offers, and how the two are brought together. LightCraft's own vocabulary (faces, people, stacks, cull) stays in the project's docs, such as `docs/faces.md`.

## Where work stands

**Fork ticket**:
An issue on the fork that records one change, idea or bug of ours and where it stands upstream.
_Avoid_: task, card

**Upstream counterpart**:
The upstream issue or pull request that a fork ticket corresponds to, named in plain words, never as a link.
_Avoid_: upstream link, upstream reference

**Divergence**:
A deliberate difference between the fork's `main` and upstream's, kept until its end condition is met; every divergence is a fork ticket.
_Avoid_: fork patch, local change, sync choice

**End condition**:
What ends a divergence: our upstream pull request merged, upstream merged its own version, or upstream declined it.

**Converge**:
To replace a divergence with upstream's version once its end condition is met, keeping only what upstream left out.
_Avoid_: port back, re-sync

**Converged**:
The state of a fork ticket whose change upstream now has and whose `main` uses upstream's version.

## Offering work upstream

**Ready to contribute**:
A fork ticket whose work is in `main` and that has not yet been proposed upstream.
_Avoid_: pending upstream

**Possibly superseded**:
A fork ticket for which upstream may already have an equivalent, waiting for the user to judge.

**Chance to contribute**:
A new upstream issue that asks for something the fork has already built.

## Claims

**Claim**:
A statement on an upstream issue that someone is working on it, as defined in craft-contrib's claims standard.

**At-risk claim**:
A claim of ours that is close to lapsing because no visible progress followed it.

**Lapsed claim**:
A claim that is no longer live under the claims standard.
_Avoid_: expired claim, dead claim

**Claimed elsewhere**:
An upstream issue that someone else has claimed while the fork has its own version of the work.

## Keeping in step

**Sync**:
Merging upstream's `main` into the fork's `main`.
_Avoid_: rebase, update

**Check-in**:
One run of the `/checkin` routine, covering everything that has happened since the previous one.
_Avoid_: daily, standup
