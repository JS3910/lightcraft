//! Suspect faces: named faces whose name or box is probably wrong.
//!
//! The library does not know them: the engine works them out by comparing the faces, and leaves what it found here for the
//! filters, the search and the smart albums to read. Nothing of it is saved or journaled, and it is no part of what a catalog is
//! (two catalogs with the same photos are equal whatever is found in them). It changes no revision either: whatever is kept of a
//! question that asks about suspect faces ([`crate::Filter::tests_suspect_faces`]) goes by [`Suspects::generation`] too.
//!
//! A face is known by its box, not by its region number, which removing another box changes. Its name is not looked at: a face
//! named as someone else is a suspect until the faces are compared again, one without a name or with another box is none at once.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use lightcraft_meta::{PersonId, Region, RegionKind};

use crate::{Catalog, Photo, PhotoId};

/// Which named face of a photo: the bits of its box, and which of the named faces with that very box it is (0 for nearly all).
pub type FaceKey = ([u64; 4], u32);

/// Why a face is a suspect. A face can have several reasons.
#[derive(Clone, Debug, PartialEq)]
pub enum SuspectReason {
    /// It attracts strangers: unnamed faces are suggested its person mostly because of it, and it is unlike the person's other
    /// faces.
    AttractsStrangers {
        /// How many unnamed faces were suggested its person, and in how many of them it was one of the two closest faces.
        suggestions: usize,
        used: usize,
        /// How many named faces the person had.
        named: usize,
        /// Its similarity to the mean of the person's other faces.
        likeness: f32,
    },
    /// It lies among faces of someone else: gathered with all faces of the library that look like one person, at least as many
    /// of the named ones are theirs as are of the person this one is named as.
    AmongOthers {
        /// Whose faces it lies among.
        person: PersonId,
        /// How many named faces there are theirs, and how many are of the person this one is named as (itself too).
        theirs: usize,
        own: usize,
    },
}

impl SuspectReason {
    /// Its id in the commands' answers.
    pub fn id(&self) -> &'static str {
        match self {
            SuspectReason::AttractsStrangers { .. } => "attractsStrangers",
            SuspectReason::AmongOthers { .. } => "amongOthers",
        }
    }

    /// Whom the reason names: `{name}` stands for them in [`SuspectReason::short`] and [`SuspectReason::text`].
    pub fn person(&self) -> Option<PersonId> {
        match self {
            SuspectReason::AttractsStrangers { .. } => None,
            SuspectReason::AmongOthers { person, .. } => Some(*person),
        }
    }

    /// `words` (the short form or the sentence, maybe translated) with the name the person has now.
    pub fn with_name(&self, words: &str, catalog: &Catalog) -> String {
        match self.person().and_then(|id| catalog.person_name(id)) {
            Some(name) => words.replace("{name}", name),
            None => words.to_string(),
        }
    }

    /// The reason in a few words, as the mark on the photo says it (English; the app translates it).
    pub fn short(&self) -> &'static str {
        match self {
            SuspectReason::AttractsStrangers { .. } => "Attracts strangers",
            SuspectReason::AmongOthers { .. } => "Among faces of {name}",
        }
    }

    /// The reason in a sentence (English; the app translates it).
    pub fn text(&self) -> &'static str {
        match self {
            SuspectReason::AttractsStrangers { .. } => {
                "It is unlike this person's other faces, and strangers are suggested their name because of it. The name may be wrong, or the box badly placed."
            }
            SuspectReason::AmongOthers { .. } => {
                "It lies among faces of {name}: in this group of look-alikes, at least as many faces have that name as have this one. The name may be wrong, or the box badly placed."
            }
        }
    }
}

/// What keeps the suspect faces from being all there is to find.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SuspectsGap {
    /// Face recognition is off, or has no model to work with.
    RecognitionOff,
    /// There are photos whose faces recognition has not looked at yet.
    Scanning,
    /// The faces are being compared, or are about to be.
    Comparing,
    /// Comparing the faces was cancelled or failed.
    Stopped,
}

impl SuspectsGap {
    /// Its id in the commands' answers.
    pub fn id(self) -> &'static str {
        match self {
            SuspectsGap::RecognitionOff => "recognitionOff",
            SuspectsGap::Scanning => "scanning",
            SuspectsGap::Comparing => "comparing",
            SuspectsGap::Stopped => "stopped",
        }
    }

    /// What to tell the user (English; the app translates it).
    pub fn text(self) -> &'static str {
        match self {
            SuspectsGap::RecognitionOff => "Suspected face mistakes can't be found while face recognition is off (Settings > Faces)",
            SuspectsGap::Scanning => "Face recognition is still going through the photos: more suspected face mistakes may turn up",
            SuspectsGap::Comparing => "The faces are being compared: suspected face mistakes may still change",
            SuspectsGap::Stopped => "Comparing the faces was stopped: choose Suspected Face Mistakes again to go on",
        }
    }
}

/// What was found, as the engine last left it.
#[derive(Clone, Debug)]
pub struct Suspects {
    faces: Arc<HashMap<PhotoId, Vec<(FaceKey, Vec<SuspectReason>)>>>,
    /// The faces were compared at least once, so there is an answer, if maybe not the last one.
    known: bool,
    gap: Option<SuspectsGap>,
    generation: u64,
}

impl Default for Suspects {
    fn default() -> Self {
        Suspects { faces: Arc::default(), known: false, gap: Some(SuspectsGap::RecognitionOff), generation: 0 }
    }
}

/// No part of what a catalog is.
impl PartialEq for Suspects {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Suspects {
    /// Another number whenever an answer that goes by the suspect faces may be another one. No two catalogs share one, but for
    /// 0: nothing was ever left here.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Whether the faces were compared at all. Until then no photo has a number of suspect faces.
    pub fn is_known(&self) -> bool {
        self.known
    }

    /// Why this is not the whole answer (`None`: it is).
    pub fn gap(&self) -> Option<SuspectsGap> {
        self.gap
    }
}

/// The key of the named face at `index` of the photo's regions; `None` for any other region.
pub fn named_face_key(photo: &Photo, index: usize) -> Option<FaceKey> {
    let named = |r: &&Region| r.kind == RegionKind::Face && r.person.is_some();
    let bits = |r: &Region| [r.rect.x0, r.rect.y0, r.rect.x1, r.rect.y1].map(f64::to_bits);
    let own = bits(photo.meta.regions.get(index).filter(named)?);
    let before = photo.meta.regions.iter().take(index).filter(named).filter(|r| bits(r) == own).count();
    Some((own, u32::try_from(before).ok()?))
}

impl Catalog {
    pub fn suspects(&self) -> &Suspects {
        &self.suspects
    }

    /// Leave what was found here: the faces with their reasons (`None`: nothing was compared yet), and what is still missing.
    pub fn set_suspects(&mut self, found: Option<HashMap<PhotoId, Vec<(FaceKey, Vec<SuspectReason>)>>>, gap: Option<SuspectsGap>) {
        static GENERATION: AtomicU64 = AtomicU64::new(1);
        let known = found.is_some();
        let faces = found.unwrap_or_default();
        self.suspects.gap = gap;
        if known != self.suspects.known || faces != *self.suspects.faces {
            self.suspects.known = known;
            self.suspects.faces = Arc::new(faces);
            self.suspects.generation = GENERATION.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// The suspect faces of a photo that still have a name and the same box: each one's region index and reasons.
    pub fn suspect_faces(&self, photo: &Photo) -> Vec<(usize, &[SuspectReason])> {
        let Some(found) = self.suspects.faces.get(&photo.id) else { return Vec::new() };
        let of = |i: usize| named_face_key(photo, i).and_then(|key| found.iter().find(|(k, _)| *k == key));
        (0..photo.meta.regions.len()).filter_map(|i| of(i).map(|(_, reasons)| (i, reasons.as_slice()))).collect()
    }

    /// How many suspect faces the photo has; `None` until the faces were compared.
    pub fn suspect_face_count(&self, photo: &Photo) -> Option<usize> {
        self.suspects.known.then(|| self.suspect_faces(photo).len())
    }
}
