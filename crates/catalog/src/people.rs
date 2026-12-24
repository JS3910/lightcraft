//! The people of the library: an id and a name for each.
//!
//! A person is made by naming a face. Their id is never given to anyone else, and they stay here when their last face is
//! gone: nobody sees them then, and naming a face with their name again brings the same person back. Names compare as
//! [`person_key`] does: trimmed and ignoring capitalization.
//!
//! A named face carries the person's id beside the name ([`Region::person`]). This module keeps the two in step, for every
//! way a face gets into the catalog: [`Catalog::apply`] sends the regions of each `Op::AddPhoto` and `Op::SetMeta` through
//! [`Catalog::link_people`] (a command, an import, an undo and a replayed journal all end there), `Op::RenamePerson`
//! rewrites every face of the person, and [`Catalog::repair`] links what a snapshot of an older format or a damaged one
//! holds. So whoever makes a region only has to say the name. What always holds:
//!
//! - a face with a name has the id of a person here, and its name is spelled exactly as that person's;
//! - every other region (no name, a blank one, a pet) has no id;
//! - the people a face rejected ([`Region::rejected`]) and those in a folder ([`crate::PersonFolder::people`]) are ids of people
//!   here, each once, and no face rejects the person it is named as. Whoever stores one may say a name instead: the person is
//!   found by it, or made, and is without faces then;
//! - no named face is marked as taken out of the suggested people ([`Region::taken_out`]): the name settled who it is;
//! - so are the people a smart album asks for ([`crate::person_ref`]).
//!
//! An id nobody has, in one of those, only comes from damage. Opening the library takes it out of rejections and folders, lets
//! a smart album ask for a stand-in without faces, and says so ([`Catalog::drop_missing_people`]).
//!
//! **The name decides.** A region that comes with an id and another person's name belongs to whoever has the name: the id
//! only chooses among people who share one.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::Arc;

use lightcraft_meta::{PersonId, PersonRef, Region, RegionKind};
use serde::{Deserialize, Serialize};

use crate::person_folders::person_key;
use crate::{Catalog, CatalogError, Op, Photo, PhotoId, Result};

/// A person in the people table.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Named {
    name: String,
}

/// The people table.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(from = "Saved")]
pub(crate) struct People {
    /// The id the next person gets (0: nobody was ever made).
    next: u64,
    list: BTreeMap<PersonId, Named>,
    /// `list` by what names are compared by (derived, never saved). People who share a name are all here, the first made
    /// first.
    #[serde(skip)]
    by_key: BTreeSet<(String, PersonId)>,
}

/// [`People`] as a snapshot holds it.
#[derive(Deserialize)]
struct Saved {
    #[serde(default)]
    next: u64,
    #[serde(default)]
    list: BTreeMap<PersonId, Named>,
}

impl From<Saved> for People {
    fn from(Saved { next, list }: Saved) -> People {
        let by_key = list.iter().map(|(id, p)| (person_key(&p.name), *id)).collect();
        People { next, list, by_key }
    }
}

/// Whether an id can be one this table gave out; anything else is damage.
fn is_plausible(id: PersonId) -> bool {
    (1..=u64::MAX / 2).contains(&id.0)
}

/// The name on a region that is a named face, trimmed.
fn face_name(r: &Region) -> Option<&str> {
    r.name.as_deref().map(str::trim).filter(|n| !n.is_empty() && r.kind == RegionKind::Face)
}

impl People {
    /// Nobody is in the table, nor ever was: also what a catalog from before the table reads as.
    pub(crate) fn is_unused(&self) -> bool {
        self.next == 0 && self.list.is_empty()
    }

    fn name(&self, id: PersonId) -> Option<&str> {
        self.list.get(&id).map(|p| p.name.as_str())
    }

    /// The person called `name`; the first made when several are.
    fn find(&self, name: &str) -> Option<PersonId> {
        let key = person_key(name);
        self.by_key.range((key.clone(), PersonId(0))..).next().filter(|(k, _)| *k == key).map(|(_, id)| *id)
    }

    fn put(&mut self, id: PersonId, name: &str) {
        let name = name.trim().to_string();
        self.by_key.insert((person_key(&name), id));
        if let Some(old) = self.list.insert(id, Named { name }) {
            let name = self.name(id).map(person_key);
            let old = person_key(&old.name);
            if name.as_ref() != Some(&old) {
                self.by_key.remove(&(old, id));
            }
        }
    }

    fn remove(&mut self, id: PersonId) {
        if let Some(p) = self.list.remove(&id) {
            self.by_key.remove(&(person_key(&p.name), id));
        }
    }

    fn make(&mut self, name: &str) -> PersonId {
        // (past every id in use: `Catalog::repair_people` sees to it, and leaves room above)
        let id = PersonId(self.next.max(1));
        self.next = id.0.saturating_add(1);
        self.put(id, name);
        id
    }

    /// The person called `name`, someone new when nobody is.
    pub(crate) fn find_or_make(&mut self, name: &str) -> PersonId {
        self.find(name).unwrap_or_else(|| self.make(name))
    }

    /// Where the table stands, for [`Self::take_back`].
    pub(crate) fn mark(&self) -> u64 {
        self.next
    }

    /// Forgets the people made since `mark`: the op that made them failed and nothing of it stays. Its record is not kept
    /// either, so a replay would give their ids to the next people made.
    pub(crate) fn take_back(&mut self, mark: u64) {
        if self.next == mark {
            return;
        }
        let made: Vec<PersonId> = self.list.range(PersonId(mark.max(1))..).map(|(id, _)| *id).collect();
        made.into_iter().for_each(|id| self.remove(id));
        self.next = mark;
    }

    /// Whether the region is as the module docs say.
    fn in_step(&self, r: &Region) -> bool {
        self.name_in_step(r) && self.are_settled(&r.rejected) && !r.person.is_some_and(|id| r.rejects(id) || r.taken_out)
    }

    /// Whether they are ids of people here, each once.
    fn are_settled(&self, who: &[PersonRef]) -> bool {
        let mut seen = HashSet::new();
        who.iter().all(|r| r.id().is_some_and(|id| self.list.contains_key(&id) && seen.insert(id)))
    }

    /// Puts the id in the place of each name (of someone new when nobody has it), each person once.
    pub(crate) fn settle(&mut self, who: &mut Vec<PersonRef>) {
        let mut seen = HashSet::new();
        who.retain_mut(|r| {
            let id = match r {
                PersonRef::Id(id) => *id,
                PersonRef::Name(name) if name.trim().is_empty() => return false,
                PersonRef::Name(name) => self.find_or_make(name),
            };
            *r = PersonRef::Id(id);
            seen.insert(id)
        });
    }

    /// Puts what the user said of each region right for the name it has: [`Self::settle`] for the people it rejected, without
    /// the person it is named as, and a named one is no longer taken out of the suggested people.
    fn settle_marks(&mut self, regions: &mut [Region]) {
        for r in regions.iter_mut() {
            r.taken_out &= r.person.is_none();
            if r.rejected.is_empty() {
                continue;
            }
            self.settle(&mut r.rejected);
            let own = r.person.map(PersonRef::Id);
            r.rejected.retain(|who| Some(who) != own.as_ref());
        }
    }

    /// Whether the region's name and person are as the module docs say.
    fn name_in_step(&self, r: &Region) -> bool {
        match face_name(r) {
            None => r.person.is_none(),
            Some(_) => r.person.is_some_and(|id| self.name(id) == r.name.as_deref()),
        }
    }

    /// Gives each region the id of the person its name means (someone new when nobody has it), and every other none. The
    /// names are left as they are spelled.
    fn identify(&mut self, regions: &mut [Region]) {
        for r in regions {
            r.person = match face_name(r) {
                None => None,
                Some(name) => {
                    let own = r.person.filter(|id| self.name(*id).is_some_and(|n| n == name || person_key(n) == person_key(name)));
                    Some(own.unwrap_or_else(|| self.find_or_make(name)))
                }
            };
        }
    }

    /// Spells the names on identified regions as the table does.
    fn spell(&self, regions: &mut [Region]) {
        for r in regions {
            if let Some(name) = r.person.and_then(|id| self.name(id))
                && r.name.as_deref() != Some(name)
            {
                r.name = Some(name.to_string());
            }
        }
    }
}

/// Changes a photo without making a Local record that nobody touched look edited ([`Photo::untouched_local`]).
fn keeping_baseline(p: &mut Photo, change: impl FnOnce(&mut Photo)) {
    let untouched = p.local_baseline.is_some_and(|b| b == p.fingerprint());
    change(p);
    if untouched {
        p.set_local_baseline();
    }
}

impl Catalog {
    /// The name of person `id`, also of one without faces.
    pub fn person_name(&self, id: PersonId) -> Option<&str> {
        self.people.name(id)
    }

    /// The person called `name` (trimmed, ignoring capitalization), also one without faces.
    pub fn person_named(&self, name: &str) -> Option<PersonId> {
        self.people.find(name)
    }

    /// Everyone in the people table with their names, also those without faces. [`Catalog::people`] lists who is in photos.
    pub fn known_people(&self) -> impl Iterator<Item = (PersonId, &str)> {
        self.people.list.iter().map(|(id, p)| (*id, p.name.as_str()))
    }

    /// The names of the people a face rejected, to show them (whether a face rejected someone is [`Region::rejects`]).
    pub fn rejected_names(&self, r: &Region) -> Vec<String> {
        r.rejected.iter().filter_map(PersonRef::id).filter_map(|id| self.person_name(id)).map(str::to_string).collect()
    }

    /// Links the regions photo `photo` is about to get to their people. When a name is spelled another way than its person's
    /// and no other library photo has a face of theirs, the person takes the new spelling (typing "Ann" over their one
    /// "ann" is meant to change it), else the face takes the person's. Returns the ops that undo such a new spelling.
    pub(crate) fn link_people(&mut self, photo: PhotoId, in_library: bool, regions: &mut [Region]) -> Vec<Op> {
        self.people.identify(regions);
        let mut undo = Vec::new();
        if in_library {
            let mut looked_at = HashSet::new();
            for r in regions.iter() {
                let (Some(id), Some(name)) = (r.person, face_name(r)) else { continue };
                if self.people.name(id) == Some(name) || !looked_at.insert(id) {
                    continue;
                }
                let kept_here = regions.iter().any(|o| o.person == Some(id) && face_name(o) == self.people.name(id));
                if !kept_here && !self.is_elsewhere(id, photo) {
                    let old = self.respell(id, name);
                    undo.push(Op::RenamePerson { id, name: old });
                }
            }
        }
        self.people.spell(regions);
        self.people.settle_marks(regions);
        undo
    }

    /// [`Self::link_people`] for a photo that is added.
    pub(crate) fn link_people_of(&mut self, photo: &mut Photo) -> Vec<Op> {
        if photo.meta.regions.iter().all(|r| self.people.in_step(r)) {
            return Vec::new();
        }
        let (id, in_library) = (photo.id, photo.in_library());
        let mut undo = Vec::new();
        keeping_baseline(photo, |p| undo = self.link_people(id, in_library, &mut p.meta.regions));
        undo
    }

    /// Whether a library photo other than `photo` has a face of person `id`.
    fn is_elsewhere(&self, id: PersonId, photo: PhotoId) -> bool {
        self.photos.values().any(|p| p.id != photo && p.in_library() && p.meta.regions.iter().any(|r| r.person == Some(id)))
    }

    /// Gives person `id` another name, in the table and on every face of theirs, in the library or not; the old name.
    fn respell(&mut self, id: PersonId, name: &str) -> String {
        let old = self.people.name(id).unwrap_or_default().to_string();
        self.people.put(id, name);
        let photos: Vec<PhotoId> = self.photos.values().filter(|p| p.meta.regions.iter().any(|r| r.person == Some(id))).map(|p| p.id).collect();
        for photo in photos {
            // (a photo listed a moment ago is there)
            let Ok(p) = self.photo_mut(photo) else { continue };
            keeping_baseline(p, |p| {
                for r in p.meta.regions.iter_mut().filter(|r| r.person == Some(id)) {
                    r.name = Some(name.trim().to_string());
                }
            });
            self.index.text_changed(photo, self.photos.get(&photo).map(|p| &**p));
        }
        old
    }

    /// `Op::RenamePerson`: its inverse.
    pub(crate) fn rename_person(&mut self, id: PersonId, name: &str) -> Result<Op> {
        if name.trim().is_empty() {
            return Err(CatalogError::Invalid("a person needs a name".into()));
        }
        if self.people.name(id).is_none() {
            return Err(CatalogError::Invalid(format!("no person {}", id.0)));
        }
        Ok(Op::RenamePerson { id, name: self.respell(id, name) })
    }

    /// Links every face to its person: what a snapshot from before the people table needs (nothing is reported then), and
    /// what puts a damaged one right. A face whose id is nobody's gives that person back their name, unless someone else has
    /// the name; a face with a name and no id, or with someone else's id, goes by its name; an id without a name goes.
    /// A person made here is spelled as the People view shows them: as on the first library photo, and only when no face has
    /// their name as in a rejection, a folder or a smart album. Those hold names in a snapshot from before the people table.
    pub(crate) fn repair_people(&mut self, changed: &mut Vec<String>) {
        let has_id = |who: &[PersonRef]| who.iter().any(|r| r.id().is_some());
        let older = self.people.is_unused()
            && !self.photos.values().any(|p| p.meta.regions.iter().any(|r| r.person.is_some() || has_id(&r.rejected)))
            && !self.person_folders.values().any(|f| has_id(&f.people))
            && !self.albums.values().filter_map(|a| a.smart.as_ref()).any(|f| f.holds_person_ids());
        let mut found = Vec::new();
        let names: Vec<(PersonId, String)> = self.people.list.iter().map(|(id, p)| (*id, p.name.clone())).collect();
        for (id, name) in names {
            if name.trim().is_empty() || !is_plausible(id) {
                self.people.remove(id);
                found.push(format!("person {} had no name or an impossible id: removed", id.0));
            } else if name.trim() != name {
                self.people.put(id, &name);
            }
        }
        let library_first = |photos: &BTreeMap<PhotoId, Arc<Photo>>, people: &People| -> Vec<PhotoId> {
            let wrong = |p: &&Arc<Photo>| p.meta.regions.iter().any(|r| !people.in_step(r));
            let (mut ids, rest): (Vec<_>, Vec<_>) = photos.values().filter(wrong).partition(|p| p.in_library());
            ids.extend(rest);
            ids.into_iter().map(|p| p.id).collect()
        };
        let wrong = library_first(&self.photos, &self.people);
        for r in wrong.iter().filter_map(|id| self.photos.get(id)).flat_map(|p| &p.meta.regions) {
            if let (Some(id), Some(name)) = (r.person, face_name(r))
                && is_plausible(id)
                && self.people.name(id).is_none()
                && self.people.find(name).is_none()
            {
                self.people.put(id, name);
                found.push(format!("person {} was missing: made again from a face", id.0));
            }
        }
        let past = self.people.list.keys().next_back().map_or(0, |id| id.0.saturating_add(1));
        if self.people.next < past || self.people.next > u64::MAX / 2 {
            self.people.next = past;
            found.push("the id for the next person was out of place: put past the ids in use".into());
        }
        let mut linked = 0usize;
        for id in &wrong {
            let Some(p) = self.photos.get_mut(id) else { continue };
            // (one that only waited for its person to be made again is right now)
            if p.meta.regions.iter().all(|r| self.people.name_in_step(r)) {
                continue;
            }
            let people = &mut self.people;
            keeping_baseline(Arc::make_mut(p), |p| {
                people.identify(&mut p.meta.regions);
                people.spell(&mut p.meta.regions);
            });
            linked += 1;
        }
        if linked > 0 {
            found.push(format!("{linked} photo(s) with faces that did not match the people: linked again by name"));
        }
        self.drop_missing_people(&mut found);
        let mut settled = 0usize;
        for id in &wrong {
            let Some(p) = self.photos.get_mut(id) else { continue };
            if p.meta.regions.iter().all(|r| self.people.in_step(r)) {
                continue;
            }
            let people = &mut self.people;
            keeping_baseline(Arc::make_mut(p), |p| people.settle_marks(&mut p.meta.regions));
            settled += 1;
        }
        if settled > 0 {
            found.push(format!("{settled} photo(s) with rejected names or marks that did not match the people: put right"));
        }
        for (id, f) in &mut self.person_folders {
            if !self.people.are_settled(&f.people) {
                self.people.settle(&mut f.people);
                found.push(format!("folder of people {id}: the people in it linked again"));
            }
            f.people.sort_unstable();
        }
        for (id, a) in &mut self.albums {
            if a.smart.as_deref_mut().is_some_and(|rules| self.people.link_rules(rules)) {
                self.plans = Default::default();
                found.push(format!("smart album {}: the people it asks for linked again", id.0));
            }
        }
        if !older {
            changed.append(&mut found);
        }
    }

    /// Takes the ids nobody has out of what faces rejected and out of the folders of people: nothing tells any more who they
    /// were. Reported, since the user loses a rejection or an arrangement by it. A smart album that asks for one may not go
    /// without the condition (it would hold every photo): it asks for a stand-in, someone new without faces called
    /// "Person 5", so it finds nothing for that condition until its rules are edited, and no later person gets into it.
    pub(crate) fn drop_missing_people(&mut self, changed: &mut Vec<String>) {
        let people = &self.people;
        let is_known = |r: &PersonRef| r.id().is_none_or(|id| people.list.contains_key(&id));
        let mut lost = 0usize;
        for p in self.photos.values_mut() {
            if p.meta.regions.iter().all(|r| r.rejected.iter().all(is_known)) {
                continue;
            }
            keeping_baseline(Arc::make_mut(p), |p| p.meta.regions.iter_mut().for_each(|r| r.rejected.retain(is_known)));
            lost += 1;
        }
        if lost > 0 {
            changed.push(format!("{lost} photo(s) with a face that rejected a person who is missing: that rejection removed"));
            // (photos may have moved in memory, see `Catalog::repair`)
            self.index = Default::default();
        }
        for (id, f) in &mut self.person_folders {
            let before = f.people.len();
            f.people.retain(is_known);
            if f.people.len() != before {
                changed.push(format!("folder of people {id}: {} person(s) who are missing left out", before - f.people.len()));
            }
        }
        let asked = self.albums.values().filter_map(|a| a.smart.as_ref()).flat_map(|f| f.people_meant()).filter(|who| !is_known(who));
        let missing: BTreeSet<PersonId> = asked.filter_map(|who| who.id()).collect();
        if missing.is_empty() {
            return;
        }
        let mut stand_ins = BTreeMap::new();
        for id in missing {
            let mut name = format!("Person {}", id.0);
            while self.people.find(&name).is_some() {
                name.push('?');
            }
            stand_ins.insert(id, self.people.make(&name));
        }
        for (id, a) in &mut self.albums {
            let Some(rules) = a.smart.as_deref_mut() else { continue };
            let mut found = false;
            rules.change_people(&mut |who| {
                let stand_in = who.id().and_then(|id| stand_ins.get(&id)).copied().map(PersonRef::Id);
                found |= stand_in.is_some();
                stand_in
            });
            if found {
                changed.push(format!("smart album {} ({}): asks for a person who is missing, and finds nobody for them", id.0, a.name));
            }
        }
        self.plans = Default::default();
    }
}
