//! Magnet faces (`faces.magnets`): a named face that attracts strangers keeps its name and is left out of suggesting. The
//! libraries here are made up of clear cases: people on an axis of their own each, and odd faces of theirs that look like a
//! stranger.

use lightcraft_catalog::PhotoId;
use lightcraft_geom::Rect;
use lightcraft_meta::{Region, RegionKind};
use serde_json::{Value, json};

use super::face_recognize::{entry_listing, set_regions, setup, temp, unit64};
use super::face_setting::{Rng, library as big_library, mix, name};
use crate::Session;

/// A face: its photo and region.
pub(super) type At = (PhotoId, usize);

fn small(index: usize) -> Rect {
    let (x0, y0) = ((index % 40) as f64 * 0.02, (index / 40) as f64 * 0.02);
    Rect { x0, y0, x1: x0 + 0.015, y1: y0 + 0.015 }
}

/// `faces` (the name of each, or none, and its embedding) over the demo's twelve photos, and where each of them is.
fn placed(test: &str, faces: &[(Option<&str>, Vec<f32>)]) -> (Session, std::path::PathBuf, Vec<At>) {
    let dir = temp(test);
    let (mut s, _) = setup(&dir, 64);
    s.execute("faces.index", &json!({"budgetMs": 0})).unwrap();
    let mut ids: Vec<PhotoId> = s.catalog.photos().map(|p| p.id).collect();
    ids.sort();
    ids.truncate(12);
    let mut photos: Vec<Vec<Region>> = vec![Vec::new(); ids.len()];
    let mut at = Vec::new();
    for (i, (name, v)) in faces.iter().enumerate() {
        let photo = i % ids.len();
        let index = photos[photo].len();
        photos[photo].push(Region { rect: small(index), kind: RegionKind::Face, name: name.map(str::to_string), ..Default::default() });
        s.faces.index.insert(ids[photo].0, &small(index), v.clone());
        at.push((ids[photo], index));
    }
    for (id, regions) in ids.iter().zip(photos) {
        set_regions(&mut s, *id, regions);
    }
    (s, dir, at)
}

/// `count` faces of a person who is `axis`, each a little different.
fn ordinary(name: &'static str, axis: usize, count: usize) -> Vec<(Option<&'static str>, Vec<f32>)> {
    (0..count).map(|i| (Some(name), unit64(&[(axis, 1.0), (10 + i, 0.5)]))).collect()
}

/// `count` unnamed faces that look like `parts`, each a little different.
fn unnamed(parts: &[(usize, f32)], count: usize) -> Vec<(Option<&'static str>, Vec<f32>)> {
    (0..count).map(|i| (None, unit64(&[parts, &[(30 + i, 0.3)]].concat()))).collect()
}

/// Where the faces of [`cast`] are.
pub(super) struct Cast {
    pub s: Session,
    pub dir: std::path::PathBuf,
    /// Ann's odd face, which looks like the strangers, and Cy's, which looks like fewer of them.
    pub odd: At,
    /// 30 strangers: like Ann because of her odd face only, and a little less like Bea. They are one stack; the two faces below
    /// are in none.
    strangers: Vec<At>,
    /// Like Bea, with Ann close behind because of her odd face only.
    blocked: At,
    /// Like Ann, most of all like her odd face.
    ann: At,
    /// Ten strangers who look like Cy's odd face.
    few: Vec<At>,
    /// 30 faces of Di, all of them closest to the same ordinary face of hers.
    di: Vec<At>,
}

pub(super) fn cast(test: &str) -> Cast {
    let mut faces = ordinary("Ann", 0, 12);
    faces.push((Some("Ann"), unit64(&[(1, 1.0), (0, 0.15)])));
    faces.extend(ordinary("Bea", 2, 10));
    faces.extend(ordinary("Cy", 3, 12));
    faces.push((Some("Cy"), unit64(&[(4, 1.0), (3, 0.15)])));
    faces.extend(ordinary("Di", 5, 10));
    let named = faces.len();
    faces.extend(unnamed(&[(1, 1.0), (0, 0.5), (2, 0.72)], 30));
    faces.push((None, unit64(&[(1, 0.49), (0, 0.3), (2, 0.51), (60, 0.64)])));
    faces.push((None, unit64(&[(0, 0.55), (1, 0.6), (61, 0.58)])));
    faces.extend(unnamed(&[(4, 1.0), (3, 0.5)], 10));
    faces.extend(unnamed(&[(5, 1.0)], 30));
    let (s, dir, at) = placed(test, &faces);
    let of = |from: usize, count: usize| at[named + from..named + from + count].to_vec();
    Cast { s, dir, odd: at[12], strangers: of(0, 30), blocked: at[named + 30], ann: at[named + 31], few: of(32, 10), di: of(42, 30) }
}

/// What the loupe suggests for each of `faces`.
fn loupe(s: &mut Session, faces: &[At]) -> Vec<Option<(String, f64)>> {
    let mut ids: Vec<u64> = faces.iter().map(|f| f.0.0).collect();
    ids.sort_unstable();
    ids.dedup();
    let r = s.execute("faces.suggest", &json!({"ids": ids, "budgetMs": 0})).unwrap();
    let face = |at: &At| -> &Value {
        let photo = r["photos"].as_array().unwrap().iter().find(|p| p["id"] == at.0.0).unwrap();
        photo["faces"].as_array().unwrap().iter().find(|f| f["index"] == at.1).unwrap_or(&Value::Null)
    };
    faces.iter().map(|at| suggestion(face(at))).collect()
}

fn suggestion(face: &Value) -> Option<(String, f64)> {
    Some((face["suggestion"]["name"].as_str()?.to_string(), face["suggestion"]["score"].as_f64()?))
}

/// What the Unnamed faces suggest for each of `faces`.
fn listed(s: &mut Session, faces: &[At]) -> Vec<Option<String>> {
    let r = s.execute("faces.unnamed", &json!({})).unwrap();
    assert_eq!(r["complete"], true);
    faces.iter().map(|at| entry_listing(&r, at.0.0, at.1 as u64).and_then(suggestion).map(|(name, _)| name)).collect()
}

/// The suggestion and score of each face the Unnamed faces list as a tile of its own.
fn tiles(s: &mut Session) -> std::collections::HashMap<At, Option<(String, f64)>> {
    let r = s.execute("faces.unnamed", &json!({})).unwrap();
    let alone = r["faces"].as_array().unwrap().iter().filter(|f| f["stack"].is_null());
    alone.map(|f| ((PhotoId(f["photo"].as_u64().unwrap()), f["index"].as_u64().unwrap() as usize), suggestion(f))).collect()
}

fn names(suggested: Vec<Option<(String, f64)>>) -> Vec<Option<String>> {
    suggested.into_iter().map(|s| s.map(|(name, _)| name)).collect()
}

fn magnets(s: &mut Session) -> Value {
    let r = s.execute("faces.magnets", &json!({})).unwrap();
    assert_eq!((r["ready"].clone(), r["complete"].clone()), (json!(true), json!(true)), "{r}");
    r
}

fn places(r: &Value) -> Vec<(u64, u64)> {
    r["faces"].as_array().unwrap().iter().map(|f| (f["photo"].as_u64().unwrap(), f["index"].as_u64().unwrap())).collect()
}

fn all(name: &str, count: usize) -> Vec<Option<String>> {
    vec![Some(name.to_string()); count]
}

#[test]
fn a_face_freed_from_a_magnet_keeps_the_name_it_had_or_gets_none() {
    let mut c = cast("magnet-freed");
    // before any run the loupe goes by every named face
    assert_eq!(names(loupe(&mut c.s, &c.strangers)), all("Ann", 30));
    let was = loupe(&mut c.s, &[c.ann])[0].clone().expect("suggested Ann");
    let mark = |s: &mut Session| s.execute("faces.pump", &json!({"pace": "pause"})).unwrap()["suggesting"].clone();
    let before = mark(&mut c.s);
    assert_eq!(listed(&mut c.s, &c.strangers), vec![None; 30], "not Ann, and not Bea, who is next");
    assert_eq!(listed(&mut c.s, &[c.blocked]), [None], "Bea only leads because the magnet is left out");
    assert_eq!(listed(&mut c.s, &[c.ann]), all("Ann", 1), "still like Ann without it");
    // an odd face with few suggestions, and an ordinary one that is used a lot, stay in use
    assert_eq!(listed(&mut c.s, &c.few), all("Cy", 10));
    assert_eq!(listed(&mut c.s, &c.di), all("Di", 30));
    let alone = tiles(&mut c.s);
    assert!(alone.contains_key(&c.blocked) && alone.contains_key(&c.ann) && !alone.contains_key(&c.strangers[0]), "a stack and two single faces");
    // the loupe follows the run, and the window can tell that it has to ask again
    let after = mark(&mut c.s);
    assert_eq!((&before["threshold"], &before["margin"]), (&after["threshold"], &after["margin"]));
    assert_ne!(before, after);
    let everyone = [&c.strangers[..], &[c.blocked, c.ann], &c.few, &c.di].concat();
    assert_eq!(names(loupe(&mut c.s, &everyone)), listed(&mut c.s, &everyone));
    let now = loupe(&mut c.s, &[c.ann])[0].clone().expect("suggested Ann");
    assert!(now.1 < was.1, "scored without the magnet: {now:?} after {was:?}");
    let _ = std::fs::remove_dir_all(&c.dir);
}

#[test]
fn the_magnets_are_listed_with_their_person_and_why_and_keep_their_place_there() {
    let mut c = cast("magnet-list");
    let waiting = c.s.execute("faces.magnets", &json!({"wait": false})).unwrap();
    assert_eq!((waiting["complete"].clone(), waiting["faces"].clone()), (json!(false), json!([])), "nothing is started: {waiting}");
    let person = json!({"name": "Ann", "more": 1000});
    let page = c.s.execute("faces.person", &person).unwrap();
    let r = magnets(&mut c.s);
    assert_eq!(places(&r), [(c.odd.0.0, c.odd.1 as u64)], "neither Cy's odd face nor Di's much used one: {r}");
    let m = &r["faces"][0];
    // the strangers and the face that is like Ann, and the odd face is among the two closest of each
    assert_eq!(
        (m["person"].clone(), m["suggestions"].clone(), m["used"].clone(), m["namedFaces"].clone()),
        (json!("Ann"), json!(31), json!(31), json!(13))
    );
    assert!(m["likeness"].as_f64().unwrap() <= r["likenessLimit"].as_f64().unwrap(), "{r}");
    assert_eq!(m["personId"], page["personId"]);
    // the person's page is as it was, More included, and shows the face
    assert_eq!(c.s.execute("faces.person", &person).unwrap(), page);
    let confirmed = page["confirmed"].as_array().unwrap();
    assert!(confirmed.iter().any(|f| f["photo"] == c.odd.0.0 && f["index"] == c.odd.1));
    assert!(page["more"].as_array().unwrap().iter().any(|f| f["photo"] == c.strangers[0].0.0 && f["index"] == c.strangers[0].1), "{page}");
    // without recognition there is nothing to say
    c.s.execute("faces.enable", &json!({"enabled": false})).unwrap();
    let off = c.s.execute("faces.magnets", &json!({})).unwrap();
    assert_eq!((off["ready"].clone(), off["complete"].clone(), off["faces"].clone()), (json!(false), json!(false), json!([])), "{off}");
    let _ = std::fs::remove_dir_all(&c.dir);
}

#[test]
fn correcting_the_face_ends_it_at_the_next_run_and_undo_brings_it_back() {
    let mut c = cast("magnet-corrected");
    let found = magnets(&mut c.s);
    for name in [json!("Eve"), json!(null)] {
        c.s.execute("faces.setName", &json!({"id": c.odd.0.0, "index": c.odd.1, "name": name})).unwrap();
        assert!(places(&magnets(&mut c.s)).is_empty(), "named {name}");
        // (Ann is no longer suggested because of it, so the strangers are Eve's, or whose they were next)
        // (without a name the odd face is one more in their stack, and less like Bea than they are)
        let next = if name.is_null() { "Bea" } else { "Eve" };
        assert_eq!(listed(&mut c.s, &c.strangers), all(next, 30));
        assert_eq!(names(loupe(&mut c.s, &c.strangers)), all(next, 30));
        c.s.execute("edit.undo", &json!({})).unwrap();
        assert_eq!(magnets(&mut c.s), found);
        assert_eq!(listed(&mut c.s, &c.strangers), vec![None; 30]);
    }
    let _ = std::fs::remove_dir_all(&c.dir);
}

#[test]
fn an_odd_face_that_takes_the_place_of_the_first_ones_is_found_too() {
    let mut faces = ordinary("Ann", 0, 12);
    // three odd ones: the strangers are closest to the first two, and the third comes next
    for other in [0.0, 0.3, 0.5] {
        faces.push((Some("Ann"), unit64(&[(1, 1.0), (0, 0.15), (8, other)])));
    }
    for (name, axis) in [("Bea", 2), ("Cy", 3), ("Di", 5), ("Fay", 6)] {
        faces.extend(ordinary(name, axis, 10));
    }
    let named = faces.len();
    faces.extend(unnamed(&[(1, 1.0), (0, 0.5)], 30));
    let (mut s, dir, at) = placed("magnet-rounds", &faces);
    assert_eq!(names(loupe(&mut s, &at[named..])), all("Ann", 30));
    let r = magnets(&mut s);
    let odd: Vec<(u64, u64)> = at[12..15].iter().map(|at| (at.0.0, at.1 as u64)).collect();
    assert_eq!(places(&r), odd, "{r}");
    assert!(r["faces"][2]["namedFaces"].as_u64() < r["faces"][0]["namedFaces"].as_u64(), "found when the first two were left out: {r}");
    assert_eq!(listed(&mut s, &at[named..]), vec![None; 30]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn after_a_change_the_magnets_and_suggestions_are_what_working_them_out_afresh_gives() {
    let mut lib = big_library("magnet-again", 25, 60, 300);
    // Person 0 gets thirty more ordinary faces and an odd one, which 80 more strangers look like
    let mut rng = Rng(23);
    let photo = lib.loose[0].0;
    let mut regions = lib.s.catalog.photo(photo).unwrap().meta.regions.clone();
    let theirs: Vec<Vec<f32>> = lib
        .s
        .catalog
        .photos()
        .flat_map(|p| p.meta.regions.iter().filter(|r| r.name.as_deref() == Some("Person 0")).map(|r| (p.id.0, r.rect)).collect::<Vec<_>>())
        .map(|(id, rect)| lib.s.faces.index.get(id, &rect).unwrap().to_vec())
        .collect();
    let who = mix(&theirs.iter().map(|v| (&v[..], 1.0)).collect::<Vec<_>>());
    let odd = mix(&[(&rng.unit(), 1.0), (&who, 0.2)]);
    let mut put = |s: &mut Session, name: Option<&str>, v: Vec<f32>| {
        let rect = small(regions.len());
        regions.push(Region { rect, kind: RegionKind::Face, name: name.map(str::to_string), ..Default::default() });
        s.faces.index.insert(photo.0, &rect, v);
        regions.len() - 1
    };
    for _ in 0..30 {
        let v = mix(&[(&who, 1.0), (&rng.unit(), 0.6)]);
        put(&mut lib.s, Some("Person 0"), v);
    }
    let odd_at = put(&mut lib.s, Some("Person 0"), odd.clone());
    let strangers: Vec<At> =
        (0..80).map(|_| mix(&[(&odd, 1.0), (&who, 0.35), (&rng.unit(), 0.4)])).map(|v| (photo, put(&mut lib.s, None, v))).collect();
    set_regions(&mut lib.s, photo, regions);
    let faces: Vec<At> = lib.loose.iter().map(|f| (f.0, f.1)).chain(strangers.iter().copied()).collect();
    let first = magnets(&mut lib.s);
    assert_eq!(places(&first), [(photo.0, odd_at as u64)], "{first}");
    let setting = lib.s.execute("faces.suggestionSetting", &json!({})).unwrap();
    assert_ne!(setting["threshold"], setting["counting"]["threshold"], "found at the model's own setting, shown at another: {setting}");
    // the People view of a photo without any of them gives the same magnets
    let album = lib.s.execute("album.create", &json!({"name": "One"})).unwrap()["id"].as_u64().unwrap();
    let other = lib.loose.iter().map(|f| f.0).find(|id| *id != photo).unwrap();
    lib.s.execute("album.addPhotos", &json!({"id": album, "ids": [other.0]})).unwrap();
    lib.s.execute("library.source", &json!({"kind": "album", "id": album})).unwrap();
    let whole = std::mem::take(&mut lib.s.faces.arrange);
    lib.s.execute("faces.unnamed", &json!({"scope": "view"})).unwrap();
    assert_eq!(lib.s.execute("faces.magnets", &json!({"wait": false})).unwrap(), first);
    lib.s.faces.arrange = whole;
    lib.s.execute("library.source", &json!({"kind": "all"})).unwrap();

    let at = |i: usize| json!([{"photo": faces[i].0.0, "index": faces[i].1}]);
    let one = |f: At| json!([{"photo": f.0.0, "index": f.1}]);
    let changes: Vec<(&str, Value)> = vec![
        ("faces.nameFaces", json!({"faces": at(0), "name": name(0)})),
        ("faces.nameFaces", json!({"faces": one(strangers[0]), "name": "Someone new"})),
        ("edit.undo", json!({})),
        ("faces.reject", json!({"faces": one(strangers[1]), "name": name(0)})),
        ("faces.renamePerson", json!({"from": name(0), "to": "Zoe"})),
        ("faces.renamePerson", json!({"from": name(5), "to": "Zoe", "merge": true})),
        ("faces.setName", json!({"id": photo.0, "index": odd_at, "name": name(3)})),
        ("edit.undo", json!({})),
        ("faces.removeBoxes", json!({"faces": one(strangers[79])})),
        (
            "faces.nameFaces",
            json!({"faces": strangers[2..40].iter().map(|f| json!({"photo": f.0.0, "index": f.1})).collect::<Vec<_>>(), "name": "Someone else"}),
        ),
    ];
    let mut with_magnets = 0;
    for (command, p) in &changes {
        lib.s.execute(command, p).unwrap_or_else(|e| panic!("{command}: {e}"));
        let kept = (magnets(&mut lib.s), tiles(&mut lib.s));
        // the loupe says the same (it works a face in no stack out by itself, from every named face)
        let left: Vec<At> =
            faces.iter().copied().filter(|f| lib.s.catalog.photo(f.0).unwrap().meta.regions.get(f.1).is_some_and(|r| r.name.is_none())).collect();
        let suggested = listed(&mut lib.s, &left);
        assert_eq!(names(loupe(&mut lib.s, &left)), suggested, "after {command} {p}");
        let state = std::mem::take(&mut lib.s.faces.arrange);
        assert_eq!(kept.0, magnets(&mut lib.s), "after {command} {p}");
        assert_eq!(suggested, listed(&mut lib.s, &left), "after {command} {p}");
        // (which faces share a stack may depend on the runs before, so the scores compared are those of the faces in none)
        let fresh = tiles(&mut lib.s);
        let both: Vec<&At> = kept.1.keys().filter(|at| fresh.contains_key(at)).collect();
        assert!(both.len() > 100, "{} faces in no stack", both.len());
        assert!(both.iter().all(|at| kept.1[at] == fresh[at]), "after {command} {p}");
        lib.s.faces.arrange = state;
        with_magnets += usize::from(!places(&kept.0).is_empty());
    }
    assert!(with_magnets > changes.len() / 2 && with_magnets < changes.len(), "{with_magnets} times there was a magnet");
    let _ = std::fs::remove_dir_all(&lib.dir);
}
