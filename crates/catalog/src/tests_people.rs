//! The people table: every named face has the id of a person here and their name, whichever way it got into the catalog.

use lightcraft_meta::{Region, RegionKind};

use crate::journal::LOG;
use crate::*;

fn face(name: &str) -> Region {
    Region { name: Some(name.into()), ..Default::default() }
}

fn photo(id: u64, regions: Vec<Region>) -> Box<Photo> {
    let mut p = Photo::new(PhotoId(id), Source::File { path: format!("/p/{id}.jpg") }, &format!("{id}.jpg"), "JPEG", 60, 40, "2026-01-01");
    p.meta.regions = regions;
    Box::new(p)
}

fn add(id: u64, regions: Vec<Region>) -> Op {
    Op::AddPhoto { photo: photo(id, regions) }
}

/// Photo `id` with `edit` made to its regions, as a command makes it.
fn edited(c: &Catalog, id: u64, edit: impl FnOnce(&mut Vec<Region>)) -> Op {
    let mut meta = c.photo(PhotoId(id)).unwrap().meta.clone();
    edit(&mut meta.regions);
    Op::SetMeta { id: PhotoId(id), meta: Box::new(meta) }
}

/// The faces of photo `id` as (person, name); panics when any photo of the catalog is out of step.
fn faces(c: &Catalog, id: u64) -> Vec<(Option<u64>, Option<String>)> {
    assert_in_step(c);
    c.photo(PhotoId(id)).unwrap().meta.regions.iter().map(|r| (r.person.map(|p| p.0), r.name.clone())).collect()
}

/// [`face`] that is not `names`.
fn not(face: Region, names: &[&str]) -> Region {
    Region { rejected: names.iter().map(|n| PersonRef::from(*n)).collect(), ..face }
}

/// Whom each face of photo `id` rejected.
fn rejected(c: &Catalog, id: u64) -> Vec<Vec<String>> {
    assert_in_step(c);
    c.photo(PhotoId(id)).unwrap().meta.regions.iter().map(|r| c.rejected_names(r)).collect()
}

fn folder(id: u64, people: &[&str]) -> Op {
    let people = people.iter().map(|n| PersonRef::from(*n)).collect();
    Op::SetPersonFolder { id, folder: Some(PersonFolder { name: format!("F{id}"), parent: None, people }) }
}

/// What a snapshot holds of the catalog, so without what differs from one opening to the next (its revision).
pub(crate) fn saved(c: &Catalog) -> serde_json::Value {
    serde_json::to_value(c).unwrap()
}

pub(crate) fn assert_in_step(c: &Catalog) {
    let assert_people = |who: &[PersonRef], of: &str| {
        let ids: std::collections::BTreeSet<PersonId> = who.iter().filter_map(PersonRef::id).collect();
        assert_eq!(ids.len(), who.len(), "{of}: ids, each once: {who:?}");
        assert!(ids.iter().all(|id| c.person_name(*id).is_some()), "{of}: people of the library: {who:?}");
    };
    c.person_folders().iter().for_each(|(id, f)| assert_people(&f.people, &format!("folder {id}")));
    for p in c.photos() {
        for r in &p.meta.regions {
            assert_people(&r.rejected, &format!("photo {}", p.id.0));
            assert!(!r.person.is_some_and(|id| r.rejects(id)), "photo {}: rejects who it is: {r:?}", p.id.0);
            let named = r.kind == RegionKind::Face && r.name.as_deref().is_some_and(|n| !n.trim().is_empty());
            assert_eq!(r.person.is_some(), named, "photo {}: {r:?}", p.id.0);
            if let Some(id) = r.person {
                assert_eq!(c.person_name(id), r.name.as_deref(), "photo {}: {r:?}", p.id.0);
            }
        }
    }
}

fn is(id: u64, name: &str) -> (Option<u64>, Option<String>) {
    (Some(id), Some(name.into()))
}

#[test]
fn faces_that_come_with_a_photo_are_linked_by_name() {
    let mut c = Catalog::new();
    let pet = Region { kind: RegionKind::Pet, ..face("Ann") };
    c.apply(add(1, vec![face("Ann"), face(" Bo "), Region::default(), face("  "), pet])).unwrap();
    // an id from somewhere else says nothing: the name decides
    c.apply(add(2, vec![Region { person: Some(PersonId(2)), ..face("ANN") }, Region { person: Some(PersonId(70)), ..face("Cy") }])).unwrap();
    let one = faces(&c, 1);
    assert_eq!(one[..2], [is(1, "Ann"), is(2, "Bo")]);
    assert!(one[2..].iter().all(|(person, _)| person.is_none()), "no name, a blank one, a pet: {one:?}");
    assert_eq!(faces(&c, 2), [is(1, "Ann"), is(3, "Cy")]);
}

#[test]
fn a_person_whose_last_face_goes_stays_and_returns_with_the_name() {
    let mut c = Catalog::new();
    c.apply(add(1, vec![face("Ann")])).unwrap();
    // (a command that clears or changes a name says nothing of the id)
    c.apply(edited(&c, 1, |r| r[0].name = None)).unwrap();
    assert_eq!(faces(&c, 1), [(None, None)]);
    assert!(c.people().is_empty(), "unseen");
    assert_eq!(c.person_name(PersonId(1)), Some("Ann"), "but there");
    c.apply(edited(&c, 1, |r| r[0].name = Some("Bo".into()))).unwrap();
    c.apply(edited(&c, 1, |r| r[0].name = Some("ann".into()))).unwrap();
    assert_eq!(faces(&c, 1), [is(1, "ann")], "the same person, spelled as typed: nobody else has the old spelling");
    assert_eq!(c.known_people().count(), 2);
}

/// A name in a rejection or a folder is a person, who is made when nobody has it, and is the one a face gets the name of later.
#[test]
fn rejected_names_and_names_in_folders_become_people() {
    let mut c = Catalog::new();
    c.apply(add(1, vec![not(Region::default(), &["bo", "Zed", " BO ", " "]), not(face("Ann"), &["ANN", "Bo"]), face("Bo")])).unwrap();
    assert_eq!(rejected(&c, 1), [vec!["Bo", "Zed"], vec!["Bo"], vec![]], "each once, spelled as on the face, and never who the face is");
    c.apply(folder(1, &["Yan", "bo", "Bo"])).unwrap();
    let in_folder = |c: &Catalog| c.people_in_folder(&c.person_folders()[&1]).into_iter().map(|(_, n)| n.to_string()).collect::<Vec<_>>();
    assert_eq!(in_folder(&c), ["Bo", "Yan"]);
    assert_eq!(c.people().len(), 2, "nobody sees Zed and Yan");

    let [zed, yan] = ["zed", "yan"].map(|n| c.person_named(n).unwrap());
    c.apply(add(2, vec![face("ZED"), face("yan")])).unwrap();
    assert_eq!(faces(&c, 2), [is(zed.0, "ZED"), is(yan.0, "yan")]);
    assert_eq!((rejected(&c, 1)[0].clone(), in_folder(&c)), (vec!["Bo".to_string(), "ZED".to_string()], vec!["Bo".to_string(), "yan".to_string()]));
    // the name wins over a rejection of it
    c.apply(edited(&c, 1, |r| r[0].name = Some("zed".into()))).unwrap();
    assert_eq!(rejected(&c, 1)[0], ["Bo"]);
}

#[test]
fn undo_and_redo_keep_ids_and_names_in_step() {
    let mut c = Catalog::new();
    c.apply(add(1, vec![face("Ann"), Region::default()])).unwrap();
    c.apply(add(2, vec![face("Bo")])).unwrap();
    let steps: Vec<Box<dyn Fn(&Catalog) -> Op>> = vec![
        Box::new(|c| edited(c, 1, |r| r[1].name = Some("bo".into()))),
        Box::new(|c| edited(c, 1, |r| r[0].name = Some("Cy".into()))),
        Box::new(|_| Op::RenamePerson { id: PersonId(2), name: "Bob".into() }),
        // the only face of someone, spelled otherwise
        Box::new(|c| edited(c, 1, |r| r[0].name = Some("CY".into()))),
        Box::new(|_| Op::RemovePhoto { id: PhotoId(2) }),
        Box::new(|_| add(3, vec![face("BOB"), face("Di")])),
        // combining
        Box::new(|c| Op::Batch { ops: vec![edited(c, 1, |r| r[1].name = Some("Di".into())), edited(c, 3, |r| r[0].name = Some("di".into()))] }),
        // rejecting someone known and someone new, then being the one rejected
        Box::new(|c| edited(c, 3, |r| r[1].rejected = vec!["cy".into(), "Ed".into()])),
        Box::new(|c| edited(c, 3, |r| r[1].name = Some("ED".into()))),
        Box::new(|_| folder(1, &["Flo", "Di"])),
        Box::new(|_| Op::RenamePerson { id: PersonId(4), name: "Dina".into() }),
        Box::new(|_| folder(1, &["ed"])),
    ];
    let state = |c: &Catalog| {
        assert_in_step(c);
        (c.photos().map(|p| (**p).clone()).collect::<Vec<_>>(), c.person_folders().clone())
    };
    let (mut undo, mut states) = (Vec::new(), vec![state(&c)]);
    for step in &steps {
        let op = step(&c);
        undo.push(c.apply(op).unwrap());
        states.push(state(&c));
    }
    for _ in 0..2 {
        let mut redo = Vec::new();
        for (i, op) in std::mem::take(&mut undo).into_iter().enumerate().rev() {
            redo.push(c.apply(op).unwrap());
            assert_eq!(state(&c), states[i], "undo of step {i}");
        }
        for (i, op) in redo.into_iter().rev().enumerate() {
            undo.push(c.apply(op).unwrap());
            assert_eq!(state(&c), states[i + 1], "redo of step {i}");
        }
    }
}

#[test]
fn a_renamed_person_keeps_the_id_on_every_face_deleted_photos_too() {
    let mut c = Catalog::new();
    c.apply(add(1, vec![face("Ann"), face("Bo")])).unwrap();
    c.apply(add(2, vec![face("Ann")])).unwrap();
    c.apply(Op::SetDeleted { id: PhotoId(2), deleted: true }).unwrap();
    c.apply(Op::RenamePerson { id: PersonId(1), name: " Ada ".into() }).unwrap();
    assert_eq!((faces(&c, 1), faces(&c, 2)), (vec![is(1, "Ada"), is(2, "Bo")], vec![is(1, "Ada")]));
    assert_eq!((c.person_named("ADA"), c.person_named("Ann")), (Some(PersonId(1)), None));
    let found = |text: &str| c.query(&Filter { text: text.into(), ..Default::default() }, &Sort::default());
    assert_eq!((found("ada"), found("ann")), (vec![PhotoId(1)], vec![]), "the search follows");
    let before = c.clone();
    assert!(c.apply(Op::RenamePerson { id: PersonId(1), name: "  ".into() }).is_err());
    assert!(c.apply(Op::RenamePerson { id: PersonId(9), name: "Cy".into() }).is_err());
    assert_eq!(c, before);
}

/// The log holds the ops as they were asked for, so a replay has to give everyone the id they got: also after an edit that
/// failed, which the log does not hold.
#[test]
fn replaying_the_journal_gives_everyone_the_same_id() {
    let files = MemStore::new();
    let (mut j, mut c, _) = Journal::open(Box::new(files.clone())).unwrap();
    let mut run = |c: &mut Catalog, op: Op| {
        if c.apply(op.clone()).is_ok() {
            j.append(&[op]).unwrap();
        }
    };
    run(&mut c, add(1, vec![face("Ann"), Region::default()]));
    let bad = |c: &Catalog| {
        let edit = edited(c, 1, |r| r[1] = not(face("Nobody"), &["No One"]));
        Op::Batch { ops: vec![edit, folder(1, &["None"]), Op::RemovePhoto { id: PhotoId(99) }] }
    };
    let op = bad(&c);
    run(&mut c, op);
    assert_eq!(c.known_people().count(), 1, "nothing is left of an edit that failed");
    let op = edited(&c, 1, |r| r[1].name = Some("Bo".into()));
    run(&mut c, op);
    run(&mut c, Op::RenamePerson { id: PersonId(2), name: "Bob".into() });
    run(&mut c, add(2, vec![face("BOB"), face("Cy")]));
    let op = edited(&c, 2, |r| r[1].rejected = vec!["Di".into(), "Ann".into()]);
    run(&mut c, op);
    let op = bad(&c);
    run(&mut c, op);
    run(&mut c, folder(1, &["Ed", "Di"]));
    // (this one holds ids already, as an undo does)
    let op = edited(&c, 2, |r| r[1].name = Some("Flo".into()));
    run(&mut c, op);
    drop(j);
    assert!(!files.get(LOG).unwrap().is_empty());
    let (_, again, report) = Journal::open(Box::new(files)).unwrap();
    assert_eq!((report.failed, report.repaired.len()), (0, 0));
    assert_eq!(faces(&again, 2), [is(2, "Bob"), is(6, "Flo")]);
    assert_eq!((again.person_named("Di"), again.person_named("Ed")), (Some(PersonId(4)), Some(PersonId(5))));
    assert_eq!(saved(&again), saved(&c));
}

/// Ids and a person's new name are no edit of a file someone only browsed.
#[test]
fn a_browsed_photo_with_a_name_in_it_stays_untouched() {
    let mut c = Catalog::new();
    let mut p = photo(1, vec![face("Ann")]);
    p.local = true;
    p.set_local_baseline();
    c.apply(Op::AddPhoto { photo: p }).unwrap();
    assert!(c.photo(PhotoId(1)).unwrap().untouched_local());
    c.apply(Op::RenamePerson { id: PersonId(1), name: "Ada".into() }).unwrap();
    assert_eq!(faces(&c, 1), [is(1, "Ada")]);
    assert!(c.photo(PhotoId(1)).unwrap().untouched_local());
}
