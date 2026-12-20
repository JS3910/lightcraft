//! Budgeted More matching. Confirmations extend the gallery without repeating old comparisons.
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use lightcraft_faces::matching::cosine;
use lightcraft_geom::Rect;
use rayon::prelude::*;

pub(crate) type Key = (u64, usize);

pub(crate) struct Face {
    pub key: Key,
    pub rect: Rect,
    pub view: Rect,
    pub embedding: Arc<[f32]>,
}

/// Keep spare matches so removing even a best example can promote the next one immediately.
/// `omitted_max` bounds discarded scores; it prevents stale low spares from being trusted
/// after several removals and additions have exhausted the original shortlist.
#[derive(Default)]
struct BestTwo {
    matches: Vec<(Key, f32)>,
    omitted_max: Option<f32>,
}

impl BestTwo {
    fn add(&mut self, key: Key, score: f32) {
        const KEEP: usize = 8;
        let index = self.matches.partition_point(|(_, other)| *other >= score);
        if index < KEEP {
            if self.matches.len() == KEEP
                && let Some((_, discarded)) = self.matches.pop()
            {
                self.omitted_max = Some(self.omitted_max.map_or(discarded, |old| old.max(discarded)));
            }
            self.matches.insert(index, (key, score));
        } else {
            self.omitted_max = Some(self.omitted_max.map_or(score, |old| old.max(score)));
        }
    }

    fn mean(&self) -> Option<f32> {
        let first = self.matches.first()?.1;
        Some(self.matches.get(1).map_or(first, |(_, second)| (first + second) / 2.0))
    }

    fn remove(&mut self, removed: &HashSet<Key>) -> bool {
        self.matches.retain(|(key, _)| !removed.contains(key));
        self.omitted_max.is_none_or(|bound| self.matches.get(1).is_some_and(|(_, second)| *second >= bound))
    }
}

struct Candidate {
    face: Face,
    best: BestTwo,
    compared: usize,
}

impl Candidate {
    fn compare(&mut self, example: &Face) {
        if let Some(score) = cosine(&self.face.embedding, &example.embedding) {
            self.best.add(example.key, score);
        }
        self.compared += 1;
    }
}

/// What [`Suggestions::take_up`] found.
struct TakenUp {
    /// The candidates in scope that are the same faces as before.
    unchanged: HashSet<Key>,
    /// How many candidates, in scope or not, are the same faces as before.
    kept: usize,
    /// A face kept aside came into scope with what was compared for it.
    entered: bool,
}

pub(crate) struct Suggestions {
    pub name: String,
    pub tag: String,
    pub index_edits: u64,
    pub stamp: Option<(u64, u64)>,
    /// The photos the candidates were taken from (a hash of them; none: the whole library).
    pub scope: Option<u64>,
    /// Those photos (none: the whole library). A candidate in another photo is kept aside, with what it was compared with,
    /// and is neither compared nor listed until a refresh finds it in scope again.
    pub in_scope: Option<HashSet<u64>>,
    gallery: Vec<Face>,
    /// The candidates in scope, in key order: those compared and listed.
    candidates: Vec<Candidate>,
    /// The candidates out of scope, kept as they were left; a refresh keeps them up to date with the gallery as it does
    /// the others (a face it lost is taken out of their closest faces), so that a later view of other photos, the whole
    /// library included, takes up what was compared for them.
    parked: HashMap<Key, Candidate>,
    next: usize,
    // Best fully scored candidates so far, published between work slices.
    published: Vec<(Key, f32)>,
    published_next: usize,
    deferred: bool,
    /// The scores published before the last change to the gallery, of the faces that are still candidates (the same faces)
    /// and have not been scored again yet: see [`Suggestions::rescoring`].
    stale: HashMap<Key, f32>,
    /// Something changed since the job was last written to its file ([`Suggestions::encode`]) or read from it.
    pub dirty: bool,
}

impl Suggestions {
    pub fn new(name: String, tag: String) -> Self {
        Self {
            name,
            tag,
            index_edits: 0,
            stamp: None,
            scope: None,
            in_scope: None,
            gallery: Vec::new(),
            candidates: Vec::new(),
            parked: HashMap::new(),
            next: 0,
            published: Vec::new(),
            published_next: 0,
            deferred: false,
            stale: HashMap::new(),
            dirty: false,
        }
    }

    /// Removing an example only invalidates candidates whose shortlist no longer proves their best two.
    /// Keep the order of surviving examples so in-progress candidates can resume their cursor.
    pub fn refresh(&mut self, gallery: Vec<Face>, candidates: Vec<Face>, stamp: (u64, u64)) {
        self.refresh_with(gallery, candidates, stamp, false);
    }

    /// New scan results wait for the current cohort to finish. Removals and replacements
    /// still invalidate current faces immediately; incoming work cannot starve publication.
    pub fn refresh_incremental(&mut self, gallery: Vec<Face>, candidates: Vec<Face>, stamp: (u64, u64)) {
        self.refresh_with(gallery, candidates, stamp, true);
    }

    pub fn refresh_needed(&mut self, stamp: (u64, u64), synchronous: bool) -> bool {
        if !synchronous && !self.complete() && self.stamp.is_some_and(|old| old.0 == stamp.0 && old.1 != stamp.1) {
            self.deferred = true;
            return false;
        }
        self.stamp != Some(stamp) || (self.deferred && (self.complete() || synchronous))
    }

    fn refresh_with(&mut self, gallery: Vec<Face>, candidates: Vec<Face>, stamp: (u64, u64), incremental: bool) {
        let freeze_additions = incremental && self.stamp.is_some() && !self.complete();
        self.deferred = false;
        let mut examples: HashMap<_, _> = gallery.into_iter().map(|face| (face.key, face)).collect();
        let mut removed = HashSet::new();
        let mut retained_prefix = Vec::with_capacity(self.gallery.len().saturating_add(1));
        retained_prefix.push(0usize);
        let mut retained = Vec::with_capacity(self.gallery.len());
        for old in std::mem::take(&mut self.gallery) {
            if examples.get(&old.key).is_some_and(|new| same_face(&old, new)) {
                if let Some(new) = examples.remove(&old.key) {
                    retained.push(new);
                }
            } else {
                removed.insert(old.key);
            }
            retained_prefix.push(retained.len());
        }
        self.gallery = retained;
        let added = !examples.is_empty() && !freeze_additions;
        // What was listed stays listable as being rescored until each face has its new score (a caller that keeps tiles in
        // place must not read a face missing from a partial ranking as gone)
        for (key, score) in &self.published {
            self.stale.insert(*key, *score);
        }
        if !removed.is_empty() || added {
            // Published scores may predate a partially processed gallery extension.
            self.published.clear();
        }
        let mut added: Vec<_> = examples.into_values().collect();
        if freeze_additions && !added.is_empty() {
            self.deferred = true;
            added.clear();
        }
        added.sort_by_key(|face| face.key);
        self.gallery.extend(added);
        // (a face the gallery gains is compared, which marks the job as changed; one it loses or a change of candidates does here)
        let before = self.candidates.len() + self.parked.len();
        let taken = self.take_up(candidates, &removed, &retained_prefix, freeze_additions);
        // A published tile must still be unnamed and represent the same face content.
        self.published.retain(|(key, _)| {
            self.candidates
                .binary_search_by_key(key, |candidate| candidate.face.key)
                .ok()
                .and_then(|i| self.candidates.get(i))
                .is_some_and(|c| c.compared > 0)
        });
        self.stale.retain(|key, _| taken.unchanged.contains(key));
        let after = self.candidates.len() + self.parked.len();
        self.dirty |= !removed.is_empty() || before != after || taken.kept != after;
        self.next = self.candidates.iter().position(|candidate| candidate.compared < self.gallery.len()).unwrap_or(self.candidates.len());
        self.stamp = Some(stamp);
        self.published_next = 0;
        // faces kept aside that come into scope needing nothing more are listed at once, not after the pass: a view of photos
        // compared before is complete as it opens
        if taken.entered {
            self.publish_progress();
        }
    }

    /// The faces that may be the person now (`candidates`, the whole library's), each with what was compared for it when it
    /// is the same face as before (less the gallery faces `removed`, its count of faces compared moved to `retained_prefix`),
    /// split into those in scope and those kept aside.
    fn take_up(&mut self, candidates: Vec<Face>, removed: &HashSet<Key>, retained_prefix: &[usize], freeze_additions: bool) -> TakenUp {
        let mut previous: HashMap<Key, (Candidate, bool)> =
            std::mem::take(&mut self.candidates).into_iter().map(|c| (c.face.key, (c, false))).collect();
        previous.extend(std::mem::take(&mut self.parked).into_iter().map(|(key, c)| (key, (c, true))));
        let mut taken = TakenUp { unchanged: HashSet::new(), kept: 0, entered: false };
        let mut active = Vec::with_capacity(candidates.len());
        for face in candidates {
            let here = self.in_scope.as_ref().is_none_or(|photos| photos.contains(&face.key.0));
            if here && freeze_additions && !previous.contains_key(&face.key) {
                self.deferred = true;
                continue;
            }
            let old = previous.remove(&face.key).filter(|(old, _)| same_face(&old.face, &face));
            if let Some((_, was_parked)) = &old {
                taken.kept += 1;
                taken.entered |= here && *was_parked;
                if here {
                    // (the faces that are still candidates in scope and the same faces: a stale score of anything else says nothing of it)
                    taken.unchanged.insert(face.key);
                }
            }
            let old = old.and_then(|(mut old, _)| old.best.remove(removed).then_some(old));
            let candidate = match old {
                Some(old) => Candidate { face, compared: retained_prefix.get(old.compared).copied().unwrap_or(0), ..old },
                None => Candidate { face, best: BestTwo::default(), compared: 0 },
            };
            if here {
                active.push(candidate);
            } else {
                self.parked.insert(candidate.face.key, candidate);
            }
        }
        active.sort_by_key(|candidate| candidate.face.key);
        self.candidates = active;
        taken
    }

    /// A cursor can yield between individual examples, even when a person has thousands of faces.
    pub fn step(&mut self, budget: Option<Duration>) {
        // Synchronous command clients can use every core to finish the remaining comparisons.
        let Some(budget) = budget else {
            self.dirty |= !self.complete();
            self.candidates.par_iter_mut().for_each(|candidate| {
                for example in self.gallery.iter().skip(candidate.compared) {
                    candidate.compare(example);
                }
            });
            self.next = self.candidates.len();
            self.publish_progress();
            return;
        };
        let start = Instant::now();
        while !self.complete() {
            if start.elapsed() >= budget {
                break;
            }
            self.compare_batch(512);
        }
        self.publish_progress();
    }

    /// The background thread's slice ([`crate::more_worker`]): batches until the pass is complete or `enough` says to stop.
    /// The batches are larger than [`Suggestions::step`]'s, as nobody waits for the clock between them (each costs the threads
    /// a wait for the slowest of them), yet still about a millisecond, so a caller that wants the job is let in soon.
    pub fn work(&mut self, enough: impl Fn() -> bool) {
        while !self.complete() && !enough() {
            self.compare_batch(32_768);
        }
        self.publish_progress();
    }

    /// One batch on every core, small enough that the clock is looked at again soon: at most `pairs` comparisons
    /// a thread, so a gallery of thousands is still left part-way through.
    fn compare_batch(&mut self, pairs: usize) {
        let pairs = pairs.max(1);
        self.dirty = true;
        let width = (pairs / self.gallery.len().max(1)).max(1) * rayon::current_num_threads();
        let end = self.next.saturating_add(width).min(self.candidates.len());
        let gallery = &self.gallery;
        let Some(batch) = self.candidates.get_mut(self.next..end) else { return };
        batch.par_iter_mut().for_each(|candidate| {
            for example in gallery.iter().skip(candidate.compared).take(pairs) {
                candidate.compare(example);
            }
        });
        while self.candidates.get(self.next).is_some_and(|c| c.compared >= self.gallery.len()) {
            self.next += 1;
        }
    }

    #[cfg(test)]
    fn compare_next(&mut self) {
        let Some(candidate) = self.candidates.get_mut(self.next) else { return };
        if let Some(example) = self.gallery.get(candidate.compared) {
            candidate.compare(example);
        } else {
            self.next += 1;
        }
    }

    fn publish_progress(&mut self) {
        if self.next == self.published_next {
            return;
        }
        let mut scores: HashMap<_, _> = self.published.drain(..).collect();
        for candidate in self.candidates.get(self.published_next..self.next).unwrap_or_default() {
            // (scored again: its old score is no longer what it is listed by, whether it is listed or not)
            self.stale.remove(&candidate.face.key);
            if let Some(score) = candidate.best.mean() {
                scores.insert(candidate.face.key, score);
            }
        }
        if self.complete() {
            self.stale.clear();
        }
        self.published = scores.into_iter().collect();
        let order = |a: &(Key, f32), b: &(Key, f32)| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0));
        // faces.person accepts at most 1000 suggestions, including for synchronous callers.
        if self.published.len() > 1000 {
            self.published.select_nth_unstable_by(1000, order);
            self.published.truncate(1000);
        }
        self.published.sort_by(order);
        self.published_next = self.next;
    }

    pub fn complete(&self) -> bool {
        self.next == self.candidates.len()
    }

    pub fn current_complete(&self) -> bool {
        self.complete() && !self.deferred
    }

    pub fn progress(&self) -> (usize, usize) {
        (self.next, self.candidates.len())
    }

    pub fn results(&self, threshold: f32, limit: usize) -> Vec<(&Face, f32)> {
        self.published
            .iter()
            .filter(|(_, score)| *score >= threshold)
            .take(limit)
            .filter_map(|(key, score)| {
                let index = self.candidates.binary_search_by_key(key, |candidate| candidate.face.key).ok()?;
                Some((&self.candidates.get(index)?.face, *score))
            })
            .collect()
    }

    /// The faces listed before the last change to the gallery that are still candidates and not scored again yet, with the
    /// score they had then, best first (at most `limit`, those at or over `threshold`): [`Suggestions::results`] leaves them out
    /// until their new score is known, but they have not gone. Empty once the pass is complete.
    pub fn rescoring(&self, threshold: f32, limit: usize) -> Vec<(&Face, f32)> {
        let listed: HashSet<Key> = self.published.iter().map(|(key, _)| *key).collect();
        let mut stale: Vec<(Key, f32)> =
            self.stale.iter().filter(|(key, score)| **score >= threshold && !listed.contains(*key)).map(|(key, score)| (*key, *score)).collect();
        stale.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
        stale
            .into_iter()
            .take(limit)
            .filter_map(|(key, score)| {
                let index = self.candidates.binary_search_by_key(&key, |candidate| candidate.face.key).ok()?;
                Some((&self.candidates.get(index)?.face, score))
            })
            .collect()
    }
}

fn same_face(a: &Face, b: &Face) -> bool {
    a.rect == b.rect && Arc::ptr_eq(&a.embedding, &b.embedding)
}

/// What a person's job is written as ([`Suggestions::encode`]): `"LCFM"`, the version, then (little-endian) the model tag and
/// the person's key (each a `u16` length and the bytes), the gallery (`u32` count, then per face its photo `u64`, region
/// `u32` and embedding hash `u64`, in the job's order) and the candidates (`u32` count, then per face its photo, region and
/// hash, how many of the gallery's faces it was compared with `u32`, the best score left out `f32` (NaN: none), and its
/// closest gallery faces, a `u8` count of at most two and each one's place in the gallery `u32` and score `f32`), and last a
/// `u64` hash of everything before it ([`bytes_hash`]), so that a damaged file is refused rather than read as other scores.
const MAGIC: &[u8; 4] = b"LCFM";
const VERSION: u8 = 1;
/// The closest gallery faces kept of each candidate in the file: the two its score is the mean of. The spares
/// [`BestTwo`] keeps in memory are folded into the best score left out, so a candidate whose best face is taken away after
/// a load is compared again rather than ranked by a spare it no longer has.
const KEPT_IN_FILE: usize = 2;

/// A face's embedding, hashed (FNV-1a a number at a time, over its bits): a face written to a file is the same face when it is
/// read back only if its embedding hashes the same (its photo may have been replaced since).
fn embedding_hash(embedding: &[f32]) -> u64 {
    embedding.iter().fold(0xcbf2_9ce4_8422_2325, |h, v| (h ^ u64::from(v.to_bits())).wrapping_mul(0x0000_0100_0000_01b3))
}

/// A file's bytes, hashed eight at a time (FNV-1a over `u64` words, the last word padded with zeros, then the length):
/// any byte changed, or the file cut short, changes it.
fn bytes_hash(bytes: &[u8]) -> u64 {
    let (words, tail) = bytes.as_chunks::<8>();
    let mut last = [0u8; 8];
    for (to, from) in last.iter_mut().zip(tail) {
        *to = *from;
    }
    let mix = |h: u64, w: u64| (h ^ w).wrapping_mul(0x0000_0100_0000_01b3);
    let h = words.iter().map(|w| u64::from_le_bytes(*w)).fold(0xcbf2_9ce4_8422_2325, mix);
    mix(mix(h, u64::from_le_bytes(last)), bytes.len() as u64)
}

/// Little-endian reading of a file's bytes that never panics: `None` once they run out.
struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (head, rest) = self.0.split_first_chunk::<N>()?;
        self.0 = rest;
        Some(*head)
    }
    fn u8(&mut self) -> Option<u8> {
        self.take::<1>().map(|b| b[0])
    }
    fn u32(&mut self) -> Option<u32> {
        self.take().map(u32::from_le_bytes)
    }
    fn u64(&mut self) -> Option<u64> {
        self.take().map(u64::from_le_bytes)
    }
    fn f32(&mut self) -> Option<f32> {
        self.take().map(f32::from_le_bytes)
    }
    fn text(&mut self) -> Option<&str> {
        let len = usize::from(u16::from_le_bytes(self.take()?));
        let (text, rest) = (self.0.get(..len)?, self.0.get(len..)?);
        self.0 = rest;
        std::str::from_utf8(text).ok()
    }
    fn face(&mut self) -> Option<(Key, u64)> {
        let photo = self.u64()?;
        let index = usize::try_from(self.u32()?).ok()?;
        Some(((photo, index), self.u64()?))
    }
}

/// One candidate as the file has it.
struct Stored {
    key: Key,
    hash: u64,
    compared: usize,
    omitted: Option<f32>,
    best: [(usize, f32); KEPT_IN_FILE],
    kept: usize,
}

impl Stored {
    fn read(r: &mut Reader) -> Option<Stored> {
        let (key, hash) = r.face()?;
        let compared = usize::try_from(r.u32()?).ok()?;
        let omitted = Some(r.f32()?).filter(|v| !v.is_nan());
        let kept = usize::from(r.u8()?);
        let mut best = [(0, 0.0); KEPT_IN_FILE];
        if kept > KEPT_IN_FILE {
            return None;
        }
        for slot in best.iter_mut().take(kept) {
            *slot = (usize::try_from(r.u32()?).ok()?, r.f32()?);
        }
        Some(Stored { key, hash, compared, omitted, best, kept })
    }

    /// The candidate it is of `face` (the face it was written of), against `gallery` as read: `None` when what it says does
    /// not fit that gallery (a damaged file), so the face is compared afresh.
    fn candidate(self, face: &Face, gallery: &[Face]) -> Option<Candidate> {
        if self.compared > gallery.len() || self.omitted.is_some_and(|v| !v.is_finite()) {
            return None;
        }
        let mut best = BestTwo { matches: Vec::with_capacity(self.kept), omitted_max: self.omitted };
        for (at, score) in self.best.into_iter().take(self.kept) {
            // (a closest face is one of those it was compared with, and they are kept best first)
            if at >= self.compared || !score.is_finite() || best.matches.last().is_some_and(|(_, s)| *s < score) {
                return None;
            }
            best.matches.push((gallery.get(at)?.key, score));
        }
        let face = Face { key: face.key, rect: face.rect, view: face.view, embedding: face.embedding.clone() };
        Some(Candidate { face, best, compared: self.compared })
    }
}

impl Suggestions {
    /// The job as bytes, to be written to its file and read back by [`Suggestions::decode`] in a later session. Everything
    /// it has compared is kept, finished or not; what it has published is not (it is worked out again from the candidates).
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(64 + self.gallery.len() * 20 + self.candidates.len() * 45);
        out.extend_from_slice(MAGIC);
        out.push(VERSION);
        for text in [&self.tag, &self.name] {
            let text = text.as_bytes().get(..usize::from(u16::MAX)).unwrap_or(text.as_bytes());
            out.extend_from_slice(&(text.len() as u16).to_le_bytes());
            out.extend_from_slice(text);
        }
        let face = |out: &mut Vec<u8>, f: &Face, hash: u64| {
            out.extend_from_slice(&f.key.0.to_le_bytes());
            out.extend_from_slice(&u32::try_from(f.key.1).unwrap_or(u32::MAX).to_le_bytes());
            out.extend_from_slice(&hash.to_le_bytes());
        };
        out.extend_from_slice(&u32::try_from(self.gallery.len()).unwrap_or(u32::MAX).to_le_bytes());
        let mut place = HashMap::with_capacity(self.gallery.len());
        for (at, f) in self.gallery.iter().enumerate() {
            face(&mut out, f, embedding_hash(&f.embedding));
            place.insert(f.key, at);
        }
        // (the candidates kept aside too: the file is what was compared, whatever the view)
        let all: Vec<&Candidate> = self.candidates.iter().chain(self.parked.values()).collect();
        out.extend_from_slice(&u32::try_from(all.len()).unwrap_or(u32::MAX).to_le_bytes());
        let hashes: Vec<u64> = all.par_iter().map(|c| embedding_hash(&c.face.embedding)).collect();
        for (c, hash) in all.into_iter().zip(hashes) {
            face(&mut out, &c.face, hash);
            // a closest face the gallery no longer has cannot be written: the candidate is written as not compared yet
            let mut best = [(0u32, 0f32); KEPT_IN_FILE];
            let (mut kept, mut lost) = (0, false);
            for ((key, score), slot) in c.best.matches.iter().zip(best.iter_mut()) {
                match place.get(key).and_then(|at| u32::try_from(*at).ok()) {
                    Some(at) => {
                        *slot = (at, *score);
                        kept += 1;
                    }
                    None => lost = true,
                }
            }
            let (compared, kept) = if lost { (0, 0) } else { (c.compared, kept) };
            let spares = c.best.matches.iter().skip(KEPT_IN_FILE).map(|(_, s)| *s);
            let omitted = c.best.omitted_max.into_iter().chain(spares).reduce(f32::max).filter(|_| compared > 0);
            out.extend_from_slice(&u32::try_from(compared).unwrap_or(0).to_le_bytes());
            out.extend_from_slice(&omitted.unwrap_or(f32::NAN).to_le_bytes());
            out.push(kept as u8);
            for (at, score) in best.into_iter().take(kept) {
                out.extend_from_slice(&at.to_le_bytes());
                out.extend_from_slice(&score.to_le_bytes());
            }
        }
        let check = bytes_hash(&out);
        out.extend_from_slice(&check.to_le_bytes());
        out
    }

    /// The job [`Suggestions::encode`] wrote for `name` with model `tag`, fitted to the person's faces now (`gallery`) and the
    /// faces they may be (`candidates`): a face is the one written only when it is at the same photo and region and its
    /// embedding hashes the same. The faces the gallery had then and has no longer are taken out by the next
    /// [`Suggestions::refresh`], with what they did to each candidate's score, and the faces it has gained since are compared
    /// then; a candidate not written is compared from the start. `None` for a file of another person, model or version, or one
    /// that is damaged. The job comes back without a stamp and with every candidate in scope: the caller sets its scope and
    /// refreshes it with the same faces before using it.
    pub fn decode(bytes: &[u8], name: &str, tag: &str, gallery: &[Face], candidates: &[Face]) -> Option<Suggestions> {
        let (bytes, check) = bytes.split_last_chunk::<8>()?;
        if bytes_hash(bytes) != u64::from_le_bytes(*check) {
            return None;
        }
        let mut r = Reader(bytes.strip_prefix(MAGIC.as_slice())?);
        if r.u8()? != VERSION || r.text()? != tag || r.text()? != name {
            return None;
        }
        let now: HashMap<Key, &Face> = gallery.iter().map(|f| (f.key, f)).collect();
        let count = usize::try_from(r.u32()?).ok()?;
        let mut then = Vec::with_capacity(count.min(r.0.len() / 20));
        let mut seen = HashSet::with_capacity(then.capacity());
        for _ in 0..count {
            let (key, hash) = r.face()?;
            // (a face twice in the gallery: a damaged file, which the refresh would read as a face taken away)
            if !seen.insert(key) {
                return None;
            }
            then.push(match now.get(&key).filter(|f| embedding_hash(&f.embedding) == hash) {
                Some(f) => Face { key, rect: f.rect, view: f.view, embedding: f.embedding.clone() },
                // (a face the gallery had then and not now: never the same as any face, so the refresh takes it out)
                None => Face { key, rect: Rect { x0: f64::NAN, y0: 0.0, x1: 0.0, y1: 0.0 }, view: Rect::default(), embedding: Arc::from([]) },
            });
        }
        let now: HashMap<Key, (&Face, u64)> = candidates.par_iter().map(|f| (f.key, (f, embedding_hash(&f.embedding)))).collect();
        let count = usize::try_from(r.u32()?).ok()?;
        let mut kept = Vec::with_capacity(count.min(r.0.len() / 25));
        for _ in 0..count {
            let stored = Stored::read(&mut r)?;
            if let Some((face, _)) = now.get(&stored.key).filter(|(_, hash)| *hash == stored.hash)
                && let Some(candidate) = stored.candidate(face, &then)
            {
                kept.push(candidate);
            }
        }
        if !r.0.is_empty() {
            return None;
        }
        kept.sort_by_key(|c| c.face.key);
        kept.dedup_by_key(|c| c.face.key);
        let mut job = Suggestions::new(name.to_string(), tag.to_string());
        job.gallery = then;
        job.candidates = kept;
        job.next = job.candidates.iter().position(|c| c.compared < job.gallery.len()).unwrap_or(job.candidates.len());
        job.publish_progress();
        Some(job)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn face(id: u64, embedding: Arc<[f32]>) -> Face {
        Face { key: (id, 0), rect: Rect { x0: 0.1, y0: 0.1, x1: 0.5, y1: 0.5 }, view: Rect { x0: 0.0, y0: 0.0, x1: 1.0, y1: 1.0 }, embedding }
    }

    /// Naming, un-naming and scanning in any order, finished in slices or at once, give what scoring from scratch gives.
    #[test]
    fn kept_matches_score_as_from_scratch_after_any_changes() {
        let mut state = 0x9E37_79B9_7F4A_7C15u64;
        let mut rng = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 20) as usize
        };
        let embeddings: Vec<Arc<[f32]>> = (0..80).map(|_| (0..8).map(|_| (rng() % 2001) as f32 / 1000.0 - 1.0).collect::<Vec<_>>().into()).collect();
        let mut named: Vec<bool> = (0..embeddings.len()).map(|i| i < 12).collect();
        let mut job = Suggestions::new("person".into(), "model".into());
        for step in 0..60u64 {
            for _ in 0..1 + rng() % 3 {
                let at = rng() % named.len();
                named[at] = !named[at];
            }
            let pick = |want: bool| {
                embeddings.iter().zip(&named).enumerate().filter(|(_, (_, n))| **n == want).map(|(i, (e, _))| face(i as u64, e.clone())).collect()
            };
            job.refresh(pick(true), pick(false), (step, 0));
            if step % 2 == 0 {
                while !job.complete() {
                    job.step(Some(Duration::from_millis(1)));
                }
            } else {
                job.step(None);
            }
            let gallery: Vec<&[f32]> = embeddings.iter().zip(&named).filter(|(_, n)| **n).map(|(e, _)| &e[..]).collect();
            for (found, score) in job.results(f32::MIN, 1000) {
                let want = lightcraft_faces::matching::person_score(&found.embedding, &gallery, lightcraft_faces::matching::TOP_FACES);
                assert!(want.is_some_and(|w| (w - score).abs() < 1e-5), "step {step}: face {:?} {score} {want:?}", found.key);
            }
            let unnamed = named.iter().filter(|n| !**n).count();
            assert_eq!(job.results(f32::MIN, 1000).len(), if gallery.is_empty() { 0 } else { unnamed }, "step {step}");
        }
    }

    /// Every face's score in `job` is what scoring it from scratch against `gallery` gives, and every candidate is listed.
    fn scores_as_from_scratch(job: &Suggestions, gallery: &[&[f32]], candidates: usize, what: &str) {
        for (found, score) in job.results(f32::MIN, 1000) {
            let want = lightcraft_faces::matching::person_score(&found.embedding, gallery, lightcraft_faces::matching::TOP_FACES);
            assert!(want.is_some_and(|w| (w - score).abs() < 1e-5), "{what}: face {:?} {score} {want:?}", found.key);
        }
        assert_eq!(job.results(f32::MIN, 1000).len(), if gallery.is_empty() { 0 } else { candidates }, "{what}");
    }

    /// A job written to its file part-way or complete, and read back in a later session after faces were named, unnamed and
    /// embedded again (a replaced photo) meanwhile, scores as scoring from scratch would.
    #[test]
    fn a_job_read_back_from_its_file_scores_as_from_scratch_after_any_changes() {
        let mut state = 0x2545_F491_4F6C_DD1Du64;
        let mut rng = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 20) as usize
        };
        let random =
            |rng: &mut dyn FnMut() -> usize| -> Arc<[f32]> { (0..8).map(|_| (rng() % 2001) as f32 / 1000.0 - 1.0).collect::<Vec<_>>().into() };
        let mut embeddings: Vec<Arc<[f32]>> = (0..60).map(|_| random(&mut rng)).collect();
        let mut named: Vec<bool> = (0..embeddings.len()).map(|i| i < 10).collect();
        let pick = |embeddings: &[Arc<[f32]>], named: &[bool], want: bool| -> Vec<Face> {
            embeddings.iter().zip(named).enumerate().filter(|(_, (_, n))| **n == want).map(|(i, (e, _))| face(i as u64, e.clone())).collect()
        };
        let mut job = Suggestions::new("ann".into(), "model@1".into());
        job.refresh(pick(&embeddings, &named, true), pick(&embeddings, &named, false), (0, 0));
        for step in 1..40u64 {
            // part-way or complete, it is written
            for _ in 0..rng() % 300 {
                job.compare_next();
            }
            let bytes = job.encode();
            // meanwhile: faces named and unnamed, and a photo replaced
            for _ in 0..rng() % 3 {
                let at = rng() % named.len();
                named[at] = !named[at];
            }
            if step % 3 == 0 {
                let at = rng() % embeddings.len();
                embeddings[at] = random(&mut rng);
            }
            let (gallery, candidates) = (pick(&embeddings, &named, true), pick(&embeddings, &named, false));
            job = Suggestions::decode(&bytes, "ann", "model@1", &gallery, &candidates).unwrap_or_else(|| panic!("step {step}: read back"));
            assert!(!job.dirty, "what was read back is what the file holds");
            let unnamed = candidates.len();
            job.refresh(gallery, candidates, (step, 0));
            job.step(None);
            let gallery: Vec<&[f32]> = embeddings.iter().zip(&named).filter(|(_, n)| **n).map(|(e, _)| &e[..]).collect();
            scores_as_from_scratch(&job, &gallery, unnamed, &format!("step {step}"));
        }
        let bytes = job.encode();
        let (gallery, candidates) = (pick(&embeddings, &named, true), pick(&embeddings, &named, false));
        assert!(Suggestions::decode(&bytes, "bob", "model@1", &gallery, &candidates).is_none(), "another person's file");
        assert!(Suggestions::decode(&bytes, "ann", "model@2", &gallery, &candidates).is_none(), "another model's file");
    }

    /// What was compared in one view is kept for the others: a view of other photos, or of overlapping ones, compares only the
    /// faces never compared (and, for the faces kept aside meanwhile, only the faces the person gained since); the whole
    /// library, once compared, needs nothing more in any view, also after being written to its file and read back.
    #[test]
    fn what_one_view_compared_is_kept_for_every_other_view() {
        let looks: Vec<Arc<[f32]>> = (0..40)
            .map(|i| {
                let t = i as f32 * 0.17;
                Arc::from([t.cos(), t.sin(), (t * 3.0).sin() * 0.5])
            })
            .collect();
        let mut named = 4;
        let gallery = |named: usize| looks.iter().take(named).enumerate().map(|(i, e)| face(i as u64, e.clone())).collect::<Vec<_>>();
        let candidates = |named: usize| looks.iter().enumerate().skip(named).map(|(i, e)| face(i as u64, e.clone())).collect::<Vec<_>>();
        // (photos 4..16, 12..28 and 28..40: the first two overlap, the third is apart)
        let view = |from: u64, to: u64| Some((from..to).collect::<HashSet<u64>>());
        let waiting = |job: &Suggestions| job.candidates.iter().filter(|c| c.compared < job.gallery.len()).count();
        let mut job = Suggestions::new("ann".into(), "m".into());
        let mut stamp = 0;
        let mut look = |job: &mut Suggestions, named: usize, scope: Option<HashSet<u64>>| {
            stamp += 1;
            job.in_scope = scope;
            job.refresh(gallery(named), candidates(named), (stamp, 0));
            let left = waiting(job);
            job.step(None);
            let refs: Vec<&[f32]> = looks.iter().take(named).map(|e| &e[..]).collect();
            scores_as_from_scratch(job, &refs, job.candidates.len(), &format!("view {stamp}"));
            left
        };
        assert_eq!(look(&mut job, named, view(4, 16)), 12, "the first view compares its faces");
        assert_eq!(look(&mut job, named, view(12, 28)), 12, "an overlapping view compares only the faces the first left");
        assert_eq!(look(&mut job, named, view(4, 16)), 0, "the first view again: nothing");
        // a face of the second view is confirmed while the third view is shown: the faces kept aside need that one face only
        named = 5;
        assert_eq!(look(&mut job, named, view(28, 40)), 12);
        let aside = job.parked.values().filter(|c| c.compared + 1 == job.gallery.len()).count();
        assert_eq!(aside, job.parked.len(), "each face kept aside is one face behind");
        assert_eq!(look(&mut job, named, None), 35 - 12, "the whole library: every face but the third view's, for that one face");
        let bytes = job.encode();
        for scope in [view(20, 30), None] {
            let mut back = Suggestions::decode(&bytes, "ann", "m", &gallery(named), &candidates(named)).unwrap();
            back.in_scope = scope.clone();
            back.refresh(gallery(named), candidates(named), (99, 0));
            assert!(back.complete(), "read back, any view is complete as it opens");
            let refs: Vec<&[f32]> = looks.iter().take(named).map(|e| &e[..]).collect();
            scores_as_from_scratch(&back, &refs, back.candidates.len(), "read back");
        }
    }

    /// A damaged file (cut short, or any byte changed) is refused or read into a job that still scores as from scratch: it
    /// never panics and never leaves a wrong score.
    #[test]
    fn a_damaged_file_is_refused_or_still_scores_right() {
        let looks: Vec<Arc<[f32]>> = (0..12)
            .map(|i| {
                let t = i as f32 * 0.4;
                Arc::from([t.cos(), t.sin(), 0.3])
            })
            .collect();
        let gallery = || looks.iter().take(4).enumerate().map(|(i, e)| face(i as u64, e.clone())).collect::<Vec<_>>();
        let candidates = || looks.iter().enumerate().skip(4).map(|(i, e)| face(i as u64, e.clone())).collect::<Vec<_>>();
        let mut job = Suggestions::new("ann".into(), "m".into());
        job.refresh(gallery(), candidates(), (1, 0));
        job.step(None);
        let bytes = job.encode();
        let refs: Vec<&[f32]> = looks.iter().take(4).map(|e| &e[..]).collect();
        let check = |damaged: &[u8], what: &str| {
            if let Some(mut job) = Suggestions::decode(damaged, "ann", "m", &gallery(), &candidates()) {
                job.refresh(gallery(), candidates(), (2, 0));
                job.step(None);
                scores_as_from_scratch(&job, &refs, 8, what);
            }
        };
        for len in 0..bytes.len() {
            check(&bytes[..len], &format!("cut at {len}"));
        }
        for at in 0..bytes.len() {
            for flip in [0x01, 0x80, 0xff] {
                let mut damaged = bytes.clone();
                damaged[at] ^= flip;
                check(&damaged, &format!("byte {at} ^ {flip:#x}"));
            }
        }
    }

    #[test]
    fn live_scan_cannot_starve_a_cohort_or_hide_completed_suggestions() {
        let embedding: Arc<[f32]> = Arc::from([1.0, 0.0]);
        let gallery = || (0..100).map(|i| face(i, embedding.clone())).collect();
        let candidates = |count| (1000..1000 + count).map(|i| face(i, embedding.clone())).collect();
        let mut job = Suggestions::new("person".into(), "model".into());
        job.refresh_incremental(gallery(), candidates(10), (1, 1));
        let mut first_published = None;
        let mut completed = None;
        let mut count = 10;
        let mut rebuilds = 1;
        for frame in 1..=64 {
            count = 10 + frame * 5;
            if job.refresh_needed((1, frame + 1), false) {
                rebuilds += 1;
                job.refresh_incremental(gallery(), candidates(count), (1, frame + 1));
            }
            for _ in 0..64 {
                job.compare_next();
            }
            // Yield without doing more comparisons, just as the real frame budget does.
            job.step(Some(Duration::ZERO));
            if !job.results(0.5, 1000).is_empty() && first_published.is_none() {
                first_published = Some(frame);
            }
            if job.complete() {
                completed = Some(frame);
                break;
            }
        }
        assert!(first_published.is_some_and(|frame| frame <= 2), "publish fully scored faces before the full ranking finishes");
        assert!(completed.is_some_and(|frame| frame <= 16), "new arrivals must not extend the active cohort indefinitely");
        assert!(!job.current_complete(), "newly indexed faces still need their next pass");
        assert_eq!(rebuilds, 1);
        let stamp = (1, completed.unwrap() + 1);
        assert!(job.refresh_needed(stamp, false), "deferred faces must be picked up even if scanning now stops");
        job.refresh_incremental(gallery(), candidates(count), stamp);
        job.step(None);
        assert!(job.current_complete());
        assert_eq!(job.results(0.5, 1000).len(), count as usize);
        assert!(!job.refresh_needed(stamp, false));
    }

    #[test]
    fn synchronous_query_can_include_deferred_faces_before_the_active_pass_finishes() {
        let embedding: Arc<[f32]> = Arc::from([1.0, 0.0]);
        let mut job = Suggestions::new("person".into(), "model".into());
        job.refresh_incremental(vec![face(1, embedding.clone())], vec![face(10, embedding.clone())], (1, 1));
        job.refresh_incremental(vec![face(1, embedding.clone())], vec![face(10, embedding.clone()), face(11, embedding.clone())], (1, 2));
        assert_eq!(job.progress().1, 1, "the active cohort stays fixed");
        assert!(!job.refresh_needed((1, 2), false));
        assert!(job.refresh_needed((1, 2), true));
        job.refresh(vec![face(1, embedding.clone())], vec![face(10, embedding.clone()), face(11, embedding)], (1, 2));
        job.step(None);
        assert!(job.current_complete());
        assert_eq!(job.results(0.5, 1000).len(), 2);
    }

    #[test]
    fn budgeted_scores_equal_original_matching_and_keep_tie_order() {
        let gallery: Vec<Arc<[f32]>> = vec![Arc::from([1.0, 0.0]), Arc::from([0.8, 0.6]), Arc::from([0.6, 0.8])];
        let refs: Vec<_> = gallery.iter().map(|e| ("person", e.as_ref())).collect();
        let mut job = Suggestions::new("person".into(), "model".into());
        job.refresh(
            gallery.iter().enumerate().map(|(i, e)| face(i as u64, e.clone())).collect(),
            vec![face(10, Arc::from([0.0, 1.0])), face(9, Arc::from([0.0, 1.0]))],
            (1, 1),
        );
        job.step(Some(Duration::ZERO));
        assert!(!job.complete(), "zero work budget must yield with work remaining");
        assert!(job.results(-1.0, 100).is_empty(), "never publish an unscored face");
        job.compare_next();
        assert_eq!(job.candidates[0].compared, 1, "yielding is possible inside one gallery");
        job.step(None);
        let result = job.results(-1.0, 100);
        assert_eq!(result.iter().map(|(f, _)| f.key.0).collect::<Vec<_>>(), vec![9, 10]);
        assert_eq!(result[0].1, lightcraft_faces::matching::rank(&[0.0, 1.0], &refs)[0].score);
        assert_eq!(job.results(0.99, 100).len(), 0);
        assert_eq!(job.results(-1.0, 1).len(), 1);
    }

    #[test]
    fn confirmation_reuses_old_comparisons_and_removes_named_tiles_immediately() {
        let a: Arc<[f32]> = Arc::from([1.0, 0.0]);
        let b: Arc<[f32]> = Arc::from([0.8, 0.6]);
        let c: Arc<[f32]> = Arc::from([0.6, 0.8]);
        let mut job = Suggestions::new("person".into(), "model".into());
        job.refresh(vec![face(1, a.clone())], vec![face(2, b.clone()), face(3, c.clone())], (1, 1));
        job.step(None);
        // Newly confirmed example sorts before the old one: the cached gallery order must survive.
        job.refresh(vec![face(0, b.clone()), face(1, a.clone())], vec![face(3, c.clone())], (2, 1));
        assert_eq!(job.candidates[0].compared, 1);
        assert!(job.results(-1.0, 100).is_empty(), "only fully rescored faces may enter the new gallery ranking");
        job.compare_next();
        assert_eq!(job.candidates[0].compared, 2, "only the new example needed comparison");
        job.step(None);
        let refs = [("person", a.as_ref()), ("person", b.as_ref())];
        assert_eq!(job.results(-1.0, 100)[0].1, lightcraft_faces::matching::rank(&c, &refs)[0].score);
        // Undo removes an example; its saved score is dropped without recomputing the survivor.
        job.refresh(vec![face(1, a.clone())], vec![face(2, b), face(3, c.clone())], (3, 1));
        assert!(job.results(-1.0, 100).is_empty());
        assert_eq!(job.candidates.iter().find(|candidate| candidate.face.key.0 == 3).unwrap().compared, 1);
        assert_eq!(
            job.candidates.iter().find(|candidate| candidate.face.key.0 == 2).unwrap().compared,
            0,
            "the newly unnamed face needs its first match"
        );
        job.step(None);
        // A replacement embedding at the same photo/index is a different face.
        job.refresh(vec![face(1, a)], vec![face(3, Arc::from([0.0, 1.0]))], (4, 2));
        assert!(job.results(-1.0, 100).is_empty());
        assert_eq!(job.candidates[0].compared, 0);
    }

    /// While the pass after a change runs, every face listed before it that is still a candidate is either ranked again or
    /// listed as being rescored, with the score it had: a caller that keeps tiles in place must never see such a face go (the
    /// More faces of a person's page were all put in a new order on every confirmation when it read a partial ranking as the
    /// whole list).
    #[test]
    fn faces_listed_before_a_change_stay_listed_until_they_are_scored_again() {
        let a: Arc<[f32]> = Arc::from([1.0, 0.0]);
        let looks: Vec<Arc<[f32]>> = (0..6)
            .map(|i| {
                let t = i as f32 * 0.15;
                Arc::from([t.cos(), t.sin()])
            })
            .collect();
        let candidates = |without: &[u64]| -> Vec<Face> {
            looks.iter().enumerate().map(|(i, e)| face(10 + i as u64, e.clone())).filter(|f| !without.contains(&f.key.0)).collect()
        };
        let keys = |faces: Vec<(&Face, f32)>| -> std::collections::BTreeSet<u64> { faces.into_iter().map(|(f, _)| f.key.0).collect() };
        // every face is listed once, in one list or the other
        let listed = |job: &Suggestions| -> std::collections::BTreeSet<u64> {
            let (ranked, rescoring) = (keys(job.results(-1.0, 100)), keys(job.rescoring(-1.0, 100)));
            assert!(ranked.is_disjoint(&rescoring), "{ranked:?} {rescoring:?}");
            ranked.union(&rescoring).copied().collect()
        };
        let mut job = Suggestions::new("person".into(), "model".into());
        job.refresh(vec![face(1, a.clone())], candidates(&[]), (1, 1));
        job.step(None);
        let before: HashMap<u64, f32> = job.results(-1.0, 100).into_iter().map(|(f, s)| (f.key.0, s)).collect();
        assert_eq!(before.len(), 6);
        assert!(job.rescoring(-1.0, 100).is_empty(), "nothing is being rescored once a pass is complete");

        // face 12 is confirmed: it joins the gallery and leaves the candidates. The others stay listed, with their old scores,
        // through every slice of the pass, and the pass ends with them ranked again
        job.refresh(vec![face(1, a.clone()), face(12, looks[2].clone())], candidates(&[12]), (2, 1));
        job.step(Some(Duration::ZERO));
        assert!(!job.complete(), "the test needs the pass to be part-way");
        let want: std::collections::BTreeSet<u64> = before.keys().copied().filter(|k| *k != 12).collect();
        assert_eq!(listed(&job), want);
        for (f, score) in job.rescoring(-1.0, 100) {
            assert_eq!(Some(&score), before.get(&f.key.0), "listed by the score it had");
        }
        let mut slices = 0;
        while !job.complete() && slices < 1000 {
            job.compare_next();
            job.step(Some(Duration::ZERO));
            assert_eq!(listed(&job), want, "after {slices} slices");
            slices += 1;
        }
        assert!(job.complete());
        assert!(job.rescoring(-1.0, 100).is_empty());
        assert_eq!(keys(job.results(-1.0, 100)), want);

        // an undo takes the example out again: the faces listed stay listed (face 12, not listed before, is listed once scored)
        job.refresh(vec![face(1, a.clone())], candidates(&[]), (3, 1));
        job.step(Some(Duration::ZERO));
        assert!(!job.complete());
        assert!(listed(&job).is_superset(&want));

        // a face whose embedding changed is another face: what was said of the old one is not said of it
        job.step(None);
        let mut changed = candidates(&[11, 12]);
        changed.push(face(11, Arc::from([0.0, 1.0])));
        changed.sort_by_key(|f| f.key);
        job.refresh(vec![face(1, a), face(12, looks[2].clone())], changed, (4, 1));
        job.step(Some(Duration::ZERO));
        assert!(!job.complete());
        assert!(!listed(&job).contains(&11), "not listed until it is scored");
    }

    #[test]
    fn scanning_can_extend_an_in_progress_job_without_restarting_old_pairs() {
        let a: Arc<[f32]> = Arc::from([1.0, 0.0]);
        let b: Arc<[f32]> = Arc::from([0.8, 0.6]);
        let mut job = Suggestions::new("person".into(), "model".into());
        job.refresh(vec![face(1, a.clone()), face(2, b.clone())], vec![face(3, a.clone())], (1, 1));
        job.compare_next();
        job.refresh(vec![face(1, a.clone()), face(2, b.clone())], vec![face(3, a.clone()), face(4, b)], (1, 2));
        assert_eq!(job.candidates[0].compared, 1);
        assert_eq!(job.candidates[1].compared, 0);
        job.step(None);
        assert_eq!(job.results(-1.0, 100).len(), 2);
    }

    #[test]
    fn invalid_examples_match_reference_filtering_and_empty_galleries_finish() {
        let examples: Vec<Arc<[f32]>> = vec![Arc::from([f32::NAN, 0.0]), Arc::from([1.0]), Arc::from([0.8, 0.6])];
        let mut job = Suggestions::new("person".into(), "model".into());
        job.refresh(examples.iter().enumerate().map(|(i, e)| face(i as u64, e.clone())).collect(), vec![face(10, Arc::from([1.0, 0.0]))], (0, 0));
        job.step(None);
        let refs: Vec<_> = examples.iter().map(|e| ("person", e.as_ref())).collect();
        assert_eq!(job.results(-1.0, 100)[0].1, lightcraft_faces::matching::rank(&[1.0, 0.0], &refs)[0].score);
        job.refresh(Vec::new(), vec![face(10, Arc::from([1.0, 0.0]))], (1, 0));
        job.step(None);
        assert!(job.complete());
        assert!(job.results(-1.0, 100).is_empty());
    }

    #[test]
    fn retained_shortlists_match_reference_for_every_removal_subset_and_partial_cursor() {
        let examples: Vec<Arc<[f32]>> = (0..10)
            .map(|i| {
                let angle = i as f32 * 0.2;
                Arc::from([angle.cos(), angle.sin()])
            })
            .collect();
        let queries: Vec<Arc<[f32]>> = vec![Arc::from([1.0, 0.0]), Arc::from([0.0, 1.0]), Arc::from([0.8, 0.6])];
        for mask in 0..1024 {
            let mut job = Suggestions::new("person".into(), "model".into());
            let candidates = || queries.iter().enumerate().map(|(i, e)| face(100 + i as u64, e.clone())).collect();
            job.refresh(examples.iter().enumerate().map(|(i, e)| face(i as u64, e.clone())).collect(), candidates(), (1, 1));
            for _ in 0..mask % 40 {
                job.compare_next();
            }
            let keep: Vec<_> = examples.iter().enumerate().filter(|(i, _)| mask & (1 << i) == 0).collect();
            job.refresh(keep.iter().map(|(i, e)| face(*i as u64, (*e).clone())).collect(), candidates(), (2, 1));
            job.step(None);
            let refs: Vec<_> = keep.iter().map(|(_, e)| ("person", e.as_ref())).collect();
            let result = job.results(-2.0, 100);
            for (i, query) in queries.iter().enumerate() {
                let expected = lightcraft_faces::matching::rank(query, &refs).first().map(|r| r.score);
                let actual = result.iter().find(|(f, _)| f.key.0 == 100 + i as u64).map(|(_, score)| *score);
                assert_eq!(actual, expected, "removal mask {mask}, query {i}");
            }
        }
    }

    #[test]
    fn adding_low_spares_does_not_hide_better_discarded_examples_after_many_removals() {
        let mut best = BestTwo::default();
        for i in 0..10 {
            best.add((i, 0), 1.0 - i as f32 * 0.1);
        }
        assert!(best.remove(&(0..6).map(|i| (i, 0)).collect()));
        best.add((20, 0), -0.5);
        assert!(!best.remove(&HashSet::from([(6, 0)])), "discarded examples may outrank the new low spare; require a fresh score");
    }

    #[test]
    fn removal_reuses_scores_except_for_candidates_that_used_the_removed_face() {
        let a: Arc<[f32]> = Arc::from([1.0, 0.0]);
        let b: Arc<[f32]> = Arc::from([0.0, 1.0]);
        let c: Arc<[f32]> = Arc::from([0.8, 0.6]);
        let mut job = Suggestions::new("person".into(), "model".into());
        job.refresh(vec![face(1, a.clone()), face(2, b.clone()), face(3, c.clone())], vec![face(10, a.clone()), face(11, b.clone())], (1, 1));
        job.step(None);
        job.refresh(vec![face(1, a.clone()), face(3, c.clone())], vec![face(10, a.clone()), face(11, b.clone()), face(2, b.clone())], (2, 1));
        assert_eq!(
            job.candidates.iter().find(|c| c.face.key.0 == 10).unwrap().compared,
            2,
            "removing a non-contributing example costs no old comparisons"
        );
        assert_eq!(
            job.candidates.iter().find(|c| c.face.key.0 == 11).unwrap().compared,
            2,
            "a spare match replaces the removed best without rescoring"
        );
        job.step(None);
        let refs = [("person", a.as_ref()), ("person", c.as_ref())];
        for (f, score) in job.results(-1.0, 100) {
            assert_eq!(score, lightcraft_faces::matching::rank(&f.embedding, &refs)[0].score);
        }
        // Remove an unvisited example from an unfinished candidate; the prefix cursor follows
        // surviving examples, rather than skipping or comparing the same example twice.
        let mut job = Suggestions::new("person".into(), "model".into());
        job.refresh(vec![face(1, a.clone()), face(2, b.clone()), face(3, c.clone())], vec![face(10, a.clone())], (1, 1));
        job.compare_next();
        job.refresh(vec![face(1, a.clone()), face(3, c)], vec![face(10, a)], (2, 1));
        assert_eq!(job.candidates[0].compared, 1);
        job.step(None);
        assert_eq!(job.results(-1.0, 100)[0].1, 0.9);
    }

    #[test]
    fn removing_one_of_7000_faces_yields_and_rebuilds_scores_without_the_removed_example() {
        let ordinary: Arc<[f32]> = Arc::from([0.0, 1.0]);
        let removed: Arc<[f32]> = Arc::from([1.0, 0.0]);
        let gallery = || (0..6999).map(|id| face(id, ordinary.clone())).chain(std::iter::once(face(6999, removed.clone()))).collect();
        let mut job = Suggestions::new("person".into(), "model".into());
        job.refresh(gallery(), vec![face(10_000, removed.clone())], (1, 1));
        job.step(None);
        assert_eq!(job.results(-1.0, 100)[0].1, 0.5);
        // Removing an example invalidates the aggregate. No stale suggestion may survive.
        job.refresh((0..6999).map(|id| face(id, ordinary.clone())).collect(), vec![face(6999, removed.clone()), face(10_000, removed)], (2, 1));
        assert!(job.results(-1.0, 100).is_empty());
        job.step(Some(Duration::ZERO));
        assert!(!job.complete(), "a refresh must yield instead of scoring every candidate synchronously");
        job.compare_next();
        assert_eq!(job.candidates[0].compared, 1, "work can yield within a 7000-face gallery");
        job.step(None);
        let result = job.results(-1.0, 100);
        assert_eq!(result.len(), 2, "the removed face is unnamed again");
        assert!(result.iter().all(|(_, score)| *score == 0.0), "the removed example must not contribute to any score");
    }
}
