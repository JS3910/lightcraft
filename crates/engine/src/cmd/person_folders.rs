//! Folders of people (`people.*Folder*`): the people named in the library sorted into folders, each person in one at most.

use std::collections::{BTreeMap, BTreeSet};

use lightcraft_catalog::person_folders::person_key;
use lightcraft_catalog::{Catalog, Op, PersonFolder, PersonId, PersonRef};
use serde_json::{Value, json};

use super::face_recognize::name_value;
use super::person_ref::by_name;
use super::{CommandSpec, bad, cmd};
use crate::{Result, Session};

type Folders = BTreeMap<u64, PersonFolder>;

/// The ops that make the catalog's folders of people `next`.
fn ops_to(cat: &Catalog, next: &Folders) -> Vec<Op> {
    let now = cat.person_folders();
    let changed = next.iter().filter(|(id, f)| now.get(id) != Some(f)).map(|(id, f)| Op::SetPersonFolder { id: *id, folder: Some(f.clone()) });
    // (last, when nothing is inside them any more)
    let gone = now.keys().filter(|id| !next.contains_key(id)).map(|id| Op::SetPersonFolder { id: *id, folder: None });
    changed.chain(gone).collect()
}

/// The ops that keep the folders right when the faces of `from` go over to `to`. `merged`: `to` had faces already, and stays
/// where they are, taking `from`'s folder only when they are in none.
pub(super) fn combine_ops(cat: &Catalog, from: PersonId, to: PersonId, merged: bool) -> Vec<Op> {
    let Some(old) = cat.folder_of_person(from) else { return Vec::new() };
    let target = if merged { cat.folder_of_person(to).unwrap_or(old) } else { old };
    let mut next = cat.person_folders().clone();
    move_people(&mut next, &[from.into()], None);
    move_people(&mut next, &[to.into()], Some(target));
    ops_to(cat, &next)
}

/// Takes `people` out of the folders they are in and puts them in `folder` (`None`: in none).
fn move_people(folders: &mut Folders, people: &[PersonRef], folder: Option<u64>) {
    for f in folders.values_mut() {
        f.people.retain(|p| !people.contains(p));
    }
    if let Some(f) = folder.and_then(|id| folders.get_mut(&id)) {
        f.people.extend_from_slice(people);
        // (as the catalog keeps them, so that a move to where someone is changes nothing)
        f.people.sort_unstable();
    }
}

fn save(s: &mut Session, label: &str, next: &Folders) -> Result<usize> {
    let ops = ops_to(&s.catalog, next);
    let changed = ops.len();
    if changed > 0 {
        s.prepare_people_save(&ops)?;
        s.commit(label, Op::Batch { ops })?;
    }
    Ok(changed)
}

/// The folder `key` names; an error when there is none of that id.
fn folder_at(s: &Session, p: &Value, key: &str, c: &str) -> Result<Option<u64>> {
    match p.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_u64()
            .filter(|id| s.catalog.person_folders().contains_key(id))
            .map(Some)
            .ok_or_else(|| bad(c, format!("`{key}`: no folder of people {v}"))),
    }
}

fn folder_id(s: &Session, p: &Value, c: &str) -> Result<u64> {
    folder_at(s, p, "id", c)?.ok_or_else(|| bad(c, "missing `id`"))
}

/// The people in `names` (or `personIds`), each once; an error for a name nobody has on a face.
fn people_named(s: &Session, p: &Value, c: &str) -> Result<Vec<PersonRef>> {
    let p = by_name(&s.catalog, c, p, &[("personIds", "names")])?;
    let list = match p.get("names") {
        None | Some(Value::Null) => return Ok(Vec::new()),
        Some(v) => v.as_array().ok_or_else(|| bad(c, "`names` must be a list of names"))?,
    };
    let known: BTreeSet<String> = s.catalog.people().into_iter().map(|k| person_key(&k.name)).collect();
    let mut out: Vec<PersonRef> = Vec::new();
    for v in list {
        let name = v.as_str().ok_or_else(|| bad(c, "`names` must be a list of names"))?;
        let found = s.catalog.person_named(name).filter(|_| known.contains(&person_key(name)));
        let found = found.ok_or_else(|| bad(c, format!("no person named {name}")))?.into();
        if !out.contains(&found) {
            out.push(found);
        }
    }
    Ok(out)
}

fn list(s: &mut Session, _: &Value) -> Result<Value> {
    let folders: Vec<Value> = s
        .catalog
        .person_folders()
        .iter()
        .map(|(id, f)| {
            let (ids, names): (Vec<u64>, Vec<&str>) = s.catalog.people_in_folder(f).into_iter().map(|(id, name)| (id.0, name)).unzip();
            json!({"id": id, "name": f.name, "parent": f.parent, "people": names, "personIds": ids})
        })
        .collect();
    Ok(json!({"folders": folders}))
}

fn create(s: &mut Session, p: &Value) -> Result<Value> {
    const C: &str = "people.createFolder";
    let name = name_value(p.get("name"), C)?.ok_or_else(|| bad(C, "missing `name`"))?;
    let parent = folder_at(s, p, "parent", C)?;
    let names = people_named(s, p, C)?;
    let mut next = s.catalog.person_folders().clone();
    let id = next.keys().next_back().map_or(1, |last| last.saturating_add(1));
    if next.contains_key(&id) {
        return Err(bad(C, "no more folders can be made"));
    }
    next.insert(id, PersonFolder { name, parent, people: Vec::new() });
    move_people(&mut next, &names, Some(id));
    save(s, "Create Folder", &next)?;
    Ok(json!({"id": id}))
}

fn rename(s: &mut Session, p: &Value) -> Result<Value> {
    const C: &str = "people.renameFolder";
    let id = folder_id(s, p, C)?;
    let name = name_value(p.get("name"), C)?.ok_or_else(|| bad(C, "missing `name`"))?;
    let mut next = s.catalog.person_folders().clone();
    if let Some(f) = next.get_mut(&id) {
        f.name = name;
    }
    Ok(json!({"changed": save(s, "Rename Folder", &next)?}))
}

fn delete(s: &mut Session, p: &Value) -> Result<Value> {
    const C: &str = "people.deleteFolder";
    let id = folder_id(s, p, C)?;
    let mut next = s.catalog.person_folders().clone();
    let gone = next.remove(&id).unwrap_or_default();
    for f in next.values_mut().filter(|f| f.parent == Some(id)) {
        f.parent = gone.parent;
    }
    move_people(&mut next, &gone.people, gone.parent);
    save(s, "Delete Folder", &next)?;
    Ok(json!({"people": gone.people.len()}))
}

fn move_folder(s: &mut Session, p: &Value) -> Result<Value> {
    const C: &str = "people.moveFolder";
    let id = folder_id(s, p, C)?;
    let parent = folder_at(s, p, "parent", C)?;
    if parent.is_some_and(|parent| s.catalog.person_folder_within(parent, id)) {
        return Err(bad(C, "a folder can't go inside itself"));
    }
    let mut next = s.catalog.person_folders().clone();
    if let Some(f) = next.get_mut(&id) {
        f.parent = parent;
    }
    Ok(json!({"changed": save(s, "Move Folder", &next)?}))
}

fn move_to(s: &mut Session, p: &Value) -> Result<Value> {
    const C: &str = "people.moveToFolder";
    let folder = folder_at(s, p, "folder", C)?;
    let names = people_named(s, p, C)?;
    if names.is_empty() {
        return Err(bad(C, "`names` names nobody"));
    }
    let mut next = s.catalog.person_folders().clone();
    move_people(&mut next, &names, folder);
    Ok(json!({"changed": save(s, "Move People", &next)?}))
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        cmd!(
            read "people.folders",
            "Folders of People",
            [],
            None,
            "{} → {folders: [{id, name, parent: folderId|null, people: [name], personIds: [id]}]} — the folders the sidebar's People section sorts people into; `people` are those directly in the folder, by name, also someone who has no face at the moment (`personIds` their ids, in the same order), and someone listed in none is at the top level. To see a folder's photos, hand its people to `library.filter {people}`",
            super::always,
            list
        ),
        cmd!(
            "people.createFolder",
            "Create Folder of People",
            [],
            None,
            "{name, parent?: folderId|null, names?: [name], personIds?: [ids of people] instead of `names`} → {id} — a folder in the sidebar's People section, with these people moved into it; one undo step",
            super::always,
            create
        ),
        cmd!("people.renameFolder", "Rename Folder of People", [], None, "{id, name} → {changed}", super::always, rename),
        cmd!(
            "people.deleteFolder",
            "Delete Folder of People",
            [],
            None,
            "{id} → {people} — the people and folders in it move to the folder it was in, or to the top level; no name or photo changes. One undo step",
            super::always,
            delete
        ),
        cmd!(
            "people.moveFolder",
            "Move Folder of People",
            [],
            None,
            "{id, parent?: folderId|null} → {changed} — into another folder of people, or to the top level",
            super::always,
            move_folder
        ),
        cmd!(
            "people.moveToFolder",
            "Move People to Folder",
            [],
            None,
            "{names: [name], personIds?: [ids of people] instead of `names`, folder?: folderId|null} → {changed} — out of the folder each is in and into this one, or to the top level; a person is in one folder at most. One undo step",
            super::always,
            move_to
        ),
    ]
}
