//! Magnet faces: named faces that attract strangers, and so are left out of suggesting.
//!
//! One odd named face (somebody lying down, a face in profile, a box drawn wrong, a wrong name) can be the closest one to hundreds
//! of faces that are not that person. Such a face is told by what it does and by what it is: its person's suggestions rest on it
//! far more than on the rest of their faces, and it is unlike the rest of them. All of these have to hold, at the model's own
//! bar and margin (the *counting* setting, so that magnets do not move with how strict the suggestions shown are):
//!
//! - the person has at least [`MIN_SUGGESTIONS`] suggestions among the library's unnamed faces;
//! - the face is one of the person's two closest faces in at least one in [`ONE_IN`] of them;
//! - that is at least [`TIMES_EVEN`] times an even share, which is 2 divided by the person's number of named faces;
//! - its likeness to its own person (the similarity to the mean of their other faces) is among the lowest [`UNLIKE_PERCENT`] % of
//!   all named faces.
//!
//! What was found is left out and the search is made again, until it finds no more: the next odd face of the same person often
//! takes the place of the first. A face needs its person to have 10 named faces to be five times over an even share, and at most
//! a fifth of a person's faces can be found in one round, so everybody keeps more than two faces and leaving faces out never
//! raises a score.
//!
//! Nothing of this is kept from run to run except the magnets themselves, for the suggestions made outside a run.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};

use lightcraft_faces::matching;
use rayon::prelude::*;

use crate::faces_arrange::{Best, Candidate, Face, Input, Key, Person, Scorer, Settings, fingerprint};

/// Fewest suggestions a person has before one of their faces can be a magnet.
const MIN_SUGGESTIONS: usize = 20;
/// A magnet is one of the two closest faces in at least one in this many of its person's suggestions.
const ONE_IN: usize = 5;
/// ... and in at least this many times as many as an even share.
const TIMES_EVEN: usize = 5;
/// The part of all named faces, those least like their own person, that a magnet is in.
const UNLIKE_PERCENT: usize = 6;

/// A named face that is left out of suggesting, and why.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Magnet {
    pub at: Key,
    /// How many suggestions its person had when it was found, and in how many of them it was one of the two closest faces.
    pub suggestions: usize,
    pub used: usize,
    /// How many named faces the person had then (magnets found before are not counted).
    pub named: usize,
    /// Its similarity to the mean of the person's other faces.
    pub likeness: f32,
}

/// The magnets of a library.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Found {
    pub magnets: Vec<Magnet>,
    /// A face at most this much like its own person is unlike them (none with too few named faces to say).
    pub limit: Option<f32>,
}

impl Found {
    /// Which faces they are.
    pub fn keys(&self) -> HashSet<Key> {
        self.magnets.iter().map(|m| m.at).collect()
    }

    /// Another value for other magnets.
    pub fn print(&self) -> u64 {
        fingerprint(&self.magnets.iter().map(|m| m.at).collect::<Vec<_>>())
    }
}

/// The magnets, and what the unnamed faces look like without them.
pub(crate) struct Magnets {
    pub found: Found,
    /// The two best people without the magnets, of each face (its place in [`Input::faces`]) for which someone who has a magnet
    /// is one of the two best with every named face. For any other face they are the same two with the same scores.
    without: HashMap<usize, Best>,
}

impl Magnets {
    /// Who the face `i` is suggested to be, when `best` are its two best people with every named face.
    pub fn suggestion(&self, i: usize, best: &Best, settings: Settings) -> Option<Candidate> {
        let had = best.suggestion(settings);
        match self.without.get(&i) {
            Some(now) => no_handover(had, now.suggestion(settings), |a, b| a.person == b.person),
            None => had,
        }
    }
}

/// What is suggested when `had` was with every named face and `now` is without the magnets: the same one or nobody. A name that only
/// comes up because a magnet was left out, of the best person or of the runner-up, would be the next wrong one. (Without a
/// magnet among the closest faces of either, `now` is `had`.)
pub(crate) fn no_handover<T>(had: Option<T>, now: Option<T>, same: impl Fn(&T, &T) -> bool) -> Option<T> {
    now.filter(|now| had.is_some_and(|had| same(&had, now)))
}

/// The magnets among the named faces of `input`. `scorer` has just scored its faces, and `best` is what it said of them. `None`
/// when cancelled. Run it inside the rayon pool it should use.
pub(crate) fn find(scorer: &Scorer, input: &Input, best: &[Best], cancel: &AtomicBool) -> Option<Magnets> {
    let mut out = Magnets { found: Found { magnets: Vec::new(), limit: unlike_limit(&input.people) }, without: HashMap::new() };
    let Some(limit) = out.found.limit else { return Some(out) };
    // whose faces to look at: everybody, then those whose suggestions or faces are others than the round before
    let mut look_at: HashSet<usize> = (0..input.people.len()).collect();
    loop {
        let mut suggested: Vec<Vec<&Face>> = vec![Vec::new(); input.people.len()];
        for (i, (face, b)) in input.faces.iter().zip(best).enumerate() {
            if let Some(c) = out.without.get(&i).unwrap_or(b).suggestion(input.settings)
                && let Some(theirs) = suggested.get_mut(c.person)
            {
                theirs.push(face);
            }
        }
        let left_out = out.found.keys();
        let new: Vec<(usize, Vec<Magnet>)> = input
            .people
            .par_iter()
            .zip(&suggested)
            .enumerate()
            .filter(|(i, _)| look_at.contains(i) && !cancel.load(Ordering::Relaxed))
            .map(|(i, (person, faces))| (i, magnets_of(person, &left_out, faces, limit)))
            .filter(|(_, magnets)| !magnets.is_empty())
            .collect();
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        if new.is_empty() {
            return Some(out);
        }
        look_at = new.iter().map(|(person, _)| *person).collect();
        out.found.magnets.extend(new.into_iter().flat_map(|(_, magnets)| magnets));
        let left_out = out.found.keys();
        let fewer: HashSet<usize> = (0..input.people.len()).filter(|i| input.people.get(*i).is_some_and(|p| p.has_any(&left_out))).collect();
        let touched = |b: &Best| [b.first, b.second].into_iter().flatten().any(|c| fewer.contains(&c.person));
        let again: Vec<(usize, &Face, &Best)> =
            input.faces.iter().zip(best).enumerate().filter(|(_, (_, b))| touched(b)).map(|(i, (f, b))| (i, f, b)).collect();
        let faces: Vec<&Face> = again.iter().map(|(_, f, _)| *f).collect();
        for ((i, _, full), now) in again.iter().zip(scorer.best_without(&input.people, &faces, &left_out, &fewer)) {
            let person = |b: &Best| b.suggestion(input.settings).map(|c| c.person);
            let (was, is) = (person(out.without.get(i).unwrap_or(full)), person(&now));
            if was != is {
                look_at.extend([was, is].into_iter().flatten());
            }
            out.without.insert(*i, now);
        }
    }
}

/// The magnets among the faces of `person` that are not `left_out` yet, when `suggested` are the unnamed faces suggested them.
fn magnets_of(person: &Person, left_out: &HashSet<Key>, suggested: &[&Face], limit: f32) -> Vec<Magnet> {
    let (at, faces) = person.without(left_out);
    let (suggestions, named) = (suggested.len(), faces.len());
    let much = |used: usize| used * ONE_IN >= suggestions && used * named >= TIMES_EVEN * matching::TOP_FACES * suggestions;
    if suggestions < MIN_SUGGESTIONS || !much(suggestions) {
        return Vec::new();
    }
    let closest: Vec<[Option<usize>; matching::TOP_FACES]> = suggested.par_iter().map(|f| closest(&f.embedding, &faces)).collect();
    let mut used = vec![0usize; named];
    for i in closest.into_iter().flatten().flatten() {
        if let Some(n) = used.get_mut(i) {
            *n += 1;
        }
    }
    if !used.iter().any(|n| much(*n)) {
        return Vec::new();
    }
    at.into_iter()
        .zip(used)
        .zip(likeness(&faces))
        .filter(|((_, used), likeness)| much(*used) && likeness.is_some_and(|l| l <= limit))
        .filter_map(|((at, used), likeness)| Some(Magnet { at, suggestions, used, named, likeness: likeness? }))
        .collect()
}

/// Which of `faces` are the closest to `query`: those its score is the mean of ([`matching::person_score`]).
fn closest(query: &[f32], faces: &[&[f32]]) -> [Option<usize>; matching::TOP_FACES] {
    let mut best: [Option<(f32, usize)>; matching::TOP_FACES] = [None; matching::TOP_FACES];
    for (i, face) in faces.iter().enumerate() {
        let Some(c) = matching::cosine(query, face) else { continue };
        // (of faces that are equally close the first counts)
        if let Some(place) = best.iter().position(|b| b.is_none_or(|(s, _)| c > s))
            && let Some(rest) = best.get_mut(place..)
        {
            rest.rotate_right(1);
            if let Some(b) = rest.first_mut() {
                *b = Some((c, i));
            }
        }
    }
    best.map(|b| b.map(|(_, i)| i))
}

/// How much each of a person's faces is like the rest of them: its similarity to the mean of the others (none for an only face).
fn likeness(faces: &[&[f32]]) -> Vec<Option<f32>> {
    let mut sum = vec![0f64; faces.first().map_or(0, |f| f.len())];
    for face in faces {
        sum.iter_mut().zip(*face).for_each(|(s, x)| *s += f64::from(*x));
    }
    let of = |face: &&[f32]| {
        let (mut dot, mut square) = (0f64, 0f64);
        for (s, x) in sum.iter().zip(*face) {
            let (x, rest) = (f64::from(*x), s - f64::from(*x));
            dot += rest * x;
            square += rest * rest;
        }
        let l = dot / square.sqrt();
        (faces.len() > 1 && square > 1e-12 && l.is_finite()).then_some(l as f32)
    };
    faces.iter().map(of).collect()
}

/// The likeness to their own person that [`UNLIKE_PERCENT`] % of all named faces are at or under.
fn unlike_limit(people: &[Person]) -> Option<f32> {
    let nobody = HashSet::new();
    let mut all: Vec<f32> = people.par_iter().flat_map_iter(|p| likeness(&p.without(&nobody).1).into_iter().flatten()).collect();
    all.sort_unstable_by(f32::total_cmp);
    (all.len() * UNLIKE_PERCENT / 100).checked_sub(1).and_then(|i| all.get(i)).copied()
}
