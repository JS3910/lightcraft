//! The checks a gathered group ([`crate::faces_gather`]) goes through before it is shown as a suggested person, in this order:
//! [`hangs_together`], [`names_two_people`], [`names_another`]. Faces are given by their place in the list they came from.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};

use lightcraft_faces::matching;
use rayon::prelude::*;

use crate::faces_arrange::Face;

/// Fewest faces a person has to be suggested for, and the part of the faces with a suggestion they have to be, for a group to be
/// said to name them.
const FEWEST: usize = 2;
const PART: f64 = 0.05;

/// Check 1: the faces of `group` that are like more than half of the others that stay (pairs that reach `bar`), after those that are
/// not have left, again and again until none does. A face joins when it is like most of the group as it is then; this looks at the
/// group as it became. `None` when `cancel` was set.
pub(crate) fn hangs_together(faces: &[Face], group: &[usize], bar: f32, cancel: &AtomicBool) -> Option<Vec<usize>> {
    let embeddings: Vec<&[f32]> = group.iter().map(|i| faces.get(*i).map_or(&[][..], |f| &f.embedding[..])).collect();
    let alike = |a: usize, b: usize| match (embeddings.get(a), embeddings.get(b)) {
        (Some(x), Some(y)) => a != b && matching::cosine(x, y).is_some_and(|c| c >= bar),
        _ => false,
    };
    let count = |a: usize, among: &[usize]| if cancel.load(Ordering::Relaxed) { 0 } else { among.iter().filter(|b| alike(a, **b)).count() };
    let mut stay: Vec<usize> = (0..group.len()).collect();
    let mut like: Vec<usize> = stay.par_iter().map(|a| count(*a, &stay)).collect();
    loop {
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        let others = stay.len().saturating_sub(1);
        let (kept, gone): (Vec<(usize, usize)>, Vec<(usize, usize)>) = stay.iter().copied().zip(like).partition(|(_, n)| n * 2 > others);
        if gone.is_empty() {
            return Some(kept.into_iter().filter_map(|(a, _)| group.get(a).copied()).collect());
        }
        let gone: Vec<usize> = gone.into_iter().map(|(a, _)| a).collect();
        like = kept.par_iter().map(|(a, n)| n.saturating_sub(count(*a, &gone))).collect();
        stay = kept.into_iter().map(|(a, _)| a).collect();
    }
}

/// How many faces each person is suggested for.
fn named(suggested: impl Iterator<Item = Option<usize>>) -> BTreeMap<usize, usize> {
    suggested.flatten().fold(BTreeMap::new(), |mut n, person| {
        *n.entry(person).or_default() += 1;
        n
    })
}

/// Check 2: whether the faces of a group, by what each is suggested by itself, name two people or more, each for at least
/// [`FEWEST`] faces and [`PART`] of those that are suggested anyone. Such a group is held back.
pub(crate) fn names_two_people(suggested: impl Iterator<Item = Option<usize>>) -> bool {
    let named = named(suggested);
    let all: usize = named.values().sum();
    named.values().filter(|n| **n >= FEWEST && **n as f64 >= PART * all as f64).count() >= 2
}

/// Check 3: whether each face of a group is suggested somebody else than the person most of them are (of as many, the first). Those
/// leave.
pub(crate) fn names_another(suggested: &[Option<usize>]) -> Vec<bool> {
    let most = named(suggested.iter().copied()).into_iter().max_by(|a, b| a.1.cmp(&b.1).then(b.0.cmp(&a.0))).map(|(person, _)| person);
    suggested.iter().map(|s| s.is_some() && *s != most).collect()
}
