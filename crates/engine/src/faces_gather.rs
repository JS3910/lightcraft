//! Gathering faces of one person: stacks and single faces (each a *unit*: faces that go together) are put in groups. A unit joins
//! the group it is closest to when more than half of the pairs of its faces with the group's are at least as alike as a bar;
//! else it begins a group of its own. Groups never join each other, so a chain of look-alikes, each like the next, never
//! makes one group of two people.
//!
//! It knows nothing of names, and nothing here decides whether a group is worth showing: the bar comes from
//! [`crate::faces_joining`] and the checks of a group are in [`crate::faces_checks`].
//!
//! The same faces are grouped at several bars at once, since comparing the faces is what costs. Every face is compared with
//! every other one, in blocks that stay in the processor's cache (as [`crate::faces_stack`] does). What was grouped stays grouped:
//! a later call compares only the faces that are new, unless so many are that beginning again gives better groups
//! ([`Groups::is_worn`]).

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use lightcraft_faces::matching;
use rayon::prelude::*;

use crate::faces_arrange::{Face, Key};

/// About how many faces are compared with those before them at a time.
const BLOCK: usize = 256;

/// Faces compared with a whole block before the next ones are fetched from memory.
const TILE: usize = 64;

/// Faces a thread compares with a block between two looks at the cancel flag.
const SLICE: usize = 1024;

/// A face, and what it looks like ([`Face::look`]): another embedding of the same face is another face here.
type Id = (Key, u64);

fn id(f: &Face) -> Id {
    (f.key(), f.look)
}

struct Member {
    id: Id,
    embedding: Arc<[f32]>,
}

/// Faces in groups, at each of a few bars.
pub(crate) struct Groups {
    /// From the lowest to the highest.
    bars: Vec<f32>,
    faces: Vec<Member>,
    known: HashSet<Id>,
    /// The group each face is in at each bar: a row of [`Groups::bars`] for each face.
    group: Vec<u32>,
    /// How many faces each group has, for each bar.
    sizes: Vec<Vec<usize>>,
    /// How many faces there were when it was begun ([`Groups::is_worn`]), and how many joined and left since.
    first: usize,
    joined: usize,
    left: usize,
    /// How many comparisons of two faces were made since [`Groups::forget_cost`].
    pub compared: usize,
}

/// How often the pairs of a unit with a group reach the bar: by the unit (its place in the block), the bar and the group.
type Hits = HashMap<(u32, u32, u32), usize>;

impl Groups {
    /// No faces yet; `bars` from the lowest to the highest.
    pub fn new(bars: Vec<f32>) -> Groups {
        let sizes = vec![Vec::new(); bars.len()];
        Groups { bars, faces: Vec::new(), known: HashSet::new(), group: Vec::new(), sizes, first: 0, joined: 0, left: 0, compared: 0 }
    }

    pub fn bars(&self) -> &[f32] {
        &self.bars
    }

    pub fn forget_cost(&mut self) {
        self.compared = 0;
    }

    /// Whether, with `faces` the ones there are now, more than a fifth of those it was begun with would have joined since, or more
    /// than half have left: units are put in place biggest first, and what comes later finds groups that it had no part in.
    pub fn is_worn(&self, faces: &HashSet<Id>) -> bool {
        let new = faces.iter().filter(|f| !self.known.contains(f)).count();
        let gone = self.faces.iter().filter(|f| !faces.contains(&f.id)).count();
        (self.joined + new) * 5 > self.first || (self.left + gone) * 2 > self.first
    }

    /// What [`Groups::is_worn`] and [`Groups::keep`] are asked with.
    pub fn ids<'a>(faces: impl Iterator<Item = &'a Face>) -> HashSet<Id> {
        faces.map(id).collect()
    }

    /// Take out the faces that are not among `faces`. The others stay as they are.
    pub fn keep(&mut self, faces: &HashSet<Id>) {
        let (width, before) = (self.bars.len(), self.faces.len());
        let stays: Vec<bool> = self.faces.iter().map(|f| faces.contains(&f.id)).collect();
        if stays.iter().all(|s| *s) || width == 0 {
            return;
        }
        let mut group = Vec::with_capacity(self.group.len());
        for (row, _) in self.group.chunks(width).zip(&stays).filter(|(_, s)| **s) {
            group.extend_from_slice(row);
        }
        self.group = group;
        let mut stays = stays.into_iter();
        self.faces.retain(|_| stays.next().unwrap_or(false));
        self.known.retain(|f| faces.contains(f));
        self.left += before - self.faces.len();
        self.sizes.iter_mut().flatten().for_each(|n| *n = 0);
        for row in self.group.chunks(width) {
            for (sizes, g) in self.sizes.iter_mut().zip(row) {
                if let Some(n) = sizes.get_mut(*g as usize) {
                    *n += 1;
                }
            }
        }
    }

    /// Put each of `units` in the group it is closest to, or in one of its own, one after the other: the biggest should come first.
    /// Faces that have their place already keep it, and the rest of their unit goes by itself. `None` when `cancel` was set (some
    /// of the units have their place then). `progress` is told which part of the work is done.
    pub fn place(&mut self, units: &[Vec<&Face>], cancel: &AtomicBool, progress: &(dyn Fn(f64) + Sync)) -> Option<()> {
        let new: Vec<Vec<&Face>> = units
            .iter()
            .map(|u| u.iter().copied().filter(|f| self.known.insert(id(f))).collect::<Vec<_>>())
            .filter(|u: &Vec<&Face>| !u.is_empty())
            .collect();
        let count: usize = new.iter().map(Vec::len).sum();
        if self.faces.is_empty() {
            self.first = count;
        } else {
            self.joined += count;
        }
        // (each face is compared with those before it, so the work grows with the square)
        let square = |n: usize| (n as f64) * (n as f64);
        let (start, whole) = (square(self.faces.len()), square(self.faces.len() + count) - square(self.faces.len()));
        let mut rest = &new[..];
        while !rest.is_empty() {
            let mut faces = 0;
            let fits = rest.iter().take_while(|u| {
                faces += u.len();
                faces <= BLOCK
            });
            let (block, after) = rest.split_at_checked(fits.count().max(1))?;
            self.place_block(block, cancel)?;
            progress((square(self.faces.len()) - start) / whole.max(1.0));
            rest = after;
        }
        Some(())
    }

    /// How many of the bars two faces reach.
    fn reached(&self, a: &[f32], b: &[f32]) -> usize {
        // (nearly every pair is of two people and reaches none)
        match (matching::cosine(a, b), self.bars.first()) {
            (Some(c), Some(lowest)) if c >= *lowest => self.bars.partition_point(|bar| *bar <= c),
            _ => 0,
        }
    }

    fn place_block(&mut self, block: &[Vec<&Face>], cancel: &AtomicBool) -> Option<()> {
        let width = self.bars.len();
        let rows: Vec<(u32, &[f32])> = block.iter().zip(0u32..).flat_map(|(u, n)| u.iter().map(move |f| (n, &f.embedding[..]))).collect();
        let mut hits: Hits = HashMap::new();
        for part in rows.chunks(BLOCK) {
            let slices: Vec<Vec<((u32, u32, u32), usize)>> = self
                .faces
                .par_chunks(SLICE)
                .zip(self.group.par_chunks(SLICE * width.max(1)))
                .map(|(faces, group)| (!cancel.load(Ordering::Relaxed)).then(|| self.compare(part, faces, group)))
                .collect::<Option<_>>()?;
            for (at, n) in slices.into_iter().flatten() {
                *hits.entry(at).or_default() += n;
            }
        }
        // the units of a block with each other: (the later one, the earlier one, how many bars) for each pair
        let within: Vec<(u32, u32, usize)> = if block.len() < 2 {
            Vec::new()
        } else {
            let pairs = |(i, (u, a)): (usize, &(u32, &[f32]))| -> Vec<(u32, u32, usize)> {
                let before = rows.get(..i).unwrap_or_default().iter().filter(|(v, _)| v != u);
                before.map(|(v, b)| (*u, *v, self.reached(a, b))).filter(|(_, _, n)| *n > 0).collect()
            };
            rows.par_iter().enumerate().flat_map_iter(pairs).collect()
        };
        let mut within = within.into_iter().peekable();
        self.compared += rows.len() * self.faces.len() + if block.len() < 2 { 0 } else { rows.len() * (rows.len() - 1) / 2 };
        let mut by_unit: Vec<Vec<HashMap<u32, usize>>> = vec![vec![HashMap::new(); width]; block.len()];
        for ((u, b, g), n) in hits {
            if let Some(of) = by_unit.get_mut(u as usize).and_then(|x| x.get_mut(b as usize)) {
                *of.entry(g).or_default() += n;
            }
        }
        let mut placed: Vec<Vec<u32>> = Vec::with_capacity(block.len());
        for ((unit, mut near), n) in block.iter().zip(by_unit).zip(0u32..) {
            while let Some((_, v, bars)) = within.next_if(|(u, _, _)| *u == n) {
                for (near, g) in near.iter_mut().zip(placed.get(v as usize).into_iter().flatten()).take(bars) {
                    *near.entry(*g).or_default() += 1;
                }
            }
            let mut home = Vec::with_capacity(width);
            for (near, sizes) in near.iter().zip(&mut self.sizes) {
                let g = closest(near, sizes, unit.len()).unwrap_or(sizes.len());
                if g == sizes.len() {
                    sizes.push(0);
                }
                if let Some(size) = sizes.get_mut(g) {
                    *size += unit.len();
                }
                home.push(u32::try_from(g).ok()?);
            }
            placed.push(home);
        }
        for (unit, home) in block.iter().zip(&placed) {
            for f in unit {
                self.faces.push(Member { id: id(f), embedding: f.embedding.clone() });
                self.group.extend_from_slice(home);
            }
        }
        Some(())
    }

    /// The pairs of `rows` (each a unit's number and a face of it) with some of the `faces` that have their place, whose groups are
    /// `group`: how many reach the bar, by unit, bar and group.
    fn compare(&self, rows: &[(u32, &[f32])], faces: &[Member], group: &[u32]) -> Vec<((u32, u32, u32), usize)> {
        let width = self.bars.len().max(1);
        // (of one row: which faces it is like, and how many bars it reaches with each)
        let mut like: Vec<Vec<(u32, u32)>> = vec![Vec::new(); rows.len()];
        for (tile, first) in faces.chunks(TILE).zip((0u32..).step_by(TILE)) {
            for ((_, a), like) in rows.iter().zip(&mut like) {
                for (b, at) in tile.iter().zip(first..) {
                    let bars = self.reached(a, &b.embedding);
                    if bars > 0 {
                        like.push((at, bars as u32));
                    }
                }
            }
        }
        let mut hits: Hits = HashMap::new();
        for ((unit, _), like) in rows.iter().zip(like) {
            for (at, bars) in like {
                let of = group.get(at as usize * width..).unwrap_or_default();
                for (g, bar) in of.iter().zip(0..bars) {
                    *hits.entry((*unit, bar, *g)).or_default() += 1;
                }
            }
        }
        hits.into_iter().collect()
    }

    /// The group of each face at the bar number `bar`, with which face it is.
    pub fn at(&self, bar: usize) -> impl Iterator<Item = (Id, u32)> + '_ {
        let of = move |row: &[u32]| row.get(bar).copied();
        self.faces.iter().zip(self.group.chunks(self.bars.len().max(1))).filter_map(move |(f, row)| Some((f.id, of(row)?)))
    }

    /// How many faces the group `group` has at the bar number `bar`.
    pub fn size(&self, bar: usize, group: u32) -> usize {
        self.sizes.get(bar).and_then(|s| s.get(group as usize)).copied().unwrap_or(0)
    }
}

/// The group that the most of a unit's pairs with it reach the bar in, when that is more than half of them (`near`: how many do; `unit`:
/// how many faces the unit has). Of groups that are equally close the biggest, then the first.
fn closest(near: &HashMap<u32, usize>, sizes: &[usize], unit: usize) -> Option<usize> {
    let share = |(g, hits): (&u32, &usize)| {
        let size = *sizes.get(*g as usize)?;
        let pairs = size * unit;
        (hits * 2 > pairs).then(|| (*hits as f64 / pairs.max(1) as f64, size, *g))
    };
    let best = near.iter().filter_map(share).max_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)).then(b.2.cmp(&a.2)))?;
    Some(best.2 as usize)
}
