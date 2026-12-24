//! Putting the Unnamed faces in confidence order, without a session: the part that costs something (faces x named
//! faces comparisons, and the look-alike chain), made so that a change is paid for by what it changed.
//!
//! A face's name is suggested from the score of every named person against it ([`matching::person_score`]: the mean of
//! the person's two closest faces), and only the best and the second-best person matter ([`matching::suggest`]). So
//! the [`Scorer`] keeps for each unnamed face the few best people with their scores, and a bound that every other person
//! stays under. When some people's named faces change (a naming, an un-naming, a rename, a merge), only the scores
//! against those people are worked out again, for each face; a face whose own box, embedding or rejections changed is
//! scored against everybody. Whatever the changes, the suggestion, score and order of every face is what scoring it
//! against everybody from scratch gives (the tests compare, after every random change, with exactly that).
//!
//! A run ([`arrange`]) is six steps, each with a result of its own that the next ones read: [`score`] (the best people
//! of each face), [`shown_setting`] (how strict to be, [`crate::faces_setting`]), [`faces_magnets::find`] (the named faces not
//! to suggest by), [`stacks`] (the near-identical faces), [`suggest`] (a name for each stack and each other face, or none) and
//! [`look_alikes`] (the order of the rest).
//!
//! The faces of a stack are suggested one name together: a person's score is the mean of the faces' scores against them
//! ([`Together`]). The few people kept for each face are not enough for that, since the person who is best on the whole need not
//! be among the best of every face; the bounds tell when somebody else has to be scored.
//!
//! Nothing here touches the session, so [`arrange`] runs on a thread of its own ([`crate::cmd`]'s `faces.unnamed`).

use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use lightcraft_faces::matching;
use rayon::prelude::*;

use crate::faces_joining::BIG;
use crate::faces_library::LibraryFaces;
use crate::faces_magnets::{self, Found, Magnets};
use crate::faces_setting::{Hidden, Sample, Shown, work_out};
use crate::faces_suggested::Gather;

/// A face as the runs know it: its photo, its own box (as bits) and which of the faces of that photo with the very same box
/// it is (0 for nearly every face; an XMP import can carry two regions with one box, and they may differ in what they reject).
/// Not its region index: removing a box renumbers the later regions of the photo, and what was worked out for a face must
/// stay with the face.
pub(crate) type Key = (u64, [u64; 4], u32);

/// A face box as the runs key it: the bits of its four numbers (the same box is the same bits).
pub(crate) fn rect_bits(r: &lightcraft_geom::Rect) -> [u64; 4] {
    [r.x0.to_bits(), r.y0.to_bits(), r.x1.to_bits(), r.y1.to_bits()]
}

/// How many of the best people are kept for each face. Two are enough to suggest; the rest make a person whose score
/// falls (un-naming, a rename) replaceable without scoring the face against everybody again.
pub(crate) const KEPT: usize = 4;

/// Most faces put in order of likeness (the order is a pass over every pair of them).
pub(crate) const MAX_ARRANGED: usize = 1500;

/// Most people a face's kept entry may hold when many of them tie exactly (identical embeddings, one photo named under many
/// names): an entry over it is not kept for the next run, the face is scored against everybody again then (hostile input must
/// not make what is kept grow with the number of people).
pub(crate) const TIE_CAP: usize = 16;

/// Faces scored between two looks at the cancel flag.
const CHUNK: usize = 256;

/// A fingerprint of `x`, for noticing that something is the same as last time.
pub(crate) fn fingerprint<T: Hash + ?Sized>(x: &T) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    x.hash(&mut h);
    h.finish()
}

/// The start of an embedding, as bits: enough to notice that a face was embedded again from other pixels (a new embedding
/// differs in every number, and hashing all 512 of every face would cost the window tens of milliseconds for tens of thousands).
fn head_bits(e: &[f32]) -> [u32; 16] {
    let mut out = [0u32; 16];
    for (o, x) in out.iter_mut().zip(e) {
        *o = x.to_bits();
    }
    out
}

/// A person named in the library with the embeddings of their faces.
pub(crate) struct Person {
    /// The lower-cased name.
    pub key: String,
    /// The name as first seen, which is what a suggestion shows.
    pub shown: String,
    pub faces: Vec<Arc<[f32]>>,
    /// Which face each of `faces` is.
    at: Vec<Key>,
    sum: u64,
}

impl Person {
    pub fn new(key: String, shown: String) -> Person {
        Person { key, shown, faces: Vec::new(), at: Vec::new(), sum: 0 }
    }

    /// One more face of theirs: how it spells their name, and which face it is. (The same faces in any order make the same
    /// person, and a rename that only changes capitalization makes a different one.)
    pub fn add(&mut self, name: &str, at: Key, embedding: Arc<[f32]>) {
        self.sum = self.sum.wrapping_add(Person::face_print(name, &at, &embedding));
        self.faces.push(embedding);
        self.at.push(at);
    }

    /// The fingerprint of a named face.
    pub fn face_print(name: &str, at: &Key, embedding: &[f32]) -> u64 {
        fingerprint(&(name, at, head_bits(embedding)))
    }

    /// The photo each of their faces is in.
    pub fn photos(&self) -> impl Iterator<Item = u64> {
        self.at.iter().map(|at| at.0)
    }

    /// Their faces as if nobody had named them.
    pub fn unnamed(&self) -> impl Iterator<Item = Face> {
        self.at.iter().zip(&self.faces).map(|(at, e)| Face::new(at.0, at.1, at.2, e.clone(), &[]))
    }

    /// Their faces that are not in `left_out`: which each is, and its embedding.
    pub fn without(&self, left_out: &HashSet<Key>) -> (Vec<Key>, Vec<&[f32]>) {
        self.at.iter().zip(&self.faces).filter(|(at, _)| !left_out.contains(at)).map(|(at, e)| (*at, &e[..])).unzip()
    }

    /// Whether any of `faces` is theirs.
    pub fn has_any(&self, faces: &HashSet<Key>) -> bool {
        self.at.iter().any(|at| faces.contains(at))
    }

    /// What the scores against this person depend on.
    pub fn fingerprint(&self) -> u64 {
        fingerprint(&(self.sum, &self.shown, self.faces.len()))
    }
}

/// A face with an embedding that is scored against the people: an unnamed one, or a named one that is hidden
/// ([`Face::hidden`]).
#[derive(Clone)]
pub(crate) struct Face {
    pub photo: u64,
    /// The face's own box, as bits.
    pub rect: [u64; 4],
    /// Which of the faces of the photo with this very box it is.
    pub ord: u32,
    /// What the face's own score depends on besides the named faces: its box, its embedding and its rejections.
    pub stamp: u64,
    /// What it looks like: another value for another embedding, whatever it rejects.
    pub look: u64,
    pub embedding: Arc<[f32]>,
    /// The names it rejected, trimmed and lower-cased.
    rejected: Vec<String>,
    /// It is compared with the faces of other photos only.
    hidden: bool,
    /// The user took it out of a suggested person, so it is gathered with nobody.
    taken_out: bool,
}

impl Face {
    pub fn new(photo: u64, bits: [u64; 4], ord: u32, embedding: Arc<[f32]>, rejected: &[String]) -> Face {
        let rejected: Vec<String> = rejected.iter().map(|r| r.trim().to_lowercase()).collect();
        let stamp = fingerprint(&(bits, &rejected, head_bits(&embedding)));
        let look = fingerprint(&head_bits(&embedding));
        Face { photo, rect: bits, ord, stamp, look, embedding, rejected, hidden: false, taken_out: false }
    }

    /// A named face as if nobody had named it. Itself and the other faces of its photo are not what it is compared with.
    fn hidden(at: Key, embedding: Arc<[f32]>) -> Face {
        Face { hidden: true, ..Face::new(at.0, at.1, at.2, embedding, &[]) }
    }

    /// The same face, with whether the user took it out of a suggested person. That is part of the stamp, so a face just taken
    /// out is not taken for the one that was gathered.
    pub fn taken_out(mut self, taken_out: bool) -> Face {
        if taken_out {
            self.stamp = fingerprint(&(self.stamp, "taken out"));
        }
        self.taken_out = taken_out;
        self
    }

    pub fn key(&self) -> Key {
        (self.photo, self.rect, self.ord)
    }

    fn rejects(&self, key: &str) -> bool {
        self.rejected.iter().any(|r| r == key)
    }
}

/// What the scores depend on besides the people and the faces.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Settings {
    /// The model the embeddings were made with (another model, another scores).
    pub model: u64,
    pub threshold: f32,
    pub margin: f32,
}

/// What is kept for one face: the best people with their scores, best first, and a bound above every other person's
/// score (`None`: nobody else has one). Everything listed scores strictly above the bound.
#[derive(Clone)]
struct Entry {
    stamp: u64,
    top: Vec<(u32, f32)>,
    bound: Option<f32>,
    /// Too many people tied to keep them all ([`TIE_CAP`]): good for this run's suggestion, not kept for the next.
    stale: bool,
}

fn by_score(a: &(u32, f32), b: &(u32, f32)) -> std::cmp::Ordering {
    b.1.total_cmp(&a.1).then(a.0.cmp(&b.0))
}

impl Entry {
    /// Keep the best [`KEPT`] people (and anyone tied with the last of them, so that what is left out scores strictly below
    /// what is kept), remembering how high what was left out can be.
    fn trim(&mut self) {
        self.top.sort_by(by_score);
        let Some(last) = self.top.get(KEPT.saturating_sub(1)).map(|(_, s)| *s) else { return };
        let Some(cut) = self.top.iter().position(|(_, s)| *s < last) else { return };
        let Some(highest_left_out) = self.top.get(cut).map(|(_, s)| *s) else { return };
        self.top.truncate(cut);
        self.bound = Some(self.bound.map_or(highest_left_out, |b| b.max(highest_left_out)));
    }

    /// Cut what is kept to [`TIE_CAP`] people, marking the entry as not to be reused when that dropped any.
    fn shrink(&mut self) {
        if self.top.len() > TIE_CAP {
            self.top.truncate(TIE_CAP);
            self.stale = true;
        }
    }

    /// Whether the `sure` best people are known for certain.
    fn usable(&self, sure: usize) -> bool {
        self.bound.is_none() || self.top.len() >= sure
    }
}

/// A person as a face is scored against: their faces, and the key a rejection names.
struct Crowd<'a> {
    pid: u32,
    key: &'a str,
    faces: Vec<&'a [f32]>,
    at: Vec<Key>,
}

impl<'a> Crowd<'a> {
    fn new(pid: u32, person: &'a Person, left_out: &HashSet<Key>) -> Crowd<'a> {
        let (at, faces) = person.without(left_out);
        Crowd { pid, key: person.key.trim(), faces, at }
    }

    fn score(&self, face: &Face) -> Option<f32> {
        if face.rejects(self.key) {
            return None;
        }
        if face.hidden {
            let mut nearest = matching::Nearest::of(&face.embedding, &[], matching::TOP_FACES);
            for (e, _) in self.faces.iter().zip(&self.at).filter(|(_, at)| at.0 != face.photo) {
                nearest.see(&face.embedding, e);
            }
            return nearest.score();
        }
        matching::person_score(&face.embedding, &self.faces, matching::TOP_FACES)
    }
}

/// `face` scored against everybody. `scratch` holds the scores meanwhile (it is reused from face to face, so that what is
/// kept is as small as it is: a list of every person's score per face would be most of a gigabyte for tens of thousands
/// of faces).
fn full(face: &Face, crowd: &[Crowd], scratch: &mut Vec<(u32, f32)>) -> Entry {
    scratch.clear();
    scratch.extend(crowd.iter().filter_map(|c| Some((c.pid, c.score(face)?))));
    scratch.sort_unstable_by(by_score);
    // the best KEPT, and anyone tied with the last of them (see `Entry::trim`)
    let cut = match scratch.get(KEPT.saturating_sub(1)) {
        Some((_, last)) => scratch.iter().position(|(_, s)| s < last).unwrap_or(scratch.len()),
        None => scratch.len(),
    };
    Entry { stamp: face.stamp, top: scratch.get(..cut).unwrap_or_default().to_vec(), bound: scratch.get(cut).map(|(_, s)| *s), stale: false }
}

/// `old` (what was kept for the same face) after the scores against the `changed` people were worked out again. `None`
/// when what is left no longer settles the `sure` best people: the face is scored against everybody then.
fn delta(old: &Entry, face: &Face, changed: &[u32], crowd: &HashMap<u32, &Crowd>, sure: usize) -> Option<Entry> {
    let mut e = old.clone();
    e.top.retain(|(p, _)| !changed.contains(p));
    for pid in changed {
        let Some(score) = crowd.get(pid).and_then(|c| c.score(face)) else { continue };
        // a person who was left out scored at most the bound, so only a higher score can bring them back
        if e.bound.is_none_or(|b| score > b) {
            e.top.push((*pid, score));
        }
    }
    e.trim();
    e.usable(sure).then_some(e)
}

/// A person a face may be, and how much it looks like them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Candidate {
    /// Their place in [`Input::people`].
    pub person: usize,
    pub score: f32,
}

/// What a face's suggestion is decided from: the person it looks most like, and the next one.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Best {
    pub first: Option<Candidate>,
    pub second: Option<Candidate>,
}

impl Best {
    /// The two best of `e` without the person `but` (of people who tie, the first by name). `at` says where each person is in
    /// `people`.
    fn of(e: &Entry, at: &HashMap<u32, usize>, people: &[Person], but: Option<usize>) -> Best {
        let name = |c: &Candidate| people.get(c.person).map(|p| p.shown.as_str());
        let candidate = |(p, score): &(u32, f32)| Some(Candidate { person: *at.get(p)?, score: *score });
        let mut ranked: Vec<Candidate> = e.top.iter().filter_map(candidate).filter(|c| Some(c.person) != but).collect();
        ranked.sort_by(|a, b| b.score.total_cmp(&a.score).then_with(|| name(a).cmp(&name(b))));
        let mut ranked = ranked.into_iter();
        Best { first: ranked.next(), second: ranked.next() }
    }

    /// The best person when the bars say so: what [`matching::suggest`] says of the two.
    pub fn suggestion(&self, settings: Settings) -> Option<Candidate> {
        self.first.filter(|first| matching::passes(first.score, self.second.map(|c| c.score), settings.threshold, settings.margin))
    }
}

/// How far a score may be off by rounding: the bounds of [`Together`] are sums taken in another order than the scores.
const ROUNDING: f64 = 1e-5;

/// Scores faces together: what the faces of a stack are suggested. A person's score is the mean of the scores of the faces that
/// did not reject them. It reads what a [`Scorer`] kept of each face, and gives what scoring every face against everybody gives.
pub(crate) struct Together<'a> {
    scorer: &'a Scorer,
    people: &'a [Person],
    /// Everybody, in the order of `people`, without the faces that are left out.
    crowd: Vec<Crowd<'a>>,
    /// The place in `people` of each person the scorer knows, and of each name a face can reject.
    at: HashMap<u32, usize>,
    named: HashMap<&'a str, Vec<usize>>,
    /// The people who have any of the faces that are left out: what was kept is too high for them.
    fewer: HashSet<usize>,
}

impl<'a> Together<'a> {
    /// `scorer` was just asked about these very `people`. Leaving out the named faces `left_out` must not raise anyone's score (it
    /// cannot while two faces are left of each).
    pub fn new(scorer: &'a Scorer, people: &'a [Person], left_out: &HashSet<Key>) -> Together<'a> {
        // (0 is nobody's number)
        let pid = |p: &Person| scorer.pids.get(&p.key).copied().unwrap_or_default();
        let crowd: Vec<Crowd> = people.iter().map(|p| Crowd::new(pid(p), p, left_out)).collect();
        let mut named: HashMap<&str, Vec<usize>> = HashMap::new();
        for (i, c) in crowd.iter().enumerate() {
            named.entry(c.key).or_default().push(i);
        }
        let at = crowd.iter().enumerate().map(|(i, c)| (c.pid, i)).collect();
        let fewer = people.iter().enumerate().filter(|(_, p)| p.has_any(left_out)).map(|(i, _)| i).collect();
        Together { scorer, people, crowd, at, named, fewer }
    }

    /// What was kept of `face`: its best people, and what nobody else's score is above (`None`: nobody else has one).
    fn kept(&self, face: &Face) -> (&'a [(u32, f32)], Option<f32>) {
        match self.scorer.entries.get(&face.key()).filter(|e| e.stamp == face.stamp) {
            // (those dropped from a tie score what the last one kept does)
            Some(e) if e.stale => (&e.top, e.top.last().map(|(_, s)| *s)),
            Some(e) => (&e.top, e.bound),
            None => (&[], Some(1.0)),
        }
    }

    /// The score of the person at `place` against `faces`.
    fn score(&self, faces: &[&Face], place: usize) -> Option<Candidate> {
        let c = self.crowd.get(place)?;
        let of = |face: &&Face| {
            let kept = || self.kept(face).0.iter().find(|(pid, _)| *pid == c.pid).map(|(_, s)| *s);
            if self.fewer.contains(&place) { c.score(face) } else { kept().or_else(|| c.score(face)) }
        };
        let (sum, n) = faces.iter().filter_map(of).fold((0f64, 0usize), |(sum, n), s| (sum + f64::from(s), n + 1));
        (n > 0).then(|| Candidate { person: place, score: (sum / n as f64) as f32 })
    }

    /// Who `faces` are suggested to be together at `settings`: the person with the best score, when the bars say so.
    ///
    /// The people who may score highest are scored first, until the rest cannot change the answer.
    pub fn suggestion(&self, faces: &[&Face], settings: Settings) -> Option<Candidate> {
        // at most this is the score of somebody none of the faces has among its best and none rejected (as a sum and a count) ...
        let mut others = (0f64, 0usize);
        // ... and this is what it differs by for the people one of them has or rejected
        let mut differs: HashMap<usize, (f64, isize)> = HashMap::new();
        for face in faces {
            let (top, rest) = self.kept(face);
            let (rest, counts) = rest.map_or((0.0, 0), |r| (f64::from(r), 1));
            others = (others.0 + rest, others.1 + counts as usize);
            for (place, score) in top.iter().filter_map(|(pid, s)| Some((*self.at.get(pid)?, f64::from(*s)))) {
                let d = differs.entry(place).or_default();
                *d = (d.0 + score - rest, d.1 + 1 - counts);
            }
            let rejected: HashSet<usize> = face.rejected.iter().filter_map(|r| self.named.get(r.as_str())).flatten().copied().collect();
            for place in rejected {
                let d = differs.entry(place).or_default();
                *d = (d.0 - rest, d.1 - counts);
            }
        }
        let mean = |sum: f64, n: usize| (n > 0).then(|| sum / n as f64 + ROUNDING);
        // each person with the highest their score can be; no place: everybody else
        let mut most: Vec<(Option<usize>, f64)> = differs
            .iter()
            .filter_map(|(place, (sum, n))| Some((Some(*place), mean(others.0 + sum, others.1.saturating_add_signed(*n))?)))
            .chain(mean(others.0, others.1).map(|m| (None, m)))
            .collect();
        most.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));

        let name = |c: &Candidate| self.people.get(c.person).map(|p| p.shown.as_str());
        let mut best = Best::default();
        for (who, most) in most {
            let score = |c: Option<Candidate>| c.map_or(f64::NEG_INFINITY, |c| f64::from(c.score));
            let (first, second) = (score(best.first), score(best.second));
            let nobody_passes = first.max(most) < f64::from(settings.threshold);
            if nobody_passes || second > most || first - most > f64::from(settings.margin) + ROUNDING {
                break;
            }
            let scored: Vec<Candidate> = match who {
                Some(place) => self.score(faces, place).into_iter().collect(),
                None => (0..self.crowd.len()).into_par_iter().filter(|p| !differs.contains_key(p)).filter_map(|p| self.score(faces, p)).collect(),
            };
            let mut ranked: Vec<Candidate> = [best.first, best.second].into_iter().flatten().chain(scored).collect();
            ranked.sort_by(|a, b| b.score.total_cmp(&a.score).then_with(|| name(a).cmp(&name(b))));
            let mut ranked = ranked.into_iter();
            best = Best { first: ranked.next(), second: ranked.next() };
        }
        best.suggestion(settings)
    }
}

/// How the thread of a run is stopped, and who is told how far it is.
struct Watch<'a> {
    cancel: &'a AtomicBool,
    progress: &'a (dyn Fn(usize, usize) + Sync),
}

/// What is worked out about the unnamed faces and kept for the next time: the scores of every face against every person.
#[derive(Default)]
pub(crate) struct Scorer {
    model: u64,
    pids: HashMap<String, u32>,
    next_pid: u32,
    /// Each person's fingerprint when the entries were worked out.
    people: HashMap<u32, u64>,
    entries: HashMap<Key, Entry>,
    /// How many person scores the last [`Scorer::best`] worked out (a face against a person is one).
    pub last_scored: usize,
}

impl Scorer {
    /// The two people each of `faces` looks most like among `people`, in the faces' order ([`Scorer::look`]). The bars
    /// (threshold, margin) have no part in this: they only decide whether the best person is suggested ([`Best::suggestion`]).
    pub fn best(
        &mut self,
        model: u64,
        people: &[Person],
        faces: &[Face],
        cancel: &AtomicBool,
        progress: &(dyn Fn(usize, usize) + Sync),
    ) -> Option<Vec<Best>> {
        self.look(model, people, faces, 2, Watch { cancel, progress }, &|_, e, at| Best::of(e, at, people, None))
    }

    /// What the last [`Scorer::best`], asked about these very `people`, says of `faces` when the named faces `left_out` are not
    /// compared with. `fewer` are the places of the people who have any of those; leaving them out must not raise anyone's score
    /// (it cannot while two faces are left of each). Nothing of it is kept. Run it inside the rayon pool it should use.
    pub fn best_without(&self, people: &[Person], faces: &[&Face], left_out: &HashSet<Key>, fewer: &HashSet<usize>) -> Vec<Best> {
        let mut crowd: Vec<Crowd> = Vec::with_capacity(people.len());
        let (mut at, mut changed) = (HashMap::new(), HashSet::new());
        for (i, p) in people.iter().enumerate() {
            let Some(pid) = self.pids.get(&p.key) else { continue };
            crowd.push(Crowd::new(*pid, p, left_out));
            at.insert(*pid, i);
            if fewer.contains(&i) {
                changed.insert(*pid);
            }
        }
        let by_pid: HashMap<u32, &Crowd> = crowd.iter().map(|c| (c.pid, c)).collect();
        let look = |scratch: &mut Vec<(u32, f32)>, face: &&Face| {
            // (somebody who is not among the best that are kept stays under the bound with fewer faces)
            let kept = self.entries.get(&face.key()).filter(|e| e.stamp == face.stamp && !e.stale).and_then(|e| {
                let theirs: Vec<u32> = e.top.iter().map(|(pid, _)| *pid).filter(|pid| changed.contains(pid)).collect();
                delta(e, face, &theirs, &by_pid, 2)
            });
            Best::of(&kept.unwrap_or_else(|| full(face, &crowd, scratch)), &at, people, None)
        };
        faces.par_iter().map_init(Vec::new, look).collect()
    }

    /// Every named face of `people` hidden in turn: who it looks most like among the named faces of other photos, and who with
    /// its own person left out. A scorer of its own keeps these scores, by the same rules as those of the unnamed faces.
    pub fn hidden(&mut self, model: u64, people: &[Person], cancel: &AtomicBool, progress: &(dyn Fn(usize, usize) + Sync)) -> Option<Vec<Hidden>> {
        let named = || people.iter().enumerate().flat_map(|(i, p)| p.faces.iter().zip(&p.at).map(move |(e, at)| (i, e, at)));
        let own: Vec<usize> = named().map(|(i, _, _)| i).collect();
        let faces: Vec<Face> = named().map(|(_, e, at)| Face::hidden(*at, e.clone())).collect();
        // (the best two without its own person: three are to be certain)
        self.look(model, people, &faces, 3, Watch { cancel, progress }, &|i, e, at| {
            let person = own.get(i).copied().unwrap_or(usize::MAX);
            Hidden { person, known: Best::of(e, at, people, None), stranger: Best::of(e, at, people, Some(person)) }
        })
    }

    /// What `read` says of the best people of each of `faces` among `people`, in the faces' order; at least the `sure` best are
    /// known for certain (at most [`KEPT`]). `read` is given the face's place, its entry and where each person is in `people`.
    /// Only what changed since the last call is worked out: the scores of the faces against the people whose named faces
    /// changed, and the faces that are new or whose own stamp changed against everybody. Another `model` is another set of
    /// scores, so every face is scored against everybody again. `None` when `cancel` was set (looked at between chunks of
    /// faces); the scorer is then as it was.
    ///
    /// Faces not in `faces` are forgotten, so what is kept is bounded by what is asked about. `progress(done, total)` is
    /// told as it goes. Run it inside the rayon pool it should use.
    fn look<T: Send>(
        &mut self,
        model: u64,
        people: &[Person],
        faces: &[Face],
        sure: usize,
        Watch { cancel, progress }: Watch,
        read: &(dyn Fn(usize, &Entry, &HashMap<u32, usize>) -> T + Sync),
    ) -> Option<Vec<T>> {
        let fresh = self.model != model;
        let (mut pids, mut next_pid) = if fresh { (HashMap::new(), 0) } else { (self.pids.clone(), self.next_pid) };
        let known: HashMap<u32, u64> = if fresh { HashMap::new() } else { self.people.clone() };
        let mut now: HashMap<u32, u64> = HashMap::new();
        let mut crowd: Vec<Crowd> = Vec::with_capacity(people.len());
        for p in people {
            let pid = *pids.entry(p.key.clone()).or_insert_with(|| {
                next_pid += 1;
                next_pid
            });
            now.insert(pid, p.fingerprint());
            crowd.push(Crowd::new(pid, p, &HashSet::new()));
        }
        let mut changed: Vec<u32> = now.iter().filter(|(pid, fp)| known.get(pid) != Some(fp)).map(|(pid, _)| *pid).collect();
        changed.extend(known.keys().filter(|pid| !now.contains_key(pid)));
        changed.sort_unstable();
        let by_pid: HashMap<u32, &Crowd> = crowd.iter().map(|c| (c.pid, c)).collect();
        let at: HashMap<u32, usize> = crowd.iter().enumerate().map(|(i, c)| (c.pid, i)).collect();
        let old = std::mem::take(&mut self.entries);
        let mut scored = 0usize;
        let mut entries: HashMap<Key, Entry> = HashMap::with_capacity(faces.len());
        let mut out: Vec<T> = Vec::with_capacity(faces.len());
        for (n, chunk) in faces.chunks(CHUNK).enumerate() {
            if cancel.load(Ordering::Relaxed) {
                // nothing was changed but the entries taken out above: put them back
                self.entries = old;
                return None;
            }
            progress(n * CHUNK, faces.len());
            let done: Vec<(Entry, T, usize)> = chunk
                .par_iter()
                .enumerate()
                .map_init(Vec::new, |scratch, (i, face)| {
                    let kept = old.get(&face.key()).filter(|e| !fresh && e.stamp == face.stamp && !e.stale);
                    let (entry, work) = match kept {
                        Some(e) if changed.is_empty() => (e.clone(), 0),
                        Some(e) => match delta(e, face, &changed, &by_pid, sure) {
                            Some(d) => (d, changed.len()),
                            None => (full(face, &crowd, scratch), changed.len() + crowd.len()),
                        },
                        None => (full(face, &crowd, scratch), crowd.len()),
                    };
                    let said = read(n * CHUNK + i, &entry, &at);
                    let mut entry = entry;
                    entry.shrink();
                    (entry, said, work)
                })
                .collect();
            for (face, (entry, said, work)) in chunk.iter().zip(done) {
                entries.insert(face.key(), entry);
                out.push(said);
                scored += work;
            }
        }
        progress(faces.len(), faces.len());
        self.last_scored = scored;
        pids.retain(|_, pid| now.contains_key(pid));
        (self.model, self.pids, self.next_pid, self.people, self.entries) = (model, pids, next_pid, now, entries);
        Some(out)
    }
}

/// The order of the faces in `embeddings` that puts look-alikes together: start anywhere, then always go to the closest
/// face not yet placed. `None` when `cancel` was set.
fn nearest_chain(embeddings: &[&[f32]], cancel: &AtomicBool) -> Option<Vec<usize>> {
    let n = embeddings.len();
    let (mut placed, mut order) = (vec![false; n], Vec::with_capacity(n));
    let Some(first) = placed.first_mut() else { return Some(order) };
    *first = true;
    order.push(0);
    let mut current = 0;
    for _ in 1..n {
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        let from = embeddings.get(current)?;
        let mut best: Option<(usize, f32)> = None;
        for (j, e) in embeddings.iter().enumerate() {
            if placed.get(j).copied().unwrap_or(true) {
                continue;
            }
            let c = matching::cosine(from, e).unwrap_or(-1.0);
            if best.is_none_or(|(_, b)| c > b) {
                best = Some((j, c));
            }
        }
        let Some((j, _)) = best else { break };
        if let Some(p) = placed.get_mut(j) {
            *p = true;
        }
        order.push(j);
        current = j;
    }
    Some(order)
}

/// Everything a run keeps for the next one.
#[derive(Default)]
pub(crate) struct State {
    pub scorer: Scorer,
    /// The scores of the named faces, each hidden in turn, for the setting.
    pub hidden: Scorer,
    /// The highest similarity between two people, for the stacking bar.
    pub calibration: crate::faces_stack::Calibration,
    /// The near-identical faces, as the last run left them (before any left for the name it rejected).
    pub stacks: crate::faces_stack::StackState,
    /// A fingerprint of the faces in look-alike order, and their order: reused while those are the same faces.
    chain_of: u64,
    chain: Vec<Key>,
}

/// What a run is asked: the library's faces, and which of them to put in order.
pub(crate) struct Ask {
    /// The model and its own bar and margin.
    settings: Settings,
    library: Arc<LibraryFaces>,
    /// The photos whose unnamed faces are put in order, in the order of their ids (none given: all of them).
    photos: Option<Vec<u64>>,
    sig: u64,
}

impl Ask {
    pub fn new(settings: Settings, library: Arc<LibraryFaces>, photos: Option<Vec<u64>>) -> Ask {
        let sig = fingerprint(&(Ask::setting_sig(settings, &library), &photos));
        Ask { settings, library, photos, sig }
    }

    /// A fingerprint of what is asked: two runs with the same one give the same order.
    pub fn sig(&self) -> u64 {
        self.sig
    }

    /// The same without the photos: two runs with the same one work out the same setting.
    fn setting_sig(settings: Settings, library: &LibraryFaces) -> u64 {
        fingerprint(&(settings.model, settings.threshold.to_bits(), settings.margin.to_bits(), library.print))
    }

    /// Every face laid out for the run (on its thread: this is linear in the library's faces).
    pub fn input(&self) -> Input {
        let faces: Vec<Face> = self.library.unnamed().cloned().collect();
        let shown = |f: &Face| self.photos.as_ref().is_none_or(|p| p.binary_search(&f.photo).is_ok());
        let view = faces.iter().enumerate().filter(|(_, f)| shown(f)).map(|(i, _)| i).collect();
        Input { settings: self.settings, people: self.library.people(), faces, view }
    }
}

/// What a run works on.
pub(crate) struct Input {
    /// The model and its own bar and margin: the *counting* setting.
    pub settings: Settings,
    pub people: Vec<Person>,
    /// The library's embedded unnamed faces, in photo and region order.
    pub faces: Vec<Face>,
    /// The places in `faces` of those to put in order. The rest only counts for the setting.
    pub view: Vec<usize>,
}

/// What a run worked out.
pub(crate) struct Output {
    /// A face to the stamp it was scored at, its suggested name and the score (its stack's, when it is in one).
    pub suggestions: HashMap<Key, (u64, String, f32)>,
    /// The faces without a suggestion and in no stack (the first [`MAX_ARRANGED`]) in look-alike order.
    pub chain: Vec<Key>,
    /// The stacks, the biggest first: each face with the stamp it was stacked at, the most typical first.
    pub stacks: Vec<Vec<(Key, u64)>>,
    /// The bar the stacks were made at.
    pub bar: f32,
    /// How many faces the stacking looked for look-alikes of, and how many comparisons it made (the rest was kept from the run before).
    pub stack_new: usize,
    pub stack_compared: usize,
    /// The setting the suggestions were made at, and how much there was to work it out from.
    pub shown: Shown,
    pub sample: Sample,
    /// The named faces that were left out of the suggestions.
    pub magnets: Found,
    /// How many person scores the run worked out (a face against a person is one), and how many for the hidden named faces.
    pub scored: usize,
    pub hidden_scored: usize,
    /// The look-alike order of the last run was still the right one, so it was not worked out again.
    pub chain_reused: bool,
    /// What the suggested people are gathered from ([`crate::faces_suggested`]).
    pub gather: Gather,
}

/// The first step's result: the two people each face looks most like, in the order of [`Input::faces`].
pub(crate) struct Scores {
    pub best: Vec<Best>,
}

/// The fourth step's result: the near-identical faces, whatever they are suggested. Faces are given by their place in
/// [`Input::faces`].
pub(crate) struct Stacks {
    /// The faces of each stack, the most typical first.
    pub groups: Vec<Vec<usize>>,
    /// The bar the stacks were made at.
    pub bar: f32,
    /// How many faces were looked at, and how many comparisons of two faces that took.
    pub new: usize,
    pub compared: usize,
}

/// The fifth step's result: who each face is suggested to be, and the stacks as they are shown. Faces are given by their place in
/// [`Input::faces`].
pub(crate) struct Suggestions {
    /// The faces of a stack all have the stack's.
    pub by_face: Vec<Option<Candidate>>,
    /// The faces of each stack, the most typical first; the biggest stack first. No face rejected its stack's suggestion.
    pub stacks: Vec<Vec<usize>>,
}

/// The last step's result: the faces without a suggestion and in no stack, look-alikes next to each other.
pub(crate) struct LookAlikes {
    pub order: Vec<Key>,
    /// It is the order of the run before.
    pub reused: bool,
}

/// Step 1: score the faces against the people. This is the part that costs most.
fn score(state: &mut State, input: &Input, cancel: &AtomicBool, progress: &(dyn Fn(usize, usize) + Sync)) -> Option<Scores> {
    let best = state.scorer.best(input.settings.model, &input.people, &input.faces, cancel, progress)?;
    Some(Scores { best })
}

/// Step 2: the bar and margin a suggestion has to pass, worked out from the named faces and all unnamed ones (or the model's
/// own, when there is too little to go by). `None` when cancelled.
fn shown_setting(state: &mut State, input: &Input, scores: &Scores, cancel: &AtomicBool, progress: &(dyn Fn(usize, usize) + Sync)) -> Option<Shown> {
    let hidden = match Sample::of(&input.people, input.faces.len()).enough() {
        Ok(()) => state.hidden.hidden(input.settings.model, &input.people, cancel, progress)?,
        // (what was kept is not needed until there is enough again)
        Err(_) => {
            state.hidden = Scorer::default();
            Vec::new()
        }
    };
    Some(work_out(input.settings, &input.people, &hidden, &scores.best))
}

/// Step 4: faces that are virtually certain to be one person are one stack, whatever name each of them would be suggested.
/// `progress` is told how many faces are done. `None` when cancelled.
pub(crate) fn stacks(state: &mut State, input: &Input, cancel: &AtomicBool, progress: &dyn Fn(usize)) -> Option<Stacks> {
    let bar = state.calibration.bar(&input.people, cancel)?;
    let faces: Vec<&Face> = input.view.iter().filter_map(|i| input.faces.get(*i)).collect();
    let found = crate::faces_stack::stack(&mut state.stacks, &faces, bar, cancel, progress)?;
    let groups = found.into_iter().map(|s| s.into_iter().filter_map(|i| input.view.get(i).copied()).collect()).collect();
    Some(Stacks { groups, bar, new: state.stacks.last_new, compared: state.stacks.last_compared })
}

/// Step 5: a name for each face and each stack whose best person passes, with every named face and without the magnets (step 3,
/// [`faces_magnets::find`]). `None` when cancelled.
pub(crate) fn suggest(
    state: &State,
    input: &Input,
    scores: &Scores,
    magnets: &Magnets,
    stacks: &Stacks,
    settings: Settings,
    cancel: &AtomicBool,
) -> Option<Suggestions> {
    let mut by_face: Vec<Option<Candidate>> = scores.best.iter().enumerate().map(|(i, b)| magnets.suggestion(i, b, settings)).collect();
    let left_out = magnets.found.keys();
    let all = Together::new(&state.scorer, &input.people, &HashSet::new());
    let without = (!left_out.is_empty() && !stacks.groups.is_empty()).then(|| Together::new(&state.scorer, &input.people, &left_out));
    let name = |members: &[usize]| {
        let faces: Vec<&Face> = members.iter().filter_map(|i| input.faces.get(*i)).collect();
        let had = all.suggestion(&faces, settings)?;
        match &without {
            // (whoever has no magnet keeps their score, and nobody else's rises)
            Some(without) if without.fewer.contains(&had.person) => {
                faces_magnets::no_handover(Some(had), without.suggestion(&faces, settings), |a, b| a.person == b.person)
            }
            _ => Some(had),
        }
    };
    let split = |stack: &Vec<usize>| if cancel.load(Ordering::Relaxed) { Vec::new() } else { split_by_rejection(input, stack, &name) };
    let mut shown: Vec<(Vec<usize>, Option<Candidate>)> = stacks.groups.par_iter().flat_map_iter(split).collect();
    if cancel.load(Ordering::Relaxed) {
        return None;
    }
    // (a face that is left alone has the suggestion it gets by itself)
    shown.retain(|(members, _)| members.len() >= 2);
    shown.sort_by(|(a, _), (b, _)| b.len().cmp(&a.len()).then(a.first().cmp(&b.first())));
    for (members, suggestion) in &shown {
        for i in members {
            if let Some(s) = by_face.get_mut(*i) {
                *s = *suggestion;
            }
        }
    }
    Some(Suggestions { by_face, stacks: shown.into_iter().map(|(members, _)| members).collect() })
}

/// `stack` with what `name` suggests for it. Faces that rejected that name leave, and are a stack of their own again (they are still
/// near-identical); the name has to be the suggestion of those that stay, else they all stay together without one.
fn split_by_rejection(input: &Input, stack: &[usize], name: &dyn Fn(&[usize]) -> Option<Candidate>) -> Vec<(Vec<usize>, Option<Candidate>)> {
    let (mut out, mut left) = (Vec::new(), stack.to_vec());
    while !left.is_empty() {
        let (mut stay, mut leave) = (left.clone(), Vec::new());
        let suggestion = loop {
            let Some(c) = name(&stay) else { break None };
            let key = input.people.get(c.person).map_or("", |p| p.key.trim());
            let (reject, keep): (Vec<usize>, Vec<usize>) = stay.iter().partition(|i| input.faces.get(**i).is_some_and(|f| f.rejects(key)));
            if reject.is_empty() {
                break Some(c);
            }
            // (cannot be: the score is that of the faces that did not reject them)
            if keep.is_empty() {
                break None;
            }
            leave.extend(reject);
            stay = keep;
        };
        if suggestion.is_none() {
            if left.len() < stack.len() {
                crate::faces_stack::typical_first(&input.faces, &mut left);
            }
            out.push((left, None));
            break;
        }
        if stay.len() < stack.len() {
            crate::faces_stack::typical_first(&input.faces, &mut stay);
        }
        out.push((stay, suggestion));
        leave.sort_unstable();
        left = leave;
    }
    out
}

/// Step 6: put the faces without a suggestion and in no stack (the first [`MAX_ARRANGED`]) next to their look-alikes. `None`
/// when cancelled.
fn look_alikes(state: &mut State, input: &Input, suggestions: &Suggestions, cancel: &AtomicBool) -> Option<LookAlikes> {
    let stacked: HashSet<usize> = suggestions.stacks.iter().flatten().copied().collect();
    let left: Vec<&Face> = input
        .view
        .iter()
        .filter(|i| suggestions.by_face.get(**i).is_some_and(Option::is_none) && !stacked.contains(i))
        .filter_map(|i| input.faces.get(*i))
        .take(MAX_ARRANGED)
        .collect();
    let chain_of = fingerprint(&left.iter().map(|f| (f.key(), f.stamp)).collect::<Vec<_>>());
    let reused = state.chain_of == chain_of && state.chain.len() == left.len();
    if !reused {
        let order = nearest_chain(&left.iter().map(|f| &f.embedding[..]).collect::<Vec<_>>(), cancel)?;
        state.chain = order.into_iter().filter_map(|i| left.get(i).map(|f| f.key())).collect();
        state.chain_of = chain_of;
    }
    Some(LookAlikes { order: state.chain.clone(), reused })
}

/// The stacks and the single faces that are shown without a suggestion, the biggest first and without the faces the user took out of a
/// suggested person, with whom each face is suggested by itself
/// at the counting setting.
fn to_gather(input: &Input, scores: &Scores, magnets: &Magnets, stacks: &Stacks, suggestions: &Suggestions) -> Gather {
    let free = |i: &usize| suggestions.by_face.get(*i).is_some_and(Option::is_none);
    let mut units: Vec<Vec<usize>> = suggestions.stacks.iter().filter(|s| s.first().is_some_and(free)).cloned().collect();
    let stacked: HashSet<usize> = suggestions.stacks.iter().flatten().copied().collect();
    units.extend(input.view.iter().filter(|i| free(i) && !stacked.contains(i)).map(|i| vec![*i]));
    if input.faces.iter().any(|f| f.taken_out) {
        let stays = |i: &usize| input.faces.get(*i).is_some_and(|f| !f.taken_out);
        units.iter_mut().for_each(|unit| unit.retain(stays));
        units.retain(|unit| !unit.is_empty());
        // (a stack that lost faces may not be bigger than the next any more; equal ones keep their order)
        units.sort_by_key(|unit| std::cmp::Reverse(unit.len()));
    }
    let own = |i: &usize| Some((*i, magnets.suggestion(*i, scores.best.get(*i)?, input.settings)?.person));
    let own = units.iter().flatten().filter_map(own).collect();
    Gather { units, own, stack_bar: stacks.bar }
}

/// A run: score the faces, make stacks, suggest names and put the rest in look-alike order. `None` when `cancel` was set. Run
/// it inside the rayon pool it should use.
pub(crate) fn arrange(state: &mut State, input: &Input, cancel: &AtomicBool, progress: &(dyn Fn(usize, usize) + Sync)) -> Option<Output> {
    let sample = Sample::of(&input.people, input.faces.len());
    let unnamed = input.faces.len();
    let hidden: usize = if sample.enough().is_ok() { input.people.iter().map(|p| p.faces.len()).sum() } else { 0 };
    // (the unnamed faces are gone through twice, to score them and to stack those shown, and the named ones in between: each time
    // counts for half a face)
    let all = unnamed + hidden + input.view.len();
    let step = |done: usize| progress(done / 2, all / 2);
    let scores = score(state, input, cancel, &|done, _| step(done))?;
    let shown = shown_setting(state, input, &scores, cancel, &|done, _| step(unnamed + done))?;
    let magnets = faces_magnets::find(&state.scorer, input, &scores.best, cancel)?;
    let stacks = stacks(state, input, cancel, &|done| step(unnamed + hidden + done))?;
    let suggestions = suggest(state, input, &scores, &magnets, &stacks, shown.settings, cancel)?;
    let chain = look_alikes(state, input, &suggestions, cancel)?;
    let named = input.view.iter().filter_map(|i| {
        let (face, c) = (input.faces.get(*i)?, suggestions.by_face.get(*i).copied().flatten()?);
        Some((face.key(), (face.stamp, input.people.get(c.person)?.shown.clone(), c.score)))
    });
    let with_stamp = |i: &usize| input.faces.get(*i).map(|f| (f.key(), f.stamp));
    let gather = to_gather(input, &scores, &magnets, &stacks, &suggestions);
    Some(Output {
        suggestions: named.collect(),
        chain: chain.order,
        stacks: suggestions.stacks.iter().map(|s| s.iter().filter_map(with_stamp).collect()).collect(),
        bar: stacks.bar,
        stack_new: stacks.new,
        stack_compared: stacks.compared,
        shown,
        sample,
        magnets: magnets.found,
        scored: state.scorer.last_scored,
        hidden_scored: if hidden > 0 { state.hidden.last_scored } else { 0 },
        chain_reused: chain.reused,
        gather,
    })
}

/// What the last finished run worked out, and for which [`Ask`].
#[derive(Default)]
struct Last {
    sig: u64,
    /// The setting, how much there was to work it out from, and what it was worked out for ([`Ask::setting_sig`]).
    setting: Option<(u64, Shown, Sample)>,
    /// The magnet faces, for the same.
    magnets: Found,
    suggestions: HashMap<Key, (u64, String, f32)>,
    chain: HashMap<Key, usize>,
    /// For each stacked face: where the last run put it.
    stack_of: HashMap<Key, StackSlot>,
}

/// Where the last run put a stacked face.
struct StackSlot {
    /// Which stack it is in (its number in the last run's order).
    stack: usize,
    /// The stamp the face was stacked at.
    stamp: u64,
    /// Its place in the stack (the most typical first).
    place: usize,
}

impl Last {
    /// What a finished run worked out: its suggestions, its look-alike order and its stacks (each as the faces in it with the stamp
    /// they were stacked at, the most typical first).
    fn new(sig: u64, suggestions: HashMap<Key, (u64, String, f32)>, chain: &[Key], stacks: &[Vec<(Key, u64)>]) -> Last {
        let chain = chain.iter().enumerate().map(|(i, k)| (*k, i)).collect();
        let stack_of = stacks
            .iter()
            .enumerate()
            .flat_map(|(stack, m)| m.iter().enumerate().map(move |(place, (k, stamp))| (*k, StackSlot { stack, stamp: *stamp, place })))
            .collect();
        Last { sig, setting: None, magnets: Found::default(), suggestions, chain, stack_of }
    }
}

/// A run on its thread: what it is for, how to stop it, and where its result comes.
struct Running {
    sig: u64,
    setting_sig: u64,
    cancel: Arc<AtomicBool>,
    rx: std::sync::mpsc::Receiver<Done>,
}

impl Drop for Running {
    /// Dropped before it was taken in (another library, the session going away): the thread stops at its next chunk.
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

/// What a run hands back: what it kept for the next run, and its result unless it was cancelled.
struct Done {
    state: State,
    output: Option<Output>,
    /// What it worked on.
    input: Input,
}

/// The runs that put the Unnamed faces in order, one at a time, and what the last one worked out.
#[derive(Default)]
pub(crate) struct Jobs {
    /// The library's faces at the last ask.
    library: Option<Arc<LibraryFaces>>,
    /// The photos the last run put in order ([`Ask`]).
    view: Option<Option<Vec<u64>>>,
    /// What the next run starts from; away with the run while it runs.
    state: Option<State>,
    running: Option<Running>,
    last: Option<Last>,
    /// How many runs have ended, so a frontend knows when to ask again.
    pub ended: u64,
    /// The signature of a run that was cancelled or failed: it is not started again until something changes.
    stopped: Option<u64>,
    /// What the last result's run cost, in person scores (a face against a person is one).
    pub last_scored: usize,
    /// What scoring the hidden named faces cost it.
    pub hidden_scored: usize,
    /// The last result's run took the look-alike order of the run before it instead of working it out again.
    pub chain_reused: bool,
    /// What the last result's stacking cost: the faces it looked for look-alikes of, and the comparisons of two faces it made.
    pub stack_new: usize,
    pub stack_compared: usize,
    /// The bar the last result's stacks were made at.
    pub bar: f32,
    /// The runs that gather suggested people from what these find.
    pub gathering: crate::faces_suggested::Jobs,
    /// Tests only: a run waits here until this is false (or half a minute has passed, so a regression fails instead of hanging).
    #[cfg(any(test, feature = "test-hooks"))]
    pub hold: Option<Arc<AtomicBool>>,
    /// Tests only: how the next runs go wrong.
    #[cfg(test)]
    pub fail: Option<Fail>,
}

/// How a test makes a run go wrong.
#[cfg(test)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Fail {
    /// The run's row is cancelled as the run starts.
    Cancel,
    /// The thread panics.
    Panic,
    /// No thread can be started.
    Spawn,
}

impl Jobs {
    /// Another library was opened: whatever ran is stopped and forgotten.
    pub fn reset(&mut self) {
        *self = Jobs { ended: self.ended.wrapping_add(1), ..Jobs::default() };
    }

    /// Nothing is kept: no run, no result, no state, nothing stopped (what opening another library leaves).
    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.running.is_none() && self.last.is_none() && self.state.is_none() && self.stopped.is_none() && self.last_scored == 0
    }

    pub fn is_running(&self) -> bool {
        self.running.is_some()
    }

    /// The library's faces as they are now.
    pub fn list(&mut self, catalog: &lightcraft_catalog::Catalog, index: &crate::faces_index::Index) -> Arc<LibraryFaces> {
        let library = LibraryFaces::list(self.library.as_ref(), catalog, index);
        self.library = Some(library.clone());
        library
    }

    /// The setting the last finished run worked out for this model, however the library has changed since.
    pub fn shown(&self, model: u64) -> Option<(Shown, Sample)> {
        let (_, shown, sample) = self.last.as_ref()?.setting?;
        (shown.settings.model == model).then_some((shown, sample))
    }

    /// The magnet faces the last finished run found for this model, however the library has changed since.
    pub fn magnets(&self, model: u64) -> Option<&Found> {
        self.shown(model)?;
        Some(&self.last.as_ref()?.magnets)
    }

    /// Whether [`Jobs::shown`] and [`Jobs::magnets`] are for the library as it is.
    pub fn is_setting_current(&self, settings: Settings, library: &LibraryFaces) -> bool {
        self.last.as_ref().and_then(|l| l.setting).is_some_and(|(sig, _, _)| sig == Ask::setting_sig(settings, library))
    }

    /// What the last run suggests for the stack that the face `key` is in (its name and score, or nothing). `None` when it put the
    /// face, as it is now (`stamp`), in no stack: the face goes by itself then.
    pub fn stack_suggestion(&self, key: &Key, stamp: u64) -> Option<Option<(&str, f32)>> {
        let last = self.last.as_ref()?;
        last.stack_of.get(key).filter(|s| s.stamp == stamp)?;
        Some(last.suggestions.get(key).filter(|(was, _, _)| *was == stamp).map(|(_, name, score)| (name.as_str(), *score)))
    }

    /// The photos the last run put in order: a run that is only for the setting keeps to them, so that the order on the screen
    /// stays the last one. No photos when there was no run.
    pub fn view(&self) -> Option<Vec<u64>> {
        self.view.clone().unwrap_or(Some(Vec::new()))
    }

    /// Whether the last result is for `sig`.
    pub fn is_current(&self, sig: u64) -> bool {
        self.last.as_ref().is_some_and(|l| l.sig == sig)
    }

    /// Whether the run for `sig` was cancelled or failed.
    pub fn was_stopped(&self, sig: u64) -> bool {
        self.stopped == Some(sig)
    }

    /// A caller that waits starts a run of its own, whatever became of an earlier one for the same inputs.
    pub fn forget_stop(&mut self, sig: u64) {
        if self.stopped == Some(sig) {
            self.stopped = None;
        }
    }

    /// Take in the run's result when it is there (`block`: wait for it). Whether a run ended.
    pub fn take_in(&mut self, block: bool) -> bool {
        let Some(running) = &self.running else { return false };
        let got = if block {
            running.rx.recv().map_err(|_| ())
        } else {
            match running.rx.try_recv() {
                Ok(done) => Ok(done),
                Err(std::sync::mpsc::TryRecvError::Empty) => return false,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => Err(()),
            }
        };
        let (sig, setting_sig) = (running.sig, running.setting_sig);
        self.running = None;
        self.ended = self.ended.wrapping_add(1);
        match got {
            Ok(Done { state, output: Some(output), input }) => {
                self.state = Some(state);
                self.stopped = None;
                (self.last_scored, self.chain_reused) = (output.scored, output.chain_reused);
                self.hidden_scored = output.hidden_scored;
                (self.stack_new, self.stack_compared, self.bar) = (output.stack_new, output.stack_compared, output.bar);
                let setting = Some((setting_sig, output.shown, output.sample));
                self.last = Some(Last { setting, magnets: output.magnets, ..Last::new(sig, output.suggestions, &output.chain, &output.stacks) });
                self.gathering.offer(sig, input, output.gather);
            }
            Ok(Done { state, output: None, .. }) => {
                self.state = Some(state);
                self.stopped = Some(sig);
            }
            // the thread ended without a result (it panicked): what it kept is lost
            Err(()) => {
                self.state = None;
                self.stopped = Some(sig);
            }
        }
        true
    }

    /// Take in the suggested people that were gathered (`block`: wait for them), and have those of the last run gathered next.
    /// `all_threads` as in [`Jobs::start`].
    pub fn gather(&mut self, activity: &crate::activity::Activity, block: bool, all_threads: bool) {
        if self.gathering.take_in(block) {
            self.ended = self.ended.wrapping_add(1);
        }
        self.gathering.start(activity, all_threads);
    }

    /// The faces of `listed` that are in suggested people, as places in it: the biggest group first, the most typical face of each first.
    /// A face that has a suggestion by now is in none, and a group with fewer than [`BIG`] faces left is none.
    fn suggested_people(&self, listed: &[Listed]) -> Vec<Vec<usize>> {
        let suggested =
            |f: &Listed, stamp: u64| self.last.as_ref().and_then(|l| l.suggestions.get(&f.key())).is_some_and(|(was, _, _)| *was == stamp);
        let mut groups: HashMap<usize, Vec<(usize, usize)>> = HashMap::new();
        for (i, f) in listed.iter().enumerate() {
            if let Some(stamp) = f.stamp
                && let Some((group, place)) = self.gathering.place(&f.key(), stamp)
                && !suggested(f, stamp)
            {
                groups.entry(group).or_default().push((place, i));
            }
        }
        let mut groups: Vec<(usize, Vec<(usize, usize)>)> = groups.into_iter().filter(|(_, faces)| faces.len() >= BIG).collect();
        groups.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then(a.0.cmp(&b.0)));
        let faces = |(_, mut faces): (usize, Vec<(usize, usize)>)| {
            faces.sort_unstable();
            faces.into_iter().map(|(_, i)| i).collect()
        };
        groups.into_iter().map(faces).collect()
    }

    /// Start a run on a thread of its own, with a row in the activity stack for as long as it runs. `all_threads`: use
    /// every thread rayon has (the caller waits), else one is left for the window. False when no thread could be started.
    ///
    /// When no thread can be started nothing is kept of the attempt (no row, what the last run kept is still there) and the run is
    /// marked as stopped for these inputs, so that it is not tried again on every ask; [`Jobs::forget_stop`] allows it.
    pub fn start(&mut self, activity: &crate::activity::Activity, ask: Ask, all_threads: bool) -> bool {
        let (sig, setting_sig) = (ask.sig(), Ask::setting_sig(ask.settings, &ask.library));
        self.view = Some(ask.photos.clone());
        #[cfg(test)]
        if self.fail == Some(Fail::Spawn) {
            self.stopped = Some(sig);
            return false;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let task = activity.start("faceOrder", "Comparing unnamed faces", crate::activity::Cancel::Flag(cancel.clone()));
        let (tx, rx) = std::sync::mpsc::channel();
        // what the last run kept goes with the thread through a slot, so that a thread that cannot be started gives it back
        let slot = Arc::new(std::sync::Mutex::new(self.state.take()));
        let thread_slot = slot.clone();
        let flag = cancel.clone();
        #[cfg(any(test, feature = "test-hooks"))]
        let hold = self.hold.clone();
        #[cfg(test)]
        let fail = self.fail;
        let job = move || {
            let mut state = thread_slot.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take().unwrap_or_default();
            #[cfg(any(test, feature = "test-hooks"))]
            {
                let until = std::time::Instant::now() + std::time::Duration::from_secs(30);
                while hold.as_ref().is_some_and(|h| h.load(Ordering::Relaxed)) && !flag.load(Ordering::Relaxed) && std::time::Instant::now() < until {
                    std::thread::sleep(std::time::Duration::from_millis(1));
                }
            }
            #[cfg(test)]
            match fail {
                Some(Fail::Cancel) => flag.store(true, Ordering::Relaxed),
                Some(Fail::Panic) => panic!("a run that panics"),
                _ => {}
            }
            let progress = |done: usize, total: usize| task.progress(done as u64, total as u64);
            let threads = rayon::current_num_threads();
            let threads = if all_threads { threads } else { threads.saturating_sub(1).max(1) };
            let pool = rayon::ThreadPoolBuilder::new().num_threads(threads).thread_name(|i| format!("face-order-{i}")).build().ok();
            let input = ask.input();
            let output = match &pool {
                Some(pool) => pool.install(|| arrange(&mut state, &input, &flag, &progress)),
                None => arrange(&mut state, &input, &flag, &progress),
            };
            // the row goes with the run, before the result is announced
            drop(task);
            let _ = tx.send(Done { state, output, input });
        };
        match std::thread::Builder::new().name("face-order".into()).spawn(job) {
            Ok(_) => {
                self.running = Some(Running { sig, setting_sig, cancel, rx });
                true
            }
            Err(e) => {
                log::warn!("could not start the thread that puts the unnamed faces in order: {e}");
                // (the job was dropped with its row; what it was to start from is put back)
                self.state = slot.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take();
                self.stopped = Some(sig);
                false
            }
        }
    }

    /// The faces `listed` (photo, region and the stamp they were embedded and scored at, none when not embedded; in
    /// photo and region order) as they are put now: the positions in the order, which of them carry a suggestion, and
    /// whether any were put next to look-alikes.
    ///
    /// The faces of suggested people ([`Arrangement::people`]) are left out. First the faces
    /// the last run scored at the same stamp keep their suggestion, the likeliest first. Then the stacks the last
    /// run made, the biggest first, with the faces of each that are listed (a stack with one face listed is that face alone,
    /// after the look-alikes), then the others without a suggestion in look-alike order where the last run had them in it,
    /// then in photo order, then the faces not embedded.
    ///
    /// With `stacks_first` every stack comes before any single face instead: the biggest first, stacks of one size by the score
    /// of their suggestion, the best first, and those without one after them; then the single faces in the order above.
    ///
    /// The boxes without a clear face come after all of that either way.
    ///
    /// The names of the suggestions are copied for the first `limit` entries of the order only.
    pub fn arrange(&self, listed: &[Listed], limit: usize, stacks_first: bool) -> Arrangement {
        let last = self.last.as_ref();
        let people = self.suggested_people(listed);
        let apart: HashSet<usize> = people.iter().flatten().copied().collect();
        // the listed faces of each stack: (place in the stack, place in `listed`)
        let mut in_stack: HashMap<usize, Vec<(usize, usize)>> = HashMap::new();
        let mut slots: Vec<Slot> = Vec::with_capacity(listed.len());
        for (place, face) in listed.iter().enumerate().filter(|(place, _)| !apart.contains(place)) {
            let key = face.key();
            let Some(stamp) = face.stamp else {
                slots.push(Slot::new(Group::Unembedded, place));
                continue;
            };
            if let Some(s) = last.and_then(|l| l.stack_of.get(&key)).filter(|s| s.stamp == stamp) {
                in_stack.entry(s.stack).or_default().push((s.place, place));
            } else if let Some((_, _, score)) = last.and_then(|l| l.suggestions.get(&key)).filter(|(was, _, _)| *was == stamp) {
                slots.push(Slot::suggested(*score, place));
            } else if let Some(pos) = last.and_then(|l| l.chain.get(&key)) {
                slots.push(Slot { chain: *pos, ..Slot::new(Group::LookAlike, place) });
            } else {
                slots.push(Slot::new(Group::Unscored, place));
            }
        }
        let mut stacks: HashMap<usize, Vec<usize>> = HashMap::new();
        // the score a face was suggested its name with, when the last run scored it at the stamp it has now
        let suggestion_at = |place: usize| -> Option<f32> {
            let face = listed.get(place)?;
            last?.suggestions.get(&face.key()).filter(|(was, _, _)| Some(was) == face.stamp.as_ref()).map(|(_, _, score)| *score)
        };
        for (_, mut faces) in in_stack {
            faces.sort_unstable();
            let places: Vec<usize> = faces.into_iter().map(|(_, place)| place).collect();
            match places.as_slice() {
                // a stack with one face in scope is that face alone: where it goes with its suggestion, else after the look-alikes
                [only] => match suggestion_at(*only) {
                    Some(score) => slots.push(Slot::suggested(score, *only)),
                    None => slots.push(Slot { chain: ALONE, ..Slot::new(Group::LookAlike, *only) }),
                },
                // a stack with a suggestion (all its faces share it) sorts among the suggested faces by its score;
                // with `stacks_first` every stack goes ahead of the single faces, the biggest first, then by that score
                [first, ..] => {
                    let size_order = usize::MAX - places.len();
                    let slot = match suggestion_at(*first) {
                        Some(score) if stacks_first => {
                            let mut slot = Slot::suggested(score, *first);
                            (slot.group, slot.size_order) = (Group::StackFirst, size_order);
                            slot
                        }
                        Some(score) => Slot::suggested(score, *first),
                        None => {
                            let group = if stacks_first { Group::StackFirst } else { Group::Stack };
                            // (after the stacks of its size with a suggestion)
                            Slot { size_order, score: f32::NEG_INFINITY, ..Slot::new(group, *first) }
                        }
                    };
                    slots.push(slot);
                    stacks.insert(*first, places);
                }
                [] => {}
            }
        }
        // the boxes without a clear face go last, a stack by its most typical face
        for slot in &mut slots {
            if let Some(quality) = listed.get(slot.place).and_then(|f| f.quality).filter(|q| *q < crate::faces_quality::CUT) {
                *slot = Slot { score: quality, suggested: slot.suggested, ..Slot::new(Group::Unclear, slot.place) };
            }
        }
        // `listed` is in photo and region order, so the place in it is that order
        slots.sort_by(Slot::order);
        let clear = slots.iter().take_while(|s| s.group != Group::Unclear).count();
        let unclear_faces = slots.iter().skip(clear).map(|s| stacks.get(&s.place).map_or(1, Vec::len)).sum();
        let mut suggestions = HashMap::new();
        // (every face of a stack with a suggestion carries it, not only the one that shows it)
        let suggested = slots.iter().take(limit).filter(|s| s.suggested).flat_map(|s| stacks.get(&s.place).cloned().unwrap_or_else(|| vec![s.place]));
        for face in suggested.filter_map(|place| listed.get(place)) {
            if let Some((_, name, score)) = last.and_then(|l| l.suggestions.get(&face.key())) {
                suggestions.insert((face.photo, face.index), (name.clone(), *score));
            }
        }
        Arrangement {
            people,
            suggested: slots.first().is_some_and(|s| s.suggested && s.group != Group::Unclear),
            look_alike: slots.iter().filter(|s| s.group == Group::LookAlike && s.chain != ALONE).count() >= 2,
            stacks: slots.iter().filter(|s| stacks.contains_key(&s.place)).count(),
            bar: last.map(|_| self.bar),
            clear,
            unclear_faces,
            order: slots
                .into_iter()
                .map(|s| match stacks.remove(&s.place) {
                    Some(places) => Item::Stack(places),
                    None => Item::Face(s.place),
                })
                .collect(),
            suggestions,
        }
    }
}

/// The groups the faces are put in, in the order of the groups (the first goes first).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Group {
    /// With stacks first: every stack, the biggest first, then by the score of its suggestion.
    StackFirst,
    /// Faces and stacks with a suggestion, the likeliest first.
    Suggested,
    /// Stacks without a suggestion, the biggest first.
    Stack,
    /// Faces without one, next to their look-alikes where the last run had them in its look-alike order.
    LookAlike,
    /// Faces the last run did not score at their stamp yet, in photo order.
    Unscored,
    /// Faces that are not embedded.
    Unembedded,
    /// Boxes without a clear face ([`crate::faces_quality::CUT`]), whatever else is known of them, the clearest first.
    Unclear,
}

/// The place of a [`Slot`] in the look-alike order of a face that is the only one of its stack in scope: after the others.
const ALONE: usize = usize::MAX;

/// Where one tile (a face, or a stack shown by its first face) goes in the order [`Jobs::arrange`] makes.
struct Slot {
    group: Group,
    /// Within [`Group::StackFirst`] and [`Group::Stack`]: the bigger the stack the smaller this is.
    size_order: usize,
    /// The score of the suggestion, the highest first (negative infinity for a stack without one).
    score: f32,
    /// The tile carries a suggestion.
    suggested: bool,
    /// Within [`Group::LookAlike`]: the position in the look-alike order ([`ALONE`] for a face that has none).
    chain: usize,
    /// The place in the list that was asked about (the tile's first face): photo and region order, which settles the rest.
    place: usize,
}

impl Slot {
    fn new(group: Group, place: usize) -> Slot {
        Slot { group, size_order: 0, score: 0.0, suggested: false, chain: 0, place }
    }

    /// A face or stack that carries a suggestion of `score`, among the suggested.
    fn suggested(score: f32, place: usize) -> Slot {
        Slot { score, suggested: true, ..Slot::new(Group::Suggested, place) }
    }

    /// The order of the tiles: group, then within the group as each says, then by place.
    fn order(a: &Slot, b: &Slot) -> std::cmp::Ordering {
        a.group
            .cmp(&b.group)
            .then(a.size_order.cmp(&b.size_order))
            .then(b.score.total_cmp(&a.score))
            .then(a.chain.cmp(&b.chain))
            .then(a.place.cmp(&b.place))
    }
}

/// A face as [`Jobs::arrange`] is asked about it.
pub(crate) struct Listed {
    pub photo: u64,
    /// Its region.
    pub index: usize,
    /// Its own box, as bits.
    pub rect: [u64; 4],
    /// Which of the photo's faces with that very box it is.
    pub ord: u32,
    /// The stamp it was embedded and scored at (none when not embedded).
    pub stamp: Option<u64>,
    /// How clear the face is ([`crate::faces_quality::Qualities::get`]; none when it was not measured).
    pub quality: Option<f32>,
}

impl Listed {
    fn key(&self) -> Key {
        (self.photo, self.rect, self.ord)
    }
}

/// One tile of the arrangement: a face, or a stack of faces (the most typical first).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Item {
    Face(usize),
    Stack(Vec<usize>),
}

/// How the faces were put by [`Jobs::arrange`].
pub(crate) struct Arrangement {
    /// The faces of each suggested person, as places in the list that was asked about; they are not in `order`.
    pub people: Vec<Vec<usize>>,
    /// What to show, in order: a face or a stack, as places in the list that was asked about.
    pub order: Vec<Item>,
    pub suggested: bool,
    pub look_alike: bool,
    /// How many stacks there are in `order`.
    pub stacks: usize,
    /// The bar the stacks were made at, when a run has finished.
    pub bar: Option<f32>,
    /// How many entries of `order` come before the boxes without a clear face, and how many faces those hold.
    pub clear: usize,
    pub unclear_faces: usize,
    pub suggestions: HashMap<(u64, usize), (String, f32)>,
}

/// What the tests look at.
#[cfg(test)]
impl Scorer {
    fn kept(&self) -> std::collections::HashSet<Key> {
        self.entries.keys().copied().collect()
    }

    /// The name (and score) each face is suggested at `settings`.
    fn update(
        &mut self,
        settings: Settings,
        people: &[Person],
        faces: &[Face],
        cancel: &AtomicBool,
        progress: &(dyn Fn(usize, usize) + Sync),
    ) -> Option<Vec<Option<(String, f32)>>> {
        let best = self.best(settings.model, people, faces, cancel, progress)?;
        Some(best.iter().map(|b| b.suggestion(settings).and_then(|c| Some((people.get(c.person)?.shown.clone(), c.score)))).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A small deterministic generator (xorshift64*), so a failing seed can be run again.
    struct Rng(u64);

    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 >> 12;
            self.0 ^= self.0 << 25;
            self.0 ^= self.0 >> 27;
            self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
        }

        fn below(&mut self, n: usize) -> usize {
            (self.next() >> 33) as usize % n.max(1)
        }

        fn unit(&mut self, dim: usize) -> Arc<[f32]> {
            let v: Vec<f32> = (0..dim).map(|_| (self.next() >> 40) as f32 / (1u64 << 24) as f32 - 0.5).collect();
            let n = v.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-9);
            v.into_iter().map(|x| x / n).collect()
        }
    }

    const NAMES: [&str; 9] = ["Ann", "Bob", "Cy", "Di", "Eve", "Flo", "Gus", "Hal", "Ida"];

    struct Named {
        name: String,
        id: u64,
        embedding: Arc<[f32]>,
    }

    struct Loose {
        id: u64,
        rect: u64,
        embedding: Arc<[f32]>,
        rejected: Vec<String>,
    }

    #[derive(Default)]
    struct World {
        named: Vec<Named>,
        loose: Vec<Loose>,
        next: u64,
    }

    fn cased(rng: &mut Rng, name: &str) -> String {
        if rng.below(2) == 0 { name.to_uppercase() } else { name.to_lowercase() }
    }

    impl World {
        fn people(&self) -> Vec<Person> {
            let mut out: Vec<Person> = Vec::new();
            for n in &self.named {
                let key = n.name.to_lowercase();
                match out.iter_mut().find(|p| p.key == key) {
                    Some(p) => p.add(&n.name, (n.id, [0; 4], 0), n.embedding.clone()),
                    None => {
                        let mut p = Person::new(key, n.name.clone());
                        p.add(&n.name, (n.id, [0; 4], 0), n.embedding.clone());
                        out.push(p);
                    }
                }
            }
            out
        }

        fn faces(&self) -> Vec<Face> {
            self.loose.iter().map(|l| Face::new(l.id, [l.rect, 0, 0, 0], 0, l.embedding.clone(), &l.rejected)).collect()
        }

        /// What scoring every face against everybody from scratch gives, as the suggestion code did before there was a scorer.
        fn reference(&self, settings: Settings) -> Vec<Option<(String, f32)>> {
            let gallery: Vec<(&str, &[f32])> = self.named.iter().map(|n| (n.name.as_str(), &n.embedding[..])).collect();
            self.loose
                .iter()
                .map(|l| {
                    let keys: Vec<String> = l.rejected.iter().map(|r| r.trim().to_lowercase()).collect();
                    let kept: Vec<(&str, &[f32])> = gallery.iter().filter(|(n, _)| !keys.contains(&n.trim().to_lowercase())).copied().collect();
                    let x = matching::suggest(&matching::rank(&l.embedding, &kept), settings.threshold, settings.margin)?;
                    Some((x.name, x.score))
                })
                .collect()
        }

        /// One random change of the kinds the People view makes.
        fn change(&mut self, rng: &mut Rng, dim: usize) {
            self.next += 1;
            let id = self.next;
            match rng.below(9) {
                // a naming
                0 | 1 if !self.loose.is_empty() => {
                    let l = self.loose.remove(rng.below(self.loose.len()));
                    let base = NAMES[rng.below(NAMES.len())];
                    // the name of someone who is already named keeps their spelling, as the commands do not: any spelling
                    let name = cased(rng, base);
                    self.named.push(Named { name, id, embedding: l.embedding });
                }
                // an un-naming
                2 if !self.named.is_empty() => {
                    let n = self.named.remove(rng.below(self.named.len()));
                    self.loose.push(Loose { id, rect: 1, embedding: n.embedding, rejected: Vec::new() });
                }
                // a rename that only changes the capitalization of one person
                3 if !self.named.is_empty() => {
                    let from = self.named[rng.below(self.named.len())].name.to_lowercase();
                    let to = cased(rng, &from);
                    for n in self.named.iter_mut().filter(|n| n.name.to_lowercase() == from) {
                        n.name = to.clone();
                    }
                }
                // a merge of two people
                4 if !self.named.is_empty() => {
                    let from = self.named[rng.below(self.named.len())].name.to_lowercase();
                    let to = NAMES[rng.below(NAMES.len())];
                    for n in self.named.iter_mut().filter(|n| n.name.to_lowercase() == from) {
                        n.name = to.to_string();
                    }
                }
                // a rejected name
                5 | 6 if !self.loose.is_empty() => {
                    let i = rng.below(self.loose.len());
                    let base = NAMES[rng.below(NAMES.len())];
                    let name = cased(rng, base);
                    self.loose[i].rejected.push(format!(" {name}"));
                }
                // a box moved, or removed
                7 if !self.loose.is_empty() => {
                    let i = rng.below(self.loose.len());
                    self.loose[i].rect += 1;
                }
                8 if !self.loose.is_empty() => {
                    self.loose.remove(rng.below(self.loose.len()));
                }
                // a face the scan found
                _ => self.loose.push(Loose { id, rect: 0, embedding: rng.unit(dim), rejected: Vec::new() }),
            }
        }
    }

    fn everything(settings: Settings, people: Vec<Person>, faces: Vec<Face>) -> Input {
        let view = (0..faces.len()).collect();
        Input { settings, people, faces, view }
    }

    fn settings() -> Settings {
        Settings { model: 1, threshold: 0.2, margin: 0.05 }
    }

    /// The faces in the order a list of them is shown, as `outcome` puts them (they are listed in photo and region order).
    fn shown_order(outcome: &Output, faces: &[Face]) -> Vec<usize> {
        let chain = outcome.chain.iter().enumerate().map(|(i, k)| (*k, i)).collect();
        let jobs = Jobs { last: Some(Last { sig: 0, suggestions: outcome.suggestions.clone(), chain, ..Last::default() }), ..Jobs::default() };
        let listed: Vec<Listed> = faces
            .iter()
            .enumerate()
            .map(|(i, f)| Listed { photo: f.photo, index: i, rect: f.rect, ord: f.ord, stamp: Some(f.stamp), quality: None })
            .collect();
        jobs.arrange(&listed, usize::MAX, false)
            .order
            .into_iter()
            .flat_map(|i| match i {
                Item::Face(i) => vec![i],
                Item::Stack(s) => s,
            })
            .collect()
    }

    /// What `state` (which has worked through the changes so far) gives for `w`, against what a fresh state gives for the same
    /// input and what scoring everyone against every face gives: the same suggestions, scores (to the last bit), look-alike
    /// order and face order. How many faces have a suggestion.
    fn same_as_from_scratch(state: &mut State, w: &World, settings: Settings, seed: u64, step: usize) -> usize {
        let input = everything(settings, w.people(), w.faces());
        let quiet = AtomicBool::new(false);
        let got = arrange(state, &input, &quiet, &|_, _| {}).expect("not cancelled");
        let want = arrange(&mut State::default(), &input, &quiet, &|_, _| {}).expect("not cancelled");
        assert_eq!(got.suggestions, want.suggestions, "seed {seed} step {step}");
        assert_eq!(got.chain, want.chain, "seed {seed} step {step}: the look-alike order");
        assert_eq!(shown_order(&got, &input.faces), shown_order(&want, &input.faces), "seed {seed} step {step}: the order of the faces");
        let by_face: Vec<Option<(String, f32)>> =
            input.faces.iter().map(|f| got.suggestions.get(&f.key()).map(|(_, name, score)| (name.clone(), *score))).collect();
        same(&by_face, &w.reference(settings), seed, step);
        assert_eq!(state.scorer.kept().len(), w.loose.len(), "what is kept is what was asked about");
        got.suggestions.len()
    }

    fn run(scorer: &mut Scorer, w: &World) -> Vec<Option<(String, f32)>> {
        scorer.update(settings(), &w.people(), &w.faces(), &AtomicBool::new(false), &|_, _| {}).expect("not cancelled")
    }

    fn same(a: &[Option<(String, f32)>], b: &[Option<(String, f32)>], seed: u64, step: usize) {
        assert_eq!(a.len(), b.len(), "seed {seed} step {step}");
        for (i, (x, y)) in a.iter().zip(b).enumerate() {
            match (x, y) {
                (None, None) => {}
                (Some((n, s)), Some((m, t))) => assert!(n == m && (s - t).abs() < 1e-6, "seed {seed} step {step} face {i}: {x:?} vs {y:?}"),
                _ => panic!("seed {seed} step {step} face {i}: {x:?} vs {y:?}"),
            }
        }
    }

    #[test]
    fn a_change_gives_what_scoring_everyone_again_gives_for_every_face() {
        // (many dimensions: random faces are almost never alike enough to stack, and stacks are the business of other tests)
        let dim = 40;
        for seed in 1..=300u64 {
            let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
            let mut w = World::default();
            for _ in 0..14 {
                w.next += 1;
                let id = w.next;
                w.named.push(Named { name: NAMES[rng.below(NAMES.len())].to_string(), id, embedding: rng.unit(dim) });
            }
            for _ in 0..10 {
                w.next += 1;
                let id = w.next;
                w.loose.push(Loose { id, rect: 0, embedding: rng.unit(dim), rejected: Vec::new() });
            }
            let mut state = State::default();
            let mut now = settings();
            let mut suggested = same_as_from_scratch(&mut state, &w, now, seed, 0);
            for step in 1..=30 {
                match rng.below(12) {
                    // a changed model scores everything again
                    0 => now.model = if now.model == 1 { 2 } else { 1 },
                    // a changed bar only changes what is suggested from the scores
                    1 => now.threshold = [0.1, 0.2, 0.35][rng.below(3)],
                    _ => w.change(&mut rng, dim),
                }
                suggested += same_as_from_scratch(&mut state, &w, now, seed, step);
            }
            assert!(suggested > 0, "seed {seed}: no face was ever suggested a name, so nothing was compared");
        }
    }

    /// Scored together from scratch: the person with the best mean of the faces' scores against them, a face counting for nobody it
    /// rejected, when that passes.
    fn reference_together(people: &[Person], faces: &[&Face], left_out: &HashSet<Key>, settings: Settings) -> Option<(usize, f32)> {
        let mut means: Vec<(usize, f64)> = Vec::new();
        for (i, p) in people.iter().enumerate() {
            let theirs = p.without(left_out).1;
            let scores: Vec<f64> = faces
                .iter()
                .filter(|f| !f.rejected.contains(&p.key))
                .map(|f| {
                    let mut c: Vec<f32> = theirs.iter().map(|e| f.embedding.iter().zip(*e).map(|(x, y)| x * y).sum()).collect();
                    c.sort_by(|a, b| b.total_cmp(a));
                    f64::from(c[0] + c[1]) / 2.0
                })
                .collect();
            if !scores.is_empty() {
                means.push((i, scores.iter().sum::<f64>() / scores.len() as f64));
            }
        }
        means.sort_by(|a, b| b.1.total_cmp(&a.1));
        let (best, next) = (*means.first()?, means.get(1).map_or(f64::NEG_INFINITY, |n| n.1));
        (best.1 >= f64::from(settings.threshold) && best.1 - next >= f64::from(settings.margin)).then_some((best.0, best.1 as f32))
    }

    #[test]
    fn faces_scored_together_get_what_scoring_each_against_everybody_gives_also_someone_kept_for_none_of_them() {
        let dim = 12;
        let (mut suggested, mut not_kept, mut nobody) = (0, 0, 0);
        for seed in 1..=60u64 {
            let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
            let near = |rng: &mut Rng, centre: &[f32], much: f32| -> Arc<[f32]> {
                let other = rng.unit(dim);
                let v: Vec<f32> = centre.iter().zip(other.iter()).map(|(x, y)| x + much * y).collect();
                let n = v.iter().map(|x| x * x).sum::<f32>().sqrt();
                v.iter().map(|x| x / n).collect()
            };
            // thirty people with four faces each, who all look somewhat like the faces
            let centre = rng.unit(dim);
            let (mut people, mut named) = (Vec::new(), Vec::new());
            for i in 0..30u64 {
                let who = near(&mut rng, &centre, 1.0);
                let mut p = Person::new(format!("p{i:02}"), format!("P{i:02}"));
                for k in 0..4 {
                    let at = (1000 + i * 10 + k, [0; 4], 0);
                    p.add("", at, near(&mut rng, &who, 0.5));
                    named.push(at);
                }
                people.push(p);
            }
            let faces: Vec<Face> = (0..40)
                .map(|id| {
                    let rejected: Vec<String> = (0..rng.below(3)).map(|_| format!("P{:02}", rng.below(30))).collect();
                    Face::new(id, [0; 4], 0, near(&mut rng, &centre, 1.2), &rejected)
                })
                .collect();
            let mut scorer = Scorer::default();
            scorer.best(1, &people, &faces, &AtomicBool::new(false), &|_, _| {}).expect("not cancelled");
            // one face of some of the people is left out
            let some: HashSet<Key> = (0..8).map(|i| named[i * 4]).collect();
            for (threshold, margin) in [(0.5, 0.0), (0.6, 0.01), (0.7, 0.03)] {
                let settings = Settings { model: 1, threshold, margin };
                for size in [2, 3, 5, 12] {
                    let mut group: Vec<&Face> = Vec::new();
                    while group.len() < size {
                        let f = &faces[rng.below(faces.len())];
                        if !group.iter().any(|g| g.photo == f.photo) {
                            group.push(f);
                        }
                    }
                    for left_out in [&HashSet::new(), &some] {
                        let got = Together::new(&scorer, &people, left_out).suggestion(&group, settings);
                        let want = reference_together(&people, &group, left_out, settings);
                        match (got, want) {
                            (None, None) => nobody += 1,
                            (Some(got), Some((person, score))) => {
                                assert!(got.person == person && (got.score - score).abs() < 1e-5, "seed {seed}: {got:?}, {person} at {score}");
                                suggested += 1;
                                let pid = scorer.pids[&people[person].key];
                                let kept = |f: &&Face| scorer.entries[&f.key()].top.iter().any(|(p, _)| *p == pid);
                                not_kept += usize::from(!group.iter().all(kept));
                            }
                            other => panic!("seed {seed}, {size} faces at {threshold}, {margin}: {other:?}"),
                        }
                    }
                }
            }
        }
        assert!(
            suggested > 50 && not_kept > 50 && nobody > 50,
            "{suggested} suggested, {not_kept} of them not kept for every face, {nobody} without"
        );
    }

    #[test]
    fn a_change_scores_only_the_people_whose_faces_changed() {
        let mut rng = Rng(7);
        let mut w = World::default();
        for i in 0..40usize {
            w.next += 1;
            let id = w.next;
            w.named.push(Named { name: NAMES[i % NAMES.len()].to_string(), id, embedding: rng.unit(16) });
        }
        for _ in 0..50 {
            w.next += 1;
            let id = w.next;
            w.loose.push(Loose { id, rect: 0, embedding: rng.unit(16), rejected: Vec::new() });
        }
        let mut scorer = Scorer::default();
        run(&mut scorer, &w);
        assert_eq!(scorer.last_scored, 50 * NAMES.len(), "the first time every face is scored against every person");
        run(&mut scorer, &w);
        assert_eq!(scorer.last_scored, 0, "nothing changed, nothing is scored");
        // a naming: one person's faces changed
        let l = w.loose.remove(0);
        w.named.push(Named { name: "Ann".into(), id: 999, embedding: l.embedding });
        same(&run(&mut scorer, &w), &w.reference(settings()), 7, 1);
        assert_eq!(scorer.last_scored, 49, "each face that is left against Ann alone");
        // a rename that only changes the capitalization
        for n in w.named.iter_mut().filter(|n| n.name.to_lowercase() == "bob") {
            n.name = "BOB".into();
        }
        same(&run(&mut scorer, &w), &w.reference(settings()), 7, 2);
        assert_eq!(scorer.last_scored, 49);
        // a face whose box moved is scored against everybody, the others against nobody
        w.loose[3].rect += 1;
        same(&run(&mut scorer, &w), &w.reference(settings()), 7, 3);
        assert_eq!(scorer.last_scored, NAMES.len());
        // a rejection too
        w.loose[4].rejected.push("cy".into());
        same(&run(&mut scorer, &w), &w.reference(settings()), 7, 4);
        assert_eq!(scorer.last_scored, NAMES.len());
        // a merge of two people changes both
        for n in w.named.iter_mut().filter(|n| n.name.to_lowercase() == "di") {
            n.name = "Eve".into();
        }
        same(&run(&mut scorer, &w), &w.reference(settings()), 7, 5);
        assert_eq!(scorer.last_scored, 49 * 2);
    }

    #[test]
    fn a_changed_model_scores_everything_again_and_a_cancel_leaves_the_scorer_as_it_was() {
        let mut rng = Rng(11);
        let mut w = World::default();
        for i in 0..12usize {
            w.next += 1;
            let id = w.next;
            w.named.push(Named { name: NAMES[i % 5].to_string(), id, embedding: rng.unit(8) });
            w.next += 1;
            let id = w.next;
            w.loose.push(Loose { id, rect: 0, embedding: rng.unit(8), rejected: Vec::new() });
        }
        let mut scorer = Scorer::default();
        run(&mut scorer, &w);
        let cancelled = AtomicBool::new(true);
        assert!(scorer.update(settings(), &w.people(), &w.faces(), &cancelled, &|_, _| {}).is_none());
        assert_eq!(scorer.entries.len(), 12, "a cancelled run keeps what was worked out");
        let other = Settings { model: 2, ..settings() };
        let again = scorer.update(other, &w.people(), &w.faces(), &AtomicBool::new(false), &|_, _| {}).expect("not cancelled");
        same(&again, &w.reference(other), 11, 0);
        assert_eq!(scorer.last_scored, 12 * 5, "another model: every face against every person again");
        // another bar scores nobody again (it only decides which kept score is suggested), and still gives what scoring
        // everyone again gives
        let strict = Settings { threshold: 0.9, ..other };
        let read_off = scorer.update(strict, &w.people(), &w.faces(), &AtomicBool::new(false), &|_, _| {}).expect("not cancelled");
        same(&read_off, &w.reference(strict), 11, 1);
        assert_eq!(scorer.last_scored, 0);
    }

    #[test]
    fn a_run_reports_the_stacking_too_and_never_goes_back() {
        let mut rng = Rng(5);
        let mut w = World::default();
        let ann = rng.unit(16);
        w.named.push(Named { name: "Ann".into(), id: 1, embedding: ann.clone() });
        // (more faces than are looked at in one go)
        for id in 2..602 {
            let embedding = if id % 2 == 0 { ann.clone() } else { rng.unit(16) };
            w.loose.push(Loose { id, rect: 0, embedding, rejected: Vec::new() });
        }
        let input = everything(settings(), w.people(), w.faces());
        let told = std::sync::Mutex::new(Vec::new());
        let note = |done: usize, all: usize| told.lock().unwrap().push((done, all));
        arrange(&mut State::default(), &input, &AtomicBool::new(false), &note).expect("not cancelled");
        let told = told.into_inner().unwrap();
        assert!(told.windows(2).all(|w| w[0].0 <= w[1].0), "{told:?}");
        assert!(told.iter().any(|(done, all)| done * 2 > *all && done < all), "the stacking is told while it goes on: {told:?}");
        assert_eq!(told.last(), Some(&(600, 600)));
    }

    #[test]
    fn two_faces_with_one_box_are_each_scored_for_themselves() {
        let mut ann = vec![0.0f32; 8];
        ann[0] = 1.0;
        let mut bob = vec![0.0f32; 8];
        bob[1] = 1.0;
        let (ann, bob): (Arc<[f32]>, Arc<[f32]>) = (ann.into(), bob.into());
        let mut a = Person::new("ann".into(), "Ann".into());
        a.add("Ann", (1, [0; 4], 0), ann.clone());
        let mut b = Person::new("bob".into(), "Bob".into());
        b.add("Bob", (2, [0; 4], 0), bob);
        let people = vec![a, b];
        // one photo, one box, two regions: the second has rejected Ann
        let faces = vec![Face::new(9, [1, 2, 3, 4], 0, ann.clone(), &[]), Face::new(9, [1, 2, 3, 4], 1, ann, &["Ann".to_string()])];
        assert_ne!(faces[0].key(), faces[1].key());
        let input = everything(settings(), people, faces);
        let mut state = State::default();
        let quiet = AtomicBool::new(false);
        let out = arrange(&mut state, &input, &quiet, &|_, _| {}).expect("not cancelled");
        assert_eq!(out.suggestions.get(&input.faces[0].key()).map(|s| s.1.as_str()), Some("Ann"));
        assert!(!out.suggestions.contains_key(&input.faces[1].key()), "the one that rejected Ann is not suggested her");
        let jobs = Jobs { last: Some(Last { sig: 0, suggestions: out.suggestions.clone(), ..Last::default() }), ..Jobs::default() };
        let listed: Vec<Listed> = input
            .faces
            .iter()
            .enumerate()
            .map(|(i, f)| Listed { photo: f.photo, index: i, rect: f.rect, ord: f.ord, stamp: Some(f.stamp), quality: None })
            .collect();
        let a = jobs.arrange(&listed, usize::MAX, false);
        assert_eq!(a.order, vec![Item::Face(0), Item::Face(1)]);
        assert_eq!(a.suggestions.get(&(9, 0)).map(|s| s.0.as_str()), Some("Ann"));
        assert!(!a.suggestions.contains_key(&(9, 1)));
        // and neither is scored again on the next run
        arrange(&mut state, &input, &quiet, &|_, _| {}).expect("not cancelled");
        assert_eq!(state.scorer.last_scored, 0);
    }

    #[test]
    fn many_people_tied_do_not_make_what_is_kept_grow() {
        let mut rng = Rng(3);
        let same = rng.unit(8);
        let mut w = World::default();
        for i in 0..40 {
            w.next += 1;
            let id = w.next;
            w.named.push(Named { name: format!("p{i}"), id, embedding: same.clone() });
        }
        for _ in 0..5 {
            w.next += 1;
            let id = w.next;
            w.loose.push(Loose { id, rect: 0, embedding: same.clone(), rejected: Vec::new() });
        }
        w.next += 1;
        let id = w.next;
        w.loose.push(Loose { id, rect: 0, embedding: rng.unit(8), rejected: Vec::new() });
        let mut scorer = Scorer::default();
        same_as(&run(&mut scorer, &w), &w);
        assert!(scorer.entries.values().all(|e| e.top.len() <= TIE_CAP), "at most {TIE_CAP} people are kept for a face");
        // the faces whose entry was cut are scored again, in full, and the answer is the same
        same_as(&run(&mut scorer, &w), &w);
        assert!(scorer.last_scored >= 5 * 40, "{}", scorer.last_scored);
    }

    fn same_as(got: &[Option<(String, f32)>], w: &World) {
        same(got, &w.reference(settings()), 3, 0);
    }

    #[test]
    fn the_chain_puts_look_alikes_together_and_stops_when_cancelled() {
        let a: Arc<[f32]> = Arc::from(vec![1.0, 0.0]);
        let b: Arc<[f32]> = Arc::from(vec![0.0, 1.0]);
        let a2: Arc<[f32]> = Arc::from(vec![0.99, 0.1]);
        let order = nearest_chain(&[&a[..], &b[..], &a2[..]], &AtomicBool::new(false)).expect("not cancelled");
        assert_eq!(order, vec![0, 2, 1]);
        assert!(nearest_chain(&[&a[..], &b[..], &a2[..]], &AtomicBool::new(true)).is_none());
        assert_eq!(nearest_chain(&[], &AtomicBool::new(false)), Some(Vec::new()));
    }
}
