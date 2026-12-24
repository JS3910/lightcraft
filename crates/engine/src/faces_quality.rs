//! How clear each face is: what puts the boxes without a recognisable face last in the Unnamed faces.
//!
//! The scan measures two things of a face (`docs/faces.md`, *The worst boxes last*): how sure the detector is of the box when it
//! is shown the box alone ([`lightcraft_faces::look`]), and how long the recognition model's output for it was before it was
//! scaled to unit length ([`lightcraft_faces::runtime::Embedded`]). Both are kept, and [`Qualities::get`] makes one number of
//! them, so the formula can change without looking at every photo again.
//!
//! They are kept beside the embeddings, one file per recognition model (`face-quality-<model id>.bin` in the library folder), and
//! never in the embeddings' own file: faces embedded before there was a quality get one without being embedded and stored again.
//! Like the embeddings the file is rebuildable: a damaged one, or one made with another model or detector, is started afresh.
//!
//! Layout (little-endian): `"LCFQ"`, version `1`, tag length `u16`, the tag (`<model id>@<sha256>+<detector>`), then records of
//! `photo u64`, four `i32` (the region's box in ten-thousandths), the look `f32` and the length `f32`.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use lightcraft_geom::Rect;

use crate::faces_index::{Key, SCAN_TAG, append, region_key};

const MAGIC: &[u8; 4] = b"LCFQ";
const VERSION: u8 = 1;
/// Bytes of one record.
const RECORD: usize = 8 + 16 + 8;
/// Largest file read (some 16 million faces).
const MAX_FILE: u64 = 512 << 20;

/// Faces under this quality come after all others. A fixed number, not a share of the library: about one in ten of the unnamed
/// boxes in the libraries it was studied on, and in a library with clear faces only it is none.
pub(crate) const CUT: f32 = 0.975;
/// An output longer than this says nothing more about the face.
const LONGEST: f32 = 15.0;
/// What the longest output adds to the quality (the look adds up to 1).
const LENGTH_WEIGHT: f32 = 0.3;

/// What the scan measured of a face.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Measured {
    /// How sure the detector is of the box alone, 0 to 1 ([`lightcraft_faces::look::score`]).
    pub look: f32,
    /// The length of the recognition model's output before it was scaled.
    pub length: f32,
}

/// The faces measured so far with one recognition model.
#[derive(Default)]
pub(crate) struct Qualities {
    /// `<model id>@<sha256>` of the model the lengths are of.
    model: String,
    /// The lengths of this model are known to tell clear faces from others.
    length_counts: bool,
    entries: HashMap<Key, Measured>,
    unsaved: Vec<(Key, Measured)>,
    /// Faces that could not be measured this session (so they are not tried on every call).
    skipped: HashSet<Key>,
    path: Option<PathBuf>,
    /// The file is this model's, so new records can be appended to it.
    file_matches: bool,
    /// Records were dropped: the file is written fresh at the next save.
    rewrite: bool,
    /// Moves whenever a face was measured or forgotten, so whoever listed the faces knows to look again.
    pub generation: u64,
}

impl Qualities {
    /// The quality of a face: 0 to 1.3, and under [`CUT`] when there is hardly a recognisable face in the box. `None` when it has
    /// not been measured.
    pub fn get(&self, photo: u64, rect: &Rect) -> Option<f32> {
        self.measured(photo, rect).map(|m| self.quality(m))
    }

    /// The one number for what was measured. Only the model the cut was found with is known to give longer outputs for clearer
    /// faces, on the scale of [`LONGEST`]; with another one every face has the full length, so the look alone decides.
    fn quality(&self, m: Measured) -> f32 {
        let length = if self.length_counts { m.length.clamp(0.0, LONGEST) / LONGEST } else { 1.0 };
        m.look + LENGTH_WEIGHT * length
    }

    pub fn measured(&self, photo: u64, rect: &Rect) -> Option<Measured> {
        self.entries.get(&(photo, region_key(rect))).copied()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether this face still has to be measured.
    pub fn needs(&self, photo: u64, rect: &Rect) -> bool {
        let key = (photo, region_key(rect));
        !self.entries.contains_key(&key) && !self.skipped.contains(&key)
    }

    /// Take in what was measured of a face: nothing (it could not be) leaves it alone for the session.
    pub fn insert(&mut self, photo: u64, rect: &Rect, measured: Option<Measured>) {
        let key = (photo, region_key(rect));
        match measured.filter(|m| m.look.is_finite() && m.length.is_finite()) {
            Some(m) => {
                self.entries.insert(key, m);
                self.unsaved.push((key, m));
                self.generation = self.generation.wrapping_add(1);
            }
            None => {
                self.skipped.insert(key);
            }
        }
    }

    /// Forget the faces of `photo` (its file was replaced).
    pub fn forget_photo(&mut self, photo: u64) {
        let before = self.entries.len();
        self.entries.retain(|k, _| k.0 != photo);
        self.unsaved.retain(|(k, _)| k.0 != photo);
        self.skipped.retain(|k| k.0 != photo);
        if self.entries.len() != before {
            self.rewrite = true;
            self.generation = self.generation.wrapping_add(1);
        }
    }

    pub fn has_unsaved(&self) -> bool {
        !self.unsaved.is_empty() || self.rewrite
    }

    /// Start over for the model `model` (`<id>@<sha256>`) with what the file at `path` holds for it. What was not saved yet is
    /// written first.
    pub fn reset(&mut self, model: &str, path: Option<PathBuf>) {
        if let Err(e) = self.save() {
            log::warn!("dropping the quality of {} faces that could not be saved: {e}", self.unsaved.len());
        }
        self.model = model.to_string();
        self.length_counts = model.rsplit_once('@').is_some_and(|(_, sha)| sha == lightcraft_faces::known::SFACE_SHA256);
        self.entries.clear();
        self.unsaved.clear();
        self.skipped.clear();
        self.path = path;
        self.file_matches = false;
        self.rewrite = false;
        self.generation = self.generation.wrapping_add(1);
        if let Some(p) = self.path.clone() {
            self.load(&p);
        }
    }

    fn header(&self) -> Vec<u8> {
        let tag = format!("{}+{SCAN_TAG}", self.model);
        let tag = tag.as_bytes().get(..usize::from(u16::MAX)).unwrap_or(tag.as_bytes());
        let mut h = MAGIC.to_vec();
        h.push(VERSION);
        h.extend_from_slice(&(tag.len() as u16).to_le_bytes());
        h.extend_from_slice(tag);
        h
    }

    fn load(&mut self, path: &Path) {
        let bytes = match lightcraft_catalog::safe_file::read_regular(path, MAX_FILE) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
            Err(e) => {
                // it may be readable again later: nothing is written over it, this session's faces stay in memory
                log::warn!("could not read the quality of the faces {}: {e}", path.display());
                self.path = None;
                return;
            }
        };
        let Some(rest) = bytes.strip_prefix(self.header().as_slice()) else { return };
        self.file_matches = true;
        let (records, torn) = rest.as_chunks::<RECORD>();
        self.entries.extend(records.iter().filter_map(decode));
        // a half-written last record (a crash while appending): written fresh at the next save, so later ones are not shifted
        self.rewrite = !torn.is_empty();
    }

    /// Write what was measured since the last save: appended when the file is this model's, else all of it afresh. A failure is
    /// returned and the records stay pending.
    pub fn save(&mut self) -> std::io::Result<()> {
        if !self.has_unsaved() {
            return Ok(());
        }
        if let Some(path) = self.path.clone() {
            if self.file_matches && !self.rewrite {
                let new: Vec<u8> = self.unsaved.iter().flat_map(encode).collect();
                append(&path, &new)?;
            } else {
                let mut all = self.header();
                all.extend(self.entries.iter().flat_map(|(k, m)| encode(&(*k, *m))));
                lightcraft_catalog::safe_file::write_atomic_nosync(&path, &all)?;
                self.file_matches = true;
            }
        }
        self.rewrite = false;
        self.unsaved.clear();
        Ok(())
    }
}

impl Drop for Qualities {
    fn drop(&mut self) {
        let _ = self.save();
    }
}

fn encode((key, m): &(Key, Measured)) -> Vec<u8> {
    let mut out = Vec::with_capacity(RECORD);
    out.extend_from_slice(&key.0.to_le_bytes());
    out.extend(key.1.iter().flat_map(|v| v.to_le_bytes()));
    out.extend_from_slice(&m.look.to_le_bytes());
    out.extend_from_slice(&m.length.to_le_bytes());
    out
}

/// A record as it was encoded; `None` for numbers no face can have.
fn decode(record: &[u8; RECORD]) -> Option<(Key, Measured)> {
    let (photo, rest) = record.split_first_chunk::<8>()?;
    let (words, _) = rest.as_chunks::<4>();
    let [x0, y0, x1, y1, look, length] = words else { return None };
    let m = Measured { look: f32::from_le_bytes(*look), length: f32::from_le_bytes(*length) };
    let key = (u64::from_le_bytes(*photo), [x0, y0, x1, y1].map(|v| i32::from_le_bytes(*v)));
    (m.look.is_finite() && m.length.is_finite()).then_some((key, m))
}

/// Measuring the faces that were embedded before there was a quality, a photo at a time beside the scan.
#[derive(Default)]
pub(crate) struct Backfill {
    /// Photos still to hand to the worker, the next one last.
    pub queue: Vec<lightcraft_catalog::PhotoId>,
    /// Photos the worker is busy with.
    pub in_flight: HashSet<lightcraft_catalog::PhotoId>,
    /// The state of the face index and the question of the grid the queue was made for.
    pub made_for: Option<(u64, String)>,
    /// Its row in the activity stack, while photos are left, and the flag its Cancel sets.
    pub task: Option<(crate::activity::TaskGuard, std::sync::Arc<std::sync::atomic::AtomicBool>)>,
    /// The most photos left at once since it last finished (the row's whole).
    pub peak: u64,
    /// It was cancelled: left alone until the next launch, or until it is asked for again.
    pub stopped: bool,
}

impl Backfill {
    /// Photos left to do.
    pub fn pending(&self) -> usize {
        self.queue.len() + self.in_flight.len()
    }

    /// Drop the work at hand (another model or library, or cancelled); it is listed again when it is next looked for.
    pub fn clear(&mut self) {
        *self = Backfill { stopped: self.stopped, ..Default::default() };
    }
}
