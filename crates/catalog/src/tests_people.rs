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

/// What a snapshot holds of the catalog, so without what differs from one opening to the next (its revision).
pub(crate) fn saved(c: &Catalog) -> serde_json::Value {
    serde_json::to_value(c).unwrap()
}

pub(crate) fn assert_in_step(c: &Catalog) {
    for p in c.photos() {
        for r in &p.meta.regions {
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
    ];
    let state = |c: &Catalog| {
        assert_in_step(c);
        c.photos().map(|p| (**p).clone()).collect::<Vec<_>>()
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
    let bad = Op::Batch { ops: vec![edited(&c, 1, |r| r[1].name = Some("Nobody".into())), Op::RemovePhoto { id: PhotoId(99) }] };
    run(&mut c, bad);
    assert_eq!(c.person_named("Nobody"), None, "nothing is left of an edit that failed");
    let op = edited(&c, 1, |r| r[1].name = Some("Bo".into()));
    run(&mut c, op);
    run(&mut c, Op::RenamePerson { id: PersonId(2), name: "Bob".into() });
    run(&mut c, add(2, vec![face("BOB"), face("Cy")]));
    drop(j);
    assert!(!files.get(LOG).unwrap().is_empty());
    let (_, again, report) = Journal::open(Box::new(files)).unwrap();
    assert_eq!((report.failed, report.repaired.len()), (0, 0));
    assert_eq!(faces(&again, 2), [is(2, "Bob"), is(3, "Cy")]);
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
