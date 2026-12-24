//! A damaged or hand-edited snapshot that still parses is made to hold together on load
//! ([`Catalog::repair`]): found by fuzzing snapshots of a real library.

use crate::journal::SNAPSHOT;
use crate::*;

fn album(id: u64, parent: Option<u64>, folder: bool, photos: Vec<PhotoId>) -> Album {
    Album {
        id: AlbumId(id),
        name: format!("A{id}"),
        parent: parent.map(AlbumId),
        folder,
        photos,
        cover: None,
        smart: None,
        quick: false,
        order: None,
        photo_order: Vec::new(),
    }
}

/// A catalog of four photos, a stack of two, a folder with an album in it.
fn sound() -> (Catalog, Vec<PhotoId>) {
    let mut c = Catalog::new();
    let mut ids = Vec::new();
    for i in 0..4 {
        let id = c.alloc_photo_id();
        c.apply(Op::AddPhoto {
            photo: Box::new(Photo::new(id, Source::File { path: format!("/p/{i}.jpg") }, &format!("{i}.jpg"), "JPEG", 60, 40, "2026-01-01")),
        })
        .unwrap();
        ids.push(id);
    }
    let sid = c.alloc_stack_id();
    c.apply(Op::AddStack { stack: Stack { id: sid, photos: vec![ids[0], ids[1]], collapsed: true } }).unwrap();
    let (f, a) = (c.alloc_album_id(), c.alloc_album_id());
    c.apply(Op::AddAlbum { album: album(f.0, None, true, vec![]) }).unwrap();
    c.apply(Op::AddAlbum { album: album(a.0, Some(f.0), false, vec![ids[2]]) }).unwrap();
    (c, ids)
}

/// The snapshot file of `c` with `edit` applied to its JSON, loaded through the journal.
fn load_edited(c: &Catalog, edit: impl FnOnce(&mut serde_json::Value)) -> (Catalog, LoadReport) {
    let m = MemStore::new();
    let (mut j, _, _) = Journal::open(Box::new(m.clone())).unwrap();
    j.snapshot(c).unwrap();
    let mut v: serde_json::Value = serde_json::from_slice(&m.get(SNAPSHOT).unwrap()).unwrap();
    edit(&mut v["catalog"]);
    m.set(SNAPSHOT, serde_json::to_vec(&v).unwrap());
    drop(j);
    let (_, c, report) = Journal::open(Box::new(m)).unwrap();
    (c, report)
}

/// A stack whose `id` differs from the key it is filed under made `arrange_stacks` index the map
/// with an id it doesn't hold, which panics: the grid of any library with such a stack.
#[test]
fn a_stack_filed_under_another_id_is_arranged() {
    let (c, ids) = sound();
    let (c, report) = load_edited(&c, |v| {
        let key = v["stacks"].as_object().unwrap().keys().next().unwrap().clone();
        v["stacks"][&key]["id"] = 77.into();
    });
    assert!(report.repaired.iter().any(|r| r.contains("stack 77 was filed as")), "{:?}", report.repaired);
    assert_eq!(c.arrange_stacks(&ids), vec![ids[0], ids[2], ids[3]], "the collapsed stack shows its top");
    assert!(c.stacks().all(|s| c.stack_of(s.photos[0]).is_some_and(|t| t.id == s.id)));
}

/// Stacks of missing, repeated or too few photos (or one photo in two stacks) are put right: a
/// stack of none had no top (`photos[0]`).
#[test]
fn stacks_keep_only_photos_in_the_catalog() {
    let (c, ids) = sound();
    let (c, report) = load_edited(&c, |v| {
        let key = v["stacks"].as_object().unwrap().keys().next().unwrap().clone();
        v["stacks"][&key]["photos"] = serde_json::json!([ids[0].0, 999, ids[0].0, ids[1].0]);
        v["stacks"]["8"] = serde_json::json!({"id": 8, "photos": []});
        v["stacks"]["9"] = serde_json::json!({"id": 9, "photos": [ids[1].0, ids[3].0, ids[2].0]});
    });
    let stacks: Vec<(StackId, Vec<PhotoId>)> = c.stacks().map(|s| (s.id, s.photos.clone())).collect();
    assert_eq!(stacks.len(), 2, "{stacks:?} {:?}", report.repaired);
    assert_eq!(stacks[0].1, vec![ids[0], ids[1]], "missing and repeated photos left out");
    assert_eq!(stacks[1].1, vec![ids[3], ids[2]], "a photo already in a stack stays in the first");
    assert!(!c.arrange_stacks(&ids).is_empty());
}

/// Folders inside each other (a loop), or under an album or a missing folder, move to the top
/// level: walking up from them never ends otherwise, and moving any folder there hung.
#[test]
fn folder_loops_and_missing_parents_move_to_the_top() {
    let (c, _) = sound();
    let (mut c, report) = load_edited(&c, |v| {
        v["albums"]["10"] = serde_json::to_value(album(10, Some(11), true, vec![])).unwrap();
        v["albums"]["11"] = serde_json::to_value(album(11, Some(10), true, vec![])).unwrap();
        v["albums"]["12"] = serde_json::to_value(album(12, Some(12), true, vec![])).unwrap();
        v["albums"]["13"] = serde_json::to_value(album(13, Some(404), false, vec![])).unwrap();
    });
    assert!(!report.repaired.is_empty());
    for id in [10, 11, 12, 13] {
        let a = c.album(AlbumId(id)).unwrap();
        assert!(
            a.parent.is_none() || a.parent.is_some_and(|p| c.album(p).is_some_and(|f| f.folder && f.parent.is_none())),
            "album {id}: {:?}",
            a.parent
        );
    }
    // moving a folder around terminates either way
    let _ = c.apply(Op::MoveAlbum { id: AlbumId(10), parent: Some(AlbumId(11)) });
    let _ = c.apply(Op::MoveAlbum { id: AlbumId(11), parent: Some(AlbumId(10)) });
}

/// Check the postcondition needed by every consumer that follows parent folders. This inspects
/// the repaired catalog, not its cache or a second implementation of the repair algorithm.
fn assert_all_album_chains_reach_roots(c: &Catalog) {
    for album in c.albums.values() {
        let mut seen = std::collections::HashSet::new();
        let mut current = album;
        while let Some(parent) = current.parent {
            assert!(seen.insert(current.id), "album {} still reaches a cycle", album.id.0);
            current = c.albums.get(&parent).expect("every retained parent exists");
            assert!(current.folder, "every retained parent is a folder");
        }
    }
}

#[test]
fn a_child_visited_before_a_folder_cycle_keeps_its_content_and_gets_a_rooted_chain() {
    let (c, ids) = sound();
    let (mut c, report) = load_edited(&c, |v| {
        // BTreeMap order visits10 first: cached Bad11/12 used to be skipped without repair.
        v["albums"]["10"] = serde_json::to_value(album(10, Some(11), false, vec![ids[2]])).unwrap();
        v["albums"]["11"] = serde_json::to_value(album(11, Some(12), true, vec![])).unwrap();
        v["albums"]["12"] = serde_json::to_value(album(12, Some(11), true, vec![])).unwrap();
    });
    assert_all_album_chains_reach_roots(&c);
    assert_eq!(c.album(AlbumId(10)).unwrap().parent, Some(AlbumId(11)), "the child remains in its actual folder");
    assert_eq!(c.album(AlbumId(10)).unwrap().photos, vec![ids[2]], "repair preserves the child's photos");
    assert_eq!(c.album(AlbumId(11)).unwrap().parent, None, "one cycle edge is repaired");
    assert_eq!(c.album(AlbumId(12)).unwrap().parent, Some(AlbumId(11)), "the other folder edge is retained");
    assert!(report.repaired.iter().any(|message| message.starts_with("album 11:")), "{:?}", report.repaired);
    assert!(c.repair().is_empty(), "a second repair is idempotent");
}

#[test]
fn a_child_visited_before_a_folder_with_a_missing_parent_does_not_hide_the_bad_ancestor() {
    let (c, ids) = sound();
    let (mut c, report) = load_edited(&c, |v| {
        v["albums"]["10"] = serde_json::to_value(album(10, Some(11), false, vec![ids[2]])).unwrap();
        v["albums"]["11"] = serde_json::to_value(album(11, Some(999), true, vec![])).unwrap();
    });
    assert_all_album_chains_reach_roots(&c);
    assert_eq!(c.album(AlbumId(10)).unwrap().parent, Some(AlbumId(11)));
    assert_eq!(c.album(AlbumId(10)).unwrap().photos, vec![ids[2]]);
    assert_eq!(c.album(AlbumId(11)).unwrap().parent, None, "repair the missing-parent edge itself");
    assert!(report.repaired.iter().any(|message| message.starts_with("album 11:")), "{:?}", report.repaired);
    assert!(c.repair().is_empty());
}

#[test]
fn a_long_valid_folder_chain_is_retained_when_its_child_is_visited_first() {
    let (c, ids) = sound();
    let (mut c, report) = load_edited(&c, |v| {
        v["albums"]["10"] = serde_json::to_value(album(10, Some(100), false, vec![ids[2]])).unwrap();
        for id in 100..612 {
            v["albums"][id.to_string()] = serde_json::to_value(album(id, Some(id + 1), true, vec![])).unwrap();
        }
        v["albums"]["612"] = serde_json::to_value(album(612, None, true, vec![])).unwrap();
    });
    assert_all_album_chains_reach_roots(&c);
    assert_eq!(c.album(AlbumId(10)).unwrap().parent, Some(AlbumId(100)));
    assert_eq!(c.album(AlbumId(10)).unwrap().photos, vec![ids[2]]);
    for id in 100..612 {
        assert_eq!(c.album(AlbumId(id)).unwrap().parent, Some(AlbumId(id + 1)), "valid edge{id} remains");
    }
    assert_eq!(c.album(AlbumId(612)).unwrap().parent, None);
    assert!(!report.repaired.iter().any(|message| message.starts_with("album ")), "valid parents must not be repaired: {:?}", report.repaired);
    assert!(c.repair().is_empty());
}

#[test]
fn folders_of_people_that_loop_or_lost_their_parent_move_to_the_top() {
    let (mut c, _) = sound();
    let folder = |parent| Some(PersonFolder { name: "F".into(), parent, people: vec!["Ann".into()] });
    for (id, parent) in [(1, None), (2, Some(1)), (3, Some(2)), (4, Some(3))] {
        c.apply(Op::SetPersonFolder { id, folder: folder(parent) }).unwrap();
    }
    let (fixed, report) = load_edited(&c, |v| {
        v["person_folders"]["1"]["parent"] = serde_json::json!(2);
        v["person_folders"]["4"]["parent"] = serde_json::json!(99);
    });
    let parents: Vec<_> = fixed.person_folders().values().map(|f| f.parent).collect();
    assert_eq!(parents, [None, Some(1), Some(2), None]);
    assert_eq!(report.repaired.len(), 2, "{:?}", report.repaired);
}

/// Id counters left at the top (or behind the ids in use) by a damaged file: allocating no longer
/// overflows (a panic in debug builds) and never hands out an id already in use.
#[test]
fn id_counters_are_moved_past_the_ids_in_use() {
    let (c, ids) = sound();
    let (mut c, report) = load_edited(&c, |v| {
        v["next_photo"] = 1.into();
        v["next_album"] = 1.into();
        v["next_stack"] = 1.into();
    });
    assert!(report.repaired.iter().any(|r| r.contains("id counters")), "{:?}", report.repaired);
    assert!(c.alloc_photo_id().0 > ids[3].0);
    let (mut c, _) = load_edited(&c, |v| v["next_photo"] = u64::MAX.into());
    assert_eq!((c.alloc_photo_id().0, c.alloc_photo_id().0), (u64::MAX, u64::MAX), "saturates");
    let p = Photo::new(PhotoId(u64::MAX), Source::Demo { scene: 1 }, "a", "JPEG", 1, 1, "t");
    c.apply(Op::AddPhoto { photo: Box::new(p.clone()) }).unwrap();
    assert!(c.apply(Op::AddPhoto { photo: Box::new(p) }).is_err(), "the id is taken: refused, not overwritten");
}

/// History was bounded only where an edit adds a step, so a snapshot holding more steps kept
/// every one in memory on each load (#2579). The newest are kept and the cursor stays on its step.
#[test]
fn history_beyond_the_limit_is_trimmed_on_load() {
    let (mut c, ids) = sound();
    let extra = HISTORY_LIMIT * 5;
    let step = HistoryStep { label: "s0".into(), settings: std::sync::Arc::new(lightcraft_develop::DevelopSettings::default()), start: false };
    c.apply(Op::PushHistory { id: ids[0], step }).unwrap();
    c.apply(Op::SetHistoryCursor { id: ids[0], cursor: Some(extra - 3) }).unwrap();
    let (loaded, report) = load_edited(&c, |v| {
        let history = &mut v["photos"][ids[0].0.to_string()]["history"];
        let one = history[0].clone();
        *history = (0..extra)
            .map(|i| {
                let mut s = one.clone();
                s["label"] = format!("s{i}").into();
                s
            })
            .collect();
    });
    let p = loaded.photo(ids[0]).unwrap();
    assert_eq!(p.history.len(), HISTORY_LIMIT);
    assert_eq!(p.history[0].label, format!("s{}", extra - HISTORY_LIMIT));
    assert_eq!(p.history_index().map(|i| p.history[i].label.clone()), Some(format!("s{}", extra - 3)));
    assert_eq!(report.repaired.len(), 1, "{:?}", report.repaired);
}

/// A sound catalog loads unchanged.
#[test]
fn a_sound_snapshot_needs_no_repair() {
    let (c, _) = sound();
    let (loaded, report) = load_edited(&c, |_| {});
    assert!(report.repaired.is_empty(), "{:?}", report.repaired);
    assert_eq!(loaded.to_snapshot(), c.to_snapshot());
}

/// Found by fuzzing: an album filed under one id but naming another (here: the folder's) put
/// itself inside itself, and listing the folder tree overflowed the stack (an abort, which no
/// panic guard catches, every time the library opened).
#[test]
fn an_album_filed_under_another_id_gets_its_own() {
    let (c, _) = sound();
    let folder = c.albums().find(|a| a.folder).unwrap().id;
    let inner = c.albums().find(|a| !a.folder).unwrap().id;
    let (c, report) = load_edited(&c, |v| v["albums"][inner.0.to_string()]["id"] = folder.0.into());
    assert!(report.repaired.iter().any(|r| r.contains(&format!("album {} was filed as {}", folder.0, inner.0))), "{:?}", report.repaired);
    let a = c.album(inner).unwrap();
    assert_eq!((a.id, a.parent), (inner, Some(folder)));
    assert_eq!(c.album_children(Some(folder)).iter().map(|a| a.id).collect::<Vec<_>>(), vec![inner]);
}

/// What was worked out from the albums (whether rules may be tested cheapest first) is worked out
/// again when a repair changes the albums.
#[test]
fn a_repair_forgets_what_was_worked_out_from_the_albums() {
    let (mut c, _) = sound();
    let smart = c.alloc_album_id();
    c.apply(Op::AddAlbum { album: Album { smart: Some(Box::default()), ..album(smart.0, None, false, vec![]) } }).unwrap();
    assert!(!c.keeps_written_order(), "worked out, and remembered");
    // damaged outside `apply`: the smart album tests itself, and an album is filed under another id
    let rules: Filter =
        serde_json::from_value(serde_json::json!({"ruleSet": {"match": "all", "rules": [{"field": "album", "op": "is", "value": smart.0}]}}))
            .unwrap();
    if let Some(a) = c.albums.get_mut(&smart) {
        a.smart = Some(Box::new(rules));
    }
    let inner = c.albums().find(|a| !a.folder && a.smart.is_none()).unwrap().id;
    if let Some(mut a) = c.albums.remove(&inner) {
        a.id = AlbumId(900);
        c.albums.insert(inner, a);
    }
    assert!(!c.repair().is_empty());
    assert!(c.keeps_written_order(), "the loop the repair left is seen");
}

/// A rejected person or a member of a folder whom the people table lost can't be told any more: taken out and reported, in the
/// log too. One who still has a face is there again, and nothing is lost.
#[test]
fn people_lost_from_the_table_leave_rejections_and_folders_with_a_word() {
    use lightcraft_meta::Region;
    let (mut c, ids) = sound();
    let mut meta = c.photo(ids[0]).unwrap().meta.clone();
    meta.regions = vec![
        Region { name: Some("Ann".into()), ..Default::default() },
        Region { rejected: vec!["Ann".into(), "Bo".into(), "Cy".into()], ..Default::default() },
    ];
    c.apply(Op::SetMeta { id: ids[0], meta: Box::new(meta) }).unwrap();
    let family = PersonFolder { name: "Family".into(), parent: None, people: vec!["Ann".into(), "Bo".into(), "Cy".into()] };
    c.apply(Op::SetPersonFolder { id: 1, folder: Some(family) }).unwrap();
    let names = |c: &Catalog| {
        crate::tests_people::assert_in_step(c);
        let folder = c.people_in_folder(&c.person_folders()[&1]).into_iter().map(|(_, n)| n.to_string()).collect::<Vec<_>>();
        (c.rejected_names(&c.photo(ids[0]).unwrap().meta.regions[1]), folder)
    };
    let lose = |v: &mut serde_json::Value| {
        let list = v["people"]["list"].as_object_mut().unwrap();
        list.remove("1");
        list.remove("2");
    };
    let left = vec!["Ann".to_string(), "Cy".to_string()];
    let (fixed, report) = load_edited(&c, lose);
    assert_eq!(names(&fixed), (left.clone(), left.clone()));
    let says = |what: &str| report.repaired.iter().any(|r| r.contains(what));
    assert!(
        says("person 1 was missing: made again") && says("1 photo(s) with a face that rejected") && says("folder of people 1: 1 person"),
        "{report:?}"
    );

    // the same edits, but in the log after the damaged snapshot
    let files = MemStore::new();
    let (mut j, _, _) = Journal::open(Box::new(files.clone())).unwrap();
    j.snapshot(&c).unwrap();
    let meta = c.photo(ids[0]).unwrap().meta.clone();
    j.append(&[Op::SetMeta { id: ids[0], meta: Box::new(meta) }, Op::SetPersonFolder { id: 1, folder: Some(c.person_folders()[&1].clone()) }])
        .unwrap();
    drop(j);
    let mut v: serde_json::Value = serde_json::from_slice(&files.get(SNAPSHOT).unwrap()).unwrap();
    lose(&mut v["catalog"]);
    files.set(SNAPSHOT, serde_json::to_vec(&v).unwrap());
    let (_, fixed, report) = Journal::open(Box::new(files)).unwrap();
    assert_eq!((report.replayed, names(&fixed)), (2, (left.clone(), left)));
    assert_eq!(report.repaired.iter().filter(|r| r.contains("rejected a person who is missing")).count(), 2, "{:?}", report.repaired);
}

/// Ids that point to nobody and names without an id: every face ends with a person again, and whoever still has faces
/// keeps their id where the snapshot leaves it to be told.
#[test]
fn faces_and_people_that_do_not_match_are_linked_again() {
    use lightcraft_meta::Region;
    let face = |name: &str| Region { name: Some(name.into()), ..Default::default() };
    let (mut c, ids) = sound();
    for (id, names) in [(ids[0], vec!["Ann", "Bo"]), (ids[1], vec!["Ann", "Cy"]), (ids[2], vec!["Di"])] {
        let mut meta = c.photo(id).unwrap().meta.clone();
        meta.regions = names.into_iter().map(face).collect();
        c.apply(Op::SetMeta { id, meta: Box::new(meta) }).unwrap();
    }
    let person = |c: &Catalog, i: usize, r: usize| c.photo(ids[i]).unwrap().meta.regions[r].person.map(|p| p.0);
    assert_eq!([person(&c, 0, 0), person(&c, 0, 1), person(&c, 1, 1), person(&c, 2, 0)], [Some(1), Some(2), Some(3), Some(4)]);

    let (fixed, report) = load_edited(&c, |v| {
        // Bo is gone from the table, Cy has lost their name there, and the counter stands at the start
        v["people"]["list"].as_object_mut().unwrap().remove("2");
        v["people"]["list"]["3"]["name"] = " ".into();
        v["people"]["next"] = 0.into();
        // a face without its id, one with someone else's, and an id without a name
        let regions = |v: &mut serde_json::Value, i: usize| v["photos"][ids[i].0.to_string()]["meta"]["regions"].take();
        let mut one = regions(v, 1);
        one[0].as_object_mut().unwrap().remove("person");
        v["photos"][ids[1].0.to_string()]["meta"]["regions"] = one;
        let mut two = regions(v, 2);
        two[0]["person"] = 1.into();

        let mut nameless = two[0].clone();
        nameless["name"] = serde_json::Value::Null;
        nameless["person"] = 77.into();
        two.as_array_mut().unwrap().push(nameless);
        v["photos"][ids[2].0.to_string()]["meta"]["regions"] = two;
    });
    assert!(!report.repaired.is_empty());
    crate::tests_people::assert_in_step(&fixed);
    assert_eq!([person(&fixed, 0, 0), person(&fixed, 0, 1), person(&fixed, 1, 0), person(&fixed, 1, 1)], [Some(1), Some(2), Some(1), Some(3)]);
    assert_eq!((person(&fixed, 2, 0), person(&fixed, 2, 1)), (Some(4), None), "the name decides, and no name is nobody");

    // someone new gets an id nobody has, also when the counter stood past every number
    for next in [0, u64::MAX] {
        let (mut fixed, _) = load_edited(&c, |v| v["people"]["next"] = next.into());
        let mut meta = fixed.photo(ids[3]).unwrap().meta.clone();
        meta.regions = vec![face("Ed"), face("Flo")];
        fixed.apply(Op::SetMeta { id: ids[3], meta: Box::new(meta) }).unwrap();
        crate::tests_people::assert_in_step(&fixed);
        assert_eq!(fixed.known_people().count(), 6, "{:?}", fixed.known_people().collect::<Vec<_>>());
    }

    // the whole table gone: the faces' ids bring it back
    let (fixed, _) = load_edited(&c, |v| drop(v.as_object_mut().unwrap().remove("people")));
    assert_eq!(fixed.known_people().collect::<Vec<_>>(), c.known_people().collect::<Vec<_>>());
}

/// A smart album that asks for somebody the people table lost, in the snapshot or in the log, finds nobody for them: not every
/// photo, and not whoever is named next either.
#[test]
fn a_smart_album_whose_person_is_lost_finds_nobody() {
    use lightcraft_meta::Region;
    let (mut c, ids) = sound();
    let faces = |c: &Catalog, names: &[&str]| {
        let mut meta = c.photo(ids[0]).unwrap().meta.clone();
        meta.regions = names.iter().map(|n| Region { name: Some((*n).into()), ..Default::default() }).collect();
        Op::SetMeta { id: ids[0], meta: Box::new(meta) }
    };
    c.apply(faces(&c, &["Di"])).unwrap();
    let rule = |name: &str| serde_json::json!({"ruleSet": {"rules": [{"field": "person", "op": "is", "value": name}]}});
    for (id, rules) in [
        (50, serde_json::json!({"person": "Ann"})),
        (51, serde_json::json!({"people": ["Ann", "Di"], "peopleAll": true})),
        (52, serde_json::json!({"people": ["Bo", "Di"]})),
        (53, rule("Bo")),
    ] {
        let smart = Some(Box::new(serde_json::from_value(rules).unwrap()));
        c.apply(Op::AddAlbum { album: Album { smart, ..Album::new(AlbumId(id), "Smart") } }).unwrap();
    }
    let counts = |c: &Catalog| [50, 51, 52, 53].map(|id| c.album_count(AlbumId(id)));
    assert_eq!(counts(&c), [0, 0, 1, 0]);
    let lose = |v: &mut serde_json::Value| {
        let people = v["people"].as_object_mut().unwrap();
        people["next"] = 2.into();
        people["list"].as_object_mut().unwrap().retain(|id, _| id == "1");
    };
    let files = MemStore::new();
    let (mut j, _, _) = Journal::open(Box::new(files.clone())).unwrap();
    j.snapshot(&c).unwrap();
    let logged = [50, 51, 52, 53].map(|id| Op::SetAlbumRules { id: AlbumId(id), rules: c.album(AlbumId(id)).unwrap().smart.clone().unwrap() });
    j.append(&logged).unwrap();
    drop(j);
    let mut v: serde_json::Value = serde_json::from_slice(&files.get(SNAPSHOT).unwrap()).unwrap();
    lose(&mut v["catalog"]);
    files.set(SNAPSHOT, serde_json::to_vec(&v).unwrap());
    let (_, from_log, report) = Journal::open(Box::new(files)).unwrap();
    assert_eq!(report.replayed, 4);
    for (mut fixed, repaired) in [(from_log, report.repaired), {
        let (c, r) = load_edited(&c, lose);
        (c, r.repaired)
    }] {
        assert_eq!(counts(&fixed), [0, 0, 1, 0], "{repaired:?}");
        for id in [50, 51, 52, 53] {
            assert!(repaired.iter().any(|r| r.contains(&format!("smart album {id} "))), "{id}: {repaired:?}");
        }
        let op = faces(&fixed, &["Di", "Eve", "Flo", "Gus"]);
        fixed.apply(op).unwrap();
        assert_eq!(counts(&fixed), [0, 0, 1, 0], "nobody new is taken for them");
        assert_eq!(load_edited(&fixed, |_| {}).1.repaired, Vec::<String>::new());
    }
    // a filter outside the catalog whose person is gone finds nothing either
    let gone = Filter { person: Some(PersonId(999).into()), ..Default::default() };
    assert_eq!((c.count(&gone), gone.people_shown(&c)), (0, vec!["#999".to_string()]));
}
