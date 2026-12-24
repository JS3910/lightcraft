//! Stacks of the Unnamed faces: faces that are virtually certain to be the same person, whatever name each of them would be
//! suggested, shown as one tile. Computed, never stored: a stack is the result of stacking the unnamed faces as they are now, and
//! it becomes a person only when it is named (the name goes onto each face box, as for any face).
//!
//! Nothing here touches the session; [`crate::faces_arrange::arrange`] calls it on the thread of the run that puts the
//! Unnamed faces in order, so it is cancellable and reports in that run's activity row.
//!
//! **The bar** ([`Calibration`]) is what two faces must reach (cosine of their embeddings, the measure the suggestions use) to
//! be alike enough to stack. It comes from the library's own named faces: the 99.9th percentile ([`BAR_PERCENTILE`]) of the
//! similarities between faces named as different people, plus [`BAR_MARGIN`], kept between [`MIN_BAR`] and [`MAX_BAR`] (and
//! [`MIN_BAR`] while there are fewer than [`MIN_PAIRS`] such pairs).
//!
//! **No chaining.** A face joins a stack only when it reaches the bar against *every* face in it, so A like B and B like C
//! with A not like C never end up together.
//!
//! **Every pair is compared.** No face is left out of a stack because a shortcut did not look at it. That is billions of
//! comparisons in a library of hundreds of thousands of faces, so the search goes through memory in blocks (`Work::alikes`) and a
//! later run compares only the faces that are new to it. The cost is measured in `docs/faces.md`.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use lightcraft_faces::matching;
use rayon::prelude::*;

use crate::faces_arrange::{Face, Key, Person};

/// The lowest the bar ever is. The suggestion bars of the known models are 0.40 and 0.55 (cosine of a face against a person's
/// two closest faces); two faces of one person photographed in the same hour rarely reach 0.75 in the weaker model, so it is
/// clearly stricter than any suggestion, as stacking names faces nobody looked at one by one.
pub(crate) const MIN_BAR: f32 = 0.75;

/// The highest the bar ever is: one lookalike or mislabelled pair in a large library must not make stacking impossible.
pub(crate) const MAX_BAR: f32 = 0.85;

/// What is added to the percentile of the similarities between faces named as different people, so that faces just under what
/// two different people reach never stack.
pub(crate) const BAR_MARGIN: f32 = 0.05;

/// Which share of the similarities between faces of different people the bar is above (the 99.9th percentile): a handful of
/// lookalike or mislabelled pairs in a large library do not move it.
pub(crate) const BAR_PERCENTILE: f64 = 0.999;

/// Fewest pairs of faces of different people a percentile is taken of; with fewer the bar is [`MIN_BAR`].
pub(crate) const MIN_PAIRS: u64 = 1000;

/// Most faces whose look-alikes are looked for at a time: they and a [`TILE`] fit in a processor's own cache (128 KB at 128 numbers a
/// face, 512 KB at 512).
const BLOCK: usize = 256;

/// Faces compared with a whole block before the next ones are fetched from memory.
const TILE: usize = 64;

/// Faces a thread compares with a block between two looks at the cancel flag.
const SLICE: usize = 1024;

/// About how many look-alikes one search keeps (12 bytes each while it runs, then 8): a block of a person in tens of thousands of
/// photos has more, and is searched in smaller parts.
const MAX_PAIRS: usize = 4_000_000;

/// Comparisons not worth handing out to other threads.
const SERIAL: usize = 20_000;

/// Most faces a stack holds: a face joins only after a comparison with every face already in it, so this bounds what one join costs.
pub(crate) const MAX_STACK: usize = 4500;

/// How many bins the similarities of different people are counted in, from -1 to 1 (a bin is 0.001 wide).
const BINS: usize = 2000;

/// Which of the [`BINS`] the cosine `c` is counted in (`None` when it is not a number).
fn bin_of(c: f32) -> Option<usize> {
    c.is_finite().then(|| (((c.clamp(-1.0, 1.0) + 1.0) / 2.0 * BINS as f32) as usize).min(BINS - 1))
}

/// The cosine at the top of bin `i`.
fn bin_top(i: usize) -> f32 {
    (-1.0 + 2.0 * (i + 1) as f32 / BINS as f32).min(1.0)
}

/// How many pairs of faces of two people fall in each bin, added to `into` (`sign` is +1 to count them, -1 to take them away
/// again).
fn count_between(into: &mut [i64], sign: i64, a: &[Arc<[f32]>], b: &[Arc<[f32]>]) {
    for x in a {
        for y in b {
            if let Some(i) = matching::cosine(x, y).and_then(bin_of)
                && let Some(n) = into.get_mut(i)
            {
                *n += sign;
            }
        }
    }
}

/// What is kept of one person: their fingerprint when they were counted, and their faces then.
struct Counted {
    fingerprint: u64,
    faces: Vec<Arc<[f32]>>,
}

/// How alike the faces of different people are, counted for the stacking bar: the similarity of every face of a person to every
/// face of every other person, in a histogram of [`BINS`] bins. A naming costs what it changed: only the pairs that
/// involve a person whose faces changed are taken away (as they were) and counted again (as they are).
#[derive(Default)]
pub(crate) struct Calibration {
    people: HashMap<String, Counted>,
    bins: Vec<u64>,
}

impl Calibration {
    /// The bar for `people` (see [`bar_from`]). `None` when `cancel` was set (the counts are then as they were).
    pub fn bar(&mut self, people: &[Person], cancel: &AtomicBool) -> Option<f32> {
        let prints: HashMap<&str, u64> = people.iter().map(|p| (p.key.as_str(), p.fingerprint())).collect();
        let same = |key: &str, print: u64| self.people.get(key).is_some_and(|c| c.fingerprint == print);
        // the people whose pairs are no longer true: changed, or gone; and those whose pairs are not counted yet
        let stale: Vec<(&str, &Counted)> =
            self.people.iter().filter(|(k, _)| !prints.get(k.as_str()).is_some_and(|p| same(k, *p))).map(|(k, c)| (k.as_str(), c)).collect();
        let fresh: Vec<&Person> = people.iter().filter(|p| !same(&p.key, p.fingerprint())).collect();
        let stale_keys: HashSet<&str> = stale.iter().map(|(k, _)| *k).collect();
        let fresh_keys: HashSet<&str> = fresh.iter().map(|p| p.key.as_str()).collect();
        let stopped = AtomicBool::new(false);
        let work = |old: bool| {
            let zero = || vec![0i64; BINS];
            let add = |mut a: Vec<i64>, b: Vec<i64>| {
                a.iter_mut().zip(b).for_each(|(x, y)| *x += y);
                a
            };
            // (a pair of two people who both changed is counted once, by the one with the lower key)
            let each = |key: &str, faces: &[Arc<[f32]>], acc: &mut Vec<i64>| {
                if cancel.load(Ordering::Relaxed) {
                    stopped.store(true, Ordering::Relaxed);
                    return;
                }
                if old {
                    for (other, c) in &self.people {
                        if other != key && !(stale_keys.contains(other.as_str()) && other.as_str() < key) {
                            count_between(acc, -1, faces, &c.faces);
                        }
                    }
                } else {
                    for q in people {
                        if q.key != key && !(fresh_keys.contains(q.key.as_str()) && q.key.as_str() < key) {
                            count_between(acc, 1, faces, &q.faces);
                        }
                    }
                }
            };
            if old {
                stale
                    .par_iter()
                    .fold(zero, |mut acc, (k, c)| {
                        each(k, &c.faces, &mut acc);
                        acc
                    })
                    .reduce(zero, add)
            } else {
                fresh
                    .par_iter()
                    .fold(zero, |mut acc, p| {
                        each(&p.key, &p.faces, &mut acc);
                        acc
                    })
                    .reduce(zero, add)
            }
        };
        let (gone, new) = (work(true), work(false));
        if stopped.load(Ordering::Relaxed) || cancel.load(Ordering::Relaxed) {
            return None;
        }
        if self.bins.len() != BINS {
            self.bins = vec![0; BINS];
        }
        for ((bin, a), b) in self.bins.iter_mut().zip(gone).zip(new) {
            *bin = bin.saturating_add_signed(a + b);
        }
        self.people = people.iter().map(|p| (p.key.clone(), Counted { fingerprint: p.fingerprint(), faces: p.faces.clone() })).collect();
        Some(bar_from(&self.bins))
    }

    /// The counts, for the tests: how many pairs of faces of different people are in each bin.
    #[cfg(test)]
    pub fn counts(&self) -> &[u64] {
        &self.bins
    }
}

/// The bar the similarities of different people give (`bins`: how many pairs fall in each [`BINS`] bin): [`BAR_PERCENTILE`] of
/// them (the top of the bin it falls in) plus [`BAR_MARGIN`], kept between [`MIN_BAR`] and [`MAX_BAR`]. With fewer than
/// [`MIN_PAIRS`] pairs a percentile says nothing, so it is [`MIN_BAR`].
pub(crate) fn bar_from(bins: &[u64]) -> f32 {
    let pairs: u64 = bins.iter().sum();
    if pairs < MIN_PAIRS {
        return MIN_BAR;
    }
    let want = (pairs as f64 * BAR_PERCENTILE).ceil() as u64;
    let mut seen = 0u64;
    let at = bins.iter().position(|n| {
        seen += n;
        seen >= want
    });
    at.map_or(MIN_BAR, |i| (bin_top(i) + BAR_MARGIN).clamp(MIN_BAR, MAX_BAR))
}

/// What a run keeps of the stacks for the next one.
#[derive(Default)]
pub(crate) struct StackState {
    bar: u32,
    /// The stacks, each as (face, [`Face::look`]) of its faces: what a face rejects does not matter here.
    stacks: Vec<Vec<(Key, u64)>>,
    /// The faces that were looked at against every other face without a stack (and found no stack).
    seen: HashSet<(Key, u64)>,
    /// How many comparisons of two faces the last [`stack`] made.
    pub last_compared: usize,
    /// How many faces the last [`stack`] had to look for look-alikes for (the others were kept as they were).
    pub last_new: usize,
}

/// Why a search of [`Work::alikes`] gave nothing.
enum Stop {
    Cancelled,
    /// More than [`MAX_PAIRS`] pairs: ask about fewer faces at a time.
    TooMany,
}

/// The work of one [`stack`] call.
struct Work<'a> {
    faces: &'a [&'a Face],
    bar: f32,
    cancel: &'a AtomicBool,
    compared: AtomicUsize,
}

impl<'a> Work<'a> {
    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    fn embedding(&self, f: usize) -> &'a [f32] {
        self.faces.get(f).map_or(&[], |x| &x.embedding[..])
    }

    /// Whether `c` reaches the bar against every one of `members`. The last to join are looked at first: they are the least like the
    /// face the stack began with, so a face that does not fit is found out soonest.
    fn fits(&self, members: &[usize], c: usize) -> bool {
        let e = self.embedding(c);
        let odd = members.iter().rev().position(|m| !matching::cosine(self.embedding(*m), e).is_some_and(|s| s >= self.bar));
        self.compared.fetch_add(odd.map_or(members.len(), |i| i + 1), Ordering::Relaxed);
        odd.is_none()
    }

    /// For each of `from` the places in `among` that reach the bar against it, the most alike first (ties: the lower place), by
    /// comparing every one with every other. The faces are taken in tiles small enough to stay in the processor's cache while the
    /// whole of `from` goes past them: what limits a plain loop here is fetching the faces from memory, not comparing them.
    fn alikes(&self, from: &[usize], among: &[&[f32]]) -> Result<Vec<Vec<(f32, u32)>>, Stop> {
        let from: Vec<&[f32]> = from.iter().map(|f| self.embedding(*f)).collect();
        let found = AtomicUsize::new(0);
        let slice = |(n, slice): (usize, &[&[f32]])| {
            if self.cancelled() {
                return Err(Stop::Cancelled);
            }
            if from.len() > 1 && found.load(Ordering::Relaxed) > MAX_PAIRS {
                return Err(Stop::TooMany);
            }
            let mut pairs: Vec<(u32, u32, f32)> = Vec::new();
            for (t, tile) in slice.chunks(TILE).enumerate() {
                let first = n * SLICE + t * TILE;
                for (f, a) in from.iter().enumerate() {
                    for (g, b) in tile.iter().enumerate() {
                        if let Some(c) = matching::cosine(a, b).filter(|c| *c >= self.bar) {
                            pairs.push((f as u32, (first + g) as u32, c));
                        }
                    }
                }
            }
            found.fetch_add(pairs.len(), Ordering::Relaxed);
            self.compared.fetch_add(from.len() * slice.len(), Ordering::Relaxed);
            Ok(pairs)
        };
        let parts: Vec<Vec<(u32, u32, f32)>> = among.par_chunks(SLICE).enumerate().map(slice).collect::<Result<_, Stop>>()?;
        let mut out: Vec<Vec<(f32, u32)>> = vec![Vec::new(); from.len()];
        for (f, g, c) in parts.into_iter().flatten() {
            if let Some(near) = out.get_mut(f as usize) {
                near.push((c, g));
            }
        }
        out.par_iter_mut().for_each(|near| near.sort_unstable_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1))));
        Ok(out)
    }

    /// [`Work::alikes`] of the first faces of `from`: as many as there are lists in the answer, at most `size`, which shrinks while
    /// the faces have very many look-alikes and grows back to [`BLOCK`]. `None` when cancelled.
    fn next_alikes(&self, size: &mut usize, from: &[usize], among: &[&[f32]]) -> Option<Vec<Vec<(f32, u32)>>> {
        loop {
            match self.alikes(from.get(..*size).unwrap_or(from), among) {
                Ok(lists) => {
                    *size = (*size * 2).min(BLOCK);
                    return Some(lists);
                }
                Err(Stop::TooMany) => *size = (*size / 8).max(1),
                Err(Stop::Cancelled) => return None,
            }
        }
    }

    /// Put each of `fresh` in the stack it fits, the one whose centre it is closest to, and return those that fit none. A face that
    /// reaches the bar against every face of a stack reaches it against the stack's centre too (the centre is their mean), so the
    /// centre tells which stacks are worth comparing face by face. `None` when cancelled.
    fn join(&self, stacks: &mut [Vec<usize>], fresh: &[usize]) -> Option<Vec<usize>> {
        let open: Vec<(usize, Vec<f32>)> = stacks
            .iter()
            .enumerate()
            .filter(|(_, m)| m.len() < MAX_STACK)
            .filter_map(|(s, m)| Some((s, centroid(m.iter().map(|m| self.embedding(*m)))?)))
            .collect();
        let centres: Vec<&[f32]> = open.iter().map(|(_, c)| &c[..]).collect();
        let before: Vec<usize> = stacks.iter().map(Vec::len).collect();
        let (mut left, mut rest, mut size) = (Vec::new(), fresh, BLOCK);
        while !rest.is_empty() {
            let near = self.next_alikes(&mut size, rest, &centres)?;
            let (block, after) = rest.split_at_checked(near.len())?;
            let homes: Vec<Option<usize>> = block
                .par_iter()
                .zip(near)
                .map(|(f, near)| {
                    let mut near = near.iter().filter_map(|(_, c)| open.get(*c as usize)).map(|(s, _)| *s);
                    near.find(|s| !self.cancelled() && stacks.get(*s).and_then(|m| m.get(..*before.get(*s)?)).is_some_and(|m| self.fits(m, *f)))
                })
                .collect();
            for (f, home) in block.iter().zip(homes) {
                // (two new faces that fit the stack may not fit each other)
                let stack = home.and_then(|s| Some((*before.get(s)?, stacks.get_mut(s)?)));
                match stack {
                    Some((old, m)) if m.len() < MAX_STACK && m.get(old..).is_some_and(|new| self.fits(new, *f)) => m.push(*f),
                    _ => left.push(*f),
                }
            }
            rest = after;
        }
        Some(left)
    }

    /// The stack that begins with `first`: each of `near` in turn joins when it reaches the bar against every face in it so far.
    /// `None` when cancelled.
    fn grow(&self, first: usize, near: &[usize]) -> Option<Vec<usize>> {
        let mut members = vec![first];
        for batch in near.chunks(BLOCK) {
            if self.cancelled() {
                return None;
            }
            let old = members.len();
            // (all of a batch against the faces that are there, on every thread when that is much, then against those that join before them)
            let fit: Vec<usize> = if old * batch.len() < SERIAL {
                batch.iter().copied().filter(|g| self.fits(&members, *g)).collect()
            } else {
                batch.par_iter().copied().filter(|g| self.fits(&members, *g)).collect()
            };
            for g in fit {
                if members.len() >= MAX_STACK {
                    return Some(members);
                }
                if members.get(old..).is_some_and(|new| self.fits(new, g)) {
                    members.push(g);
                }
            }
        }
        Some(members)
    }

    /// The stacks among the faces that have none: each of `left` in turn takes the faces of `pool` (which holds `left`) that are
    /// like it and like each other. Every one is compared with every face of `pool` that has no stack by then, but for the ones of
    /// `left` before it: they looked at it already, and one that found a look-alike without a stack made a stack with it. `None`
    /// when cancelled; `waiting` is told how many of `left` are still to be looked at.
    fn gather(&self, mut left: Vec<usize>, mut pool: Vec<usize>, waiting: &dyn Fn(usize)) -> Option<Vec<Vec<usize>>> {
        let mut settled = vec![false; self.faces.len()];
        let mut stacked = vec![false; self.faces.len()];
        let is = |flags: &[bool], f: usize| flags.get(f).copied().unwrap_or(true);
        let set = |flags: &mut [bool], f: usize| {
            if let Some(x) = flags.get_mut(f) {
                *x = true;
            }
        };
        let (mut stacks, mut size) = (Vec::new(), BLOCK);
        while !left.is_empty() {
            waiting(left.len());
            let among: Vec<&[f32]> = pool.iter().map(|g| self.embedding(*g)).collect();
            let lists = self.next_alikes(&mut size, &left, &among)?;
            for (f, near) in left.iter().zip(lists) {
                set(&mut settled, *f);
                if is(&stacked, *f) {
                    continue;
                }
                let near: Vec<usize> =
                    near.into_iter().filter_map(|(_, g)| pool.get(g as usize).copied()).filter(|g| g != f && !is(&stacked, *g)).collect();
                if near.is_empty() {
                    continue;
                }
                let members = self.grow(*f, &near)?;
                if members.len() >= 2 {
                    members.iter().for_each(|m| set(&mut stacked, *m));
                    stacks.push(members);
                }
            }
            left.retain(|f| !is(&settled, *f) && !is(&stacked, *f));
            pool.retain(|g| !is(&settled, *g) && !is(&stacked, *g));
        }
        Some(stacks)
    }
}

/// Stacks of `faces` (faces that may share a stack, in photo and region order) that are within `bar` of each other, every
/// face of a stack with every other. Each stack has at least two faces, its most typical face first; the biggest stacks
/// come first. `None` when `cancel` was set (`state` is then as it was). `progress` is told how many of the faces are done.
///
/// Every pair of faces is compared, but what the last call found is reused: a stack whose faces are all still there stays as it is
/// (a face that left dissolves its stack, and the faces are looked at again), a new face joins the stack it fits or looks for
/// look-alikes among the faces without a stack, and the faces looked at before are not compared with each other again. A changed
/// `bar` starts afresh.
pub(crate) fn stack(state: &mut StackState, faces: &[&Face], bar: f32, cancel: &AtomicBool, progress: &dyn Fn(usize)) -> Option<Vec<Vec<usize>>> {
    let w = Work { faces, bar, cancel, compared: AtomicUsize::new(0) };
    let cold = state.bar != bar.to_bits();
    let mut stacks: Vec<Vec<usize>> = Vec::new();
    if !cold {
        let at: HashMap<(Key, u64), usize> = faces.iter().enumerate().map(|(i, f)| ((f.key(), f.look), i)).collect();
        for old in &state.stacks {
            let members: Vec<usize> = old.iter().filter_map(|m| at.get(m).copied()).collect();
            if members.len() == old.len() {
                stacks.push(members);
            }
        }
    }
    let stacked: HashSet<usize> = stacks.iter().flatten().copied().collect();
    let free: Vec<usize> = (0..faces.len()).filter(|i| !stacked.contains(i)).collect();
    let fresh: Vec<usize> = free.iter().copied().filter(|i| cold || faces.get(*i).is_none_or(|f| !state.seen.contains(&(f.key(), f.look)))).collect();
    let new_count = fresh.len();
    // new faces join the stacks they fit
    let left = if stacks.is_empty() || fresh.is_empty() { fresh } else { w.join(&mut stacks, &fresh)? };
    // the others look for look-alikes among all the faces that have no stack
    let stacked: HashSet<usize> = stacks.iter().flatten().copied().collect();
    let pool: Vec<usize> = free.into_iter().filter(|i| !stacked.contains(i)).collect();
    stacks.extend(w.gather(left, pool, &|waiting| progress(faces.len().saturating_sub(waiting)))?);
    if w.cancelled() {
        return None;
    }
    progress(faces.len());
    for members in &mut stacks {
        typical_first(faces, members);
    }
    stacks.sort_by(|a, b| b.len().cmp(&a.len()).then(a.first().cmp(&b.first())));
    let stacked: HashSet<usize> = stacks.iter().flatten().copied().collect();
    state.bar = bar.to_bits();
    state.stacks = stacks.iter().map(|m| m.iter().filter_map(|i| faces.get(*i).map(|f| (f.key(), f.look))).collect()).collect();
    state.seen = (0..faces.len()).filter(|i| !stacked.contains(i)).filter_map(|i| faces.get(i).map(|f| (f.key(), f.look))).collect();
    state.last_compared = w.compared.load(Ordering::Relaxed);
    state.last_new = new_count;
    Some(stacks)
}

/// The mean of the embeddings `of` some faces, as a unit vector (`None` when they are not of one length).
fn centroid<'a>(of: impl Iterator<Item = &'a [f32]>) -> Option<Vec<f32>> {
    let mut sum: Option<Vec<f32>> = None;
    for e in of {
        let sum = sum.get_or_insert_with(|| vec![0f32; e.len()]);
        if e.len() != sum.len() {
            return None;
        }
        for (s, x) in sum.iter_mut().zip(e) {
            *s += x;
        }
    }
    let sum = sum?;
    let norm = sum.iter().map(|x| x * x).sum::<f32>().sqrt();
    (norm.is_finite() && norm > 1e-9).then(|| sum.into_iter().map(|x| x / norm).collect())
}

/// The faces `members` of a stack (places in `faces`) put with the one closest to the stack's centre first (ties: the lower place).
pub(crate) fn typical_first<F: std::borrow::Borrow<Face>>(faces: &[F], members: &mut [usize]) {
    let embedding = |m: &usize| faces.get(*m).map_or(&[][..], |f| &f.borrow().embedding[..]);
    let Some(centre) = centroid(members.iter().map(embedding)) else { return members.sort_unstable() };
    let closeness = |m: &usize| matching::cosine(embedding(m), &centre).unwrap_or(-1.0);
    let mut ranked: Vec<(f32, usize)> = members.iter().map(|m| (closeness(m), *m)).collect();
    ranked.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    members.iter_mut().zip(ranked).for_each(|(m, (_, ranked))| *m = ranked);
}

#[cfg(test)]
#[path = "faces_stack_tests.rs"]
mod tests;
