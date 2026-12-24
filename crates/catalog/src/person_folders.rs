//! Folders the people named in the library are sorted into, one inside another if wanted (the sidebar's People section).
//!
//! A folder holds the ids of people ([`crate::people`]). Someone in no folder is at the top level. A person without faces
//! stays in their folder: undo, or naming a face again, brings them back to where they were.

use std::collections::{BTreeMap, HashSet};

use lightcraft_meta::{PersonId, PersonRef};
use serde::{Deserialize, Serialize};

use crate::{Catalog, CatalogError, Result};

/// A folder of people.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PersonFolder {
    pub name: String,
    /// The folder it is in (`None`: the top level).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<u64>,
    /// The people directly in it, in the order of their ids ([`Catalog::people_in_folder`] has their names).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub people: Vec<PersonRef>,
}

/// What a person's name is compared by.
pub fn person_key(name: &str) -> String {
    name.trim().to_lowercase()
}

/// Whether `id` is `above` or a folder somewhere inside it.
fn is_within(folders: &BTreeMap<u64, PersonFolder>, id: u64, above: u64) -> bool {
    let mut seen = HashSet::new();
    let mut cur = Some(id);
    while let Some(c) = cur.filter(|c| seen.insert(*c)) {
        if c == above {
            return true;
        }
        cur = folders.get(&c).and_then(|f| f.parent);
    }
    false
}

impl Catalog {
    /// The folders of people, by id.
    pub fn person_folders(&self) -> &BTreeMap<u64, PersonFolder> {
        &self.person_folders
    }

    /// The people directly in the folder with their names, by name.
    pub fn people_in_folder(&self, folder: &PersonFolder) -> Vec<(PersonId, &str)> {
        let mut out: Vec<_> = folder.people.iter().filter_map(PersonRef::id).filter_map(|id| Some((id, self.person_name(id)?))).collect();
        out.sort_by_key(|(id, name)| (person_key(name), *id));
        out
    }

    /// The folder of people that `person` is directly in.
    pub fn folder_of_person(&self, person: PersonId) -> Option<u64> {
        self.person_folders.iter().find(|(_, f)| f.people.contains(&person.into())).map(|(id, _)| *id)
    }

    /// Whether the folder of people `id` is `above` or inside it.
    pub fn person_folder_within(&self, id: u64, above: u64) -> bool {
        is_within(&self.person_folders, id, above)
    }

    /// Puts, changes or (`None`) removes a folder; what was there before.
    pub(crate) fn set_person_folder(&mut self, id: u64, folder: Option<PersonFolder>) -> Result<Option<PersonFolder>> {
        let Some(mut folder) = folder else {
            if self.person_folders.values().any(|f| f.parent == Some(id)) {
                return Err(CatalogError::Invalid("the folder still holds folders".into()));
            }
            return Ok(self.person_folders.remove(&id));
        };
        if folder.name.trim().is_empty() {
            return Err(CatalogError::Invalid("a folder needs a name".into()));
        }
        if let Some(parent) = folder.parent {
            if !self.person_folders.contains_key(&parent) {
                return Err(CatalogError::Invalid(format!("no folder of people {parent}")));
            }
            if is_within(&self.person_folders, parent, id) {
                return Err(CatalogError::Invalid("a folder can't go inside itself".into()));
            }
        }
        self.people.settle(&mut folder.people);
        folder.people.sort_unstable();
        Ok(self.person_folders.insert(id, folder))
    }

    /// Takes folders whose parent is missing, or that are inside themselves, to the top level (see [`Catalog::repair`]).
    pub(crate) fn repair_person_folders(&mut self, changed: &mut Vec<String>) {
        let ids: Vec<u64> = self.person_folders.keys().copied().collect();
        for id in ids {
            let Some(parent) = self.person_folders.get(&id).and_then(|f| f.parent) else { continue };
            if self.person_folders.contains_key(&parent) && !is_within(&self.person_folders, parent, id) {
                continue;
            }
            if let Some(f) = self.person_folders.get_mut(&id) {
                changed.push(format!("folder of people {id}: its folder {parent} is missing or inside it: moved to the top level"));
                f.parent = None;
            }
        }
    }
}
