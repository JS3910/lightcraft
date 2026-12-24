//! The library's embedded faces as a run needs them, named and unnamed, kept between asks. What the suggestions are worked
//! out from is always the whole library, also when the People view shows one folder of it, so it is listed on every ask, on
//! the window's thread: a photo that did not change is taken over as it was (its faces and their fingerprints), and only the
//! run's own thread looks at every face.

use std::collections::HashMap;
use std::sync::Arc;

use lightcraft_catalog::{Catalog, PersonId, Photo};
use lightcraft_meta::RegionKind;

use crate::faces_arrange::{Face, Key, Person, fingerprint, rect_bits};
use crate::faces_index::Index;

/// A named face with an embedding.
struct NamedFace {
    person: Option<PersonId>,
    name: String,
    key: Key,
    embedding: Arc<[f32]>,
}

/// Which face the region `index` of `photo` is to the runs, when it is a named one.
pub(crate) fn named_key(photo: &Photo, index: usize) -> Option<Key> {
    let (bits, ord) = lightcraft_catalog::suspects::named_face_key(photo, index)?;
    Some((photo.id.0, bits, ord))
}

/// The embedded faces of one photo.
pub(crate) struct PhotoFaces {
    /// The photo as it was listed: the same one is the same faces.
    photo: Arc<Photo>,
    /// The unnamed ones, each with its region.
    pub unnamed: Vec<(usize, Face)>,
    named: Vec<NamedFace>,
    /// Whom the faces rejected, by name: a rename changes that and leaves the photo as it was.
    rejected: Vec<String>,
    /// Some face has no embedding yet, so the same photo may have more faces next time.
    waiting: bool,
    print: u64,
}

impl PhotoFaces {
    fn new(photo: &Arc<Photo>, rejected: Vec<String>, catalog: &Catalog, index: &Index) -> PhotoFaces {
        let mut out = PhotoFaces { photo: photo.clone(), unnamed: Vec::new(), named: Vec::new(), rejected, waiting: false, print: 0 };
        // which of the photo's faces with one very box each is (nearly always the only one)
        let mut same_box: Vec<([u64; 4], bool, u32)> = Vec::new();
        for (i, r) in photo.meta.regions.iter().enumerate().filter(|(_, r)| r.kind == RegionKind::Face) {
            let Some(e) = index.get(photo.id.0, &r.rect) else {
                out.waiting = true;
                continue;
            };
            let bits = rect_bits(&r.rect);
            let ord = match same_box.iter_mut().find(|(b, named, _)| *b == bits && *named == r.name.is_some()) {
                Some((_, _, n)) => {
                    *n = n.saturating_add(1);
                    *n
                }
                None => {
                    same_box.push((bits, r.name.is_some(), 0));
                    0
                }
            };
            let print = match &r.name {
                Some(name) => {
                    let key = (photo.id.0, bits, ord);
                    out.named.push(NamedFace { person: r.person, name: name.clone(), key, embedding: e.clone() });
                    Person::face_print(name, &key, e)
                }
                None => {
                    let face = Face::new(photo.id.0, bits, ord, e.clone(), &catalog.rejected_names(r));
                    let print = fingerprint(&(face.key(), face.stamp));
                    out.unnamed.push((i, face));
                    print
                }
            };
            out.print = out.print.wrapping_add(print);
        }
        out
    }

    pub fn id(&self) -> u64 {
        self.photo.id.0
    }
}

/// The embedded faces of the library's photos.
#[derive(Default)]
pub(crate) struct LibraryFaces {
    /// The photos with any face, in the order of their ids.
    photos: Vec<Arc<PhotoFaces>>,
    /// The catalog's revision, and the index's generation and edit generation, it was listed at.
    at: (u64, u64, u64),
    /// The same for the same faces, whatever else changed.
    pub print: u64,
}

impl LibraryFaces {
    /// The library as it is now, from what it was at the last ask.
    pub fn list(last: Option<&Arc<LibraryFaces>>, catalog: &Catalog, index: &Index) -> Arc<LibraryFaces> {
        let at = (catalog.revision, index.generation, index.edit_generation);
        if let Some(last) = last.filter(|l| l.at == at) {
            return last.clone();
        }
        // (another embedding for a face that had one leaves nothing to take over)
        let old: &[Arc<PhotoFaces>] = last.filter(|l| l.at.2 == at.2).map_or(&[], |l| &l.photos);
        let more = last.is_none_or(|l| l.at.1 != at.1);
        let mut old = old.iter().peekable();
        let mut photos = Vec::with_capacity(old.len());
        for photo in catalog.photos().filter(|p| p.in_library() && p.meta.regions.iter().any(|r| r.kind == RegionKind::Face)) {
            while old.next_if(|o| o.id() < photo.id.0).is_some() {}
            let rejected: Vec<String> = photo.meta.regions.iter().flat_map(|r| catalog.rejected_names(r)).collect();
            let same =
                old.next_if(|o| o.id() == photo.id.0).filter(|o| Arc::ptr_eq(&o.photo, photo) && o.rejected == rejected && !(more && o.waiting));
            photos.push(same.cloned().unwrap_or_else(|| Arc::new(PhotoFaces::new(photo, rejected, catalog, index))));
        }
        let print = photos.iter().fold(0u64, |sum, p| sum.wrapping_add(p.print));
        Arc::new(LibraryFaces { photos, at, print })
    }

    /// The faces of the photo `id`.
    pub fn photo(&self, id: u64) -> Option<&PhotoFaces> {
        self.photos.binary_search_by_key(&id, |p| p.id()).ok().and_then(|i| self.photos.get(i)).map(|p| &**p)
    }

    /// Whether there is an unnamed face to say anything of.
    pub fn has_unnamed(&self) -> bool {
        self.photos.iter().any(|p| !p.unnamed.is_empty())
    }

    /// How many named faces there are.
    pub fn named_count(&self) -> usize {
        self.photos.iter().map(|p| p.named.len()).sum()
    }

    /// The unnamed faces, in photo and region order.
    pub fn unnamed(&self) -> impl Iterator<Item = &Face> {
        self.photos.iter().flat_map(|p| p.unnamed.iter().map(|(_, f)| f))
    }

    /// Everyone named, with the embeddings of their faces. A person's fingerprint (who, in which photo, where, what spelling;
    /// not the region number, which removing another box of the photo changes without any face of theirs changing) is the same
    /// for the same faces in any order, and changes with any naming, un-naming, rename or merge of theirs.
    pub fn people(&self) -> Vec<Person> {
        let mut people: Vec<Person> = Vec::new();
        let mut at: HashMap<String, usize> = HashMap::new();
        for f in self.photos.iter().flat_map(|p| &p.named) {
            let key = f.name.to_lowercase();
            let i = *at.entry(key.clone()).or_insert_with(|| {
                people.push(Person::new(key, f.name.clone()));
                people.len() - 1
            });
            if let Some(p) = people.get_mut(i) {
                p.id = f.person.unwrap_or(p.id);
                p.add(&f.name, f.key, f.embedding.clone());
            }
        }
        people
    }
}
