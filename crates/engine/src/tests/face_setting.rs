//! How strict the suggestions are, as the library itself says (`faces.suggestionSetting`): measured on the named faces, each
//! hidden in turn, and on how many of the unnamed ones belong to someone named. The libraries here are made up so that who each
//! unnamed face is is known: people come in families of look-alikes, so that a stranger looks somewhat like someone named.

use lightcraft_catalog::PhotoId;
use lightcraft_geom::Rect;
use lightcraft_meta::{Region, RegionKind};
use serde_json::{Value, json};

use super::face_recognize::{entry_listing, set_regions, setup, temp};
use crate::Session;

const DIM: usize = 64;

/// A small deterministic generator (xorshift64*).
pub(super) struct Rng(pub u64);

impl Rng {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 40) as f32 / (1u64 << 24) as f32 - 0.5
    }

    pub fn unit(&mut self) -> Vec<f32> {
        let v: Vec<f32> = (0..DIM).map(|_| self.next()).collect();
        mix(&[(&v, 1.0)])
    }
}

/// The sum of some vectors, each times its weight, as a unit vector.
pub(super) fn mix(parts: &[(&[f32], f32)]) -> Vec<f32> {
    let v: Vec<f32> = (0..DIM).map(|i| parts.iter().map(|(p, w)| p[i] * w).sum()).collect();
    let n = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    v.into_iter().map(|x| x / n).collect()
}

/// An unnamed face and who it is: `Some` person when they are named, `None` for a stranger.
pub(super) type Loose = (PhotoId, usize, Option<usize>);

pub(super) struct Library {
    pub s: Session,
    pub dir: std::path::PathBuf,
    /// The unnamed faces that are the same whatever else is asked for: 60 of people who are named and 60 of strangers.
    common: Vec<Loose>,
    /// All of them.
    pub loose: Vec<Loose>,
}

pub(super) fn name(person: usize) -> String {
    format!("Person {person}")
}

/// `people` named people with a face in each of twelve photos, always the same faces; and unnamed ones: the common ones, then
/// `known` more faces of the named people and `strangers` more of people nobody has named, who are of the same families.
pub(super) fn library(test: &str, people: usize, known: usize, strangers: usize) -> Library {
    let dir = temp(test);
    let (mut s, _) = setup(&dir, DIM as u64);
    s.execute("faces.index", &json!({"budgetMs": 0})).unwrap();
    let mut ids: Vec<PhotoId> = s.catalog.photos().map(|p| p.id).collect();
    ids.sort();
    ids.truncate(12);
    assert_eq!(ids.len(), 12, "a face of each person in each of twelve photos");
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let families: Vec<Vec<f32>> = (0..5).map(|_| rng.unit()).collect();
    let someone = |rng: &mut Rng, i: usize| {
        let own = rng.unit();
        mix(&[(&families[i % families.len()], 0.75), (&own, 0.66)])
    };
    let named: Vec<Vec<f32>> = (0..people).map(|i| someone(&mut rng, i)).collect();
    let others: Vec<Vec<f32>> = (0..40).map(|i| someone(&mut rng, i)).collect();
    // some pictures are clearer than others
    let picture = |rng: &mut Rng, who: &[f32]| {
        let (blur, noise) = (rng.unit(), 0.45 + 0.9 * (rng.next() + 0.5));
        mix(&[(who, 1.0), (&blur, noise)])
    };
    let mut photos: Vec<Vec<Region>> = vec![Vec::new(); ids.len()];
    let mut vectors = Vec::new();
    let mut put = |photo: usize, name: Option<String>, v: Vec<f32>| -> (PhotoId, usize) {
        let index = photos[photo].len();
        let (x0, y0) = ((index % 40) as f64 * 0.02, (index / 40) as f64 * 0.02);
        let rect = Rect { x0, y0, x1: x0 + 0.015, y1: y0 + 0.015 };
        photos[photo].push(Region { rect, kind: RegionKind::Face, name, ..Default::default() });
        vectors.push((ids[photo], rect, v));
        (ids[photo], index)
    };
    for (i, who) in named.iter().enumerate() {
        for photo in 0..12 {
            put(photo, Some(name(i)), picture(&mut rng, who));
        }
    }
    let mut loose = Vec::new();
    for (of_known, of_strangers) in [(60, 60), (known, strangers)] {
        for i in 0..of_known {
            let (photo, index) = put(i % 12, None, picture(&mut rng, &named[i % people]));
            loose.push((photo, index, Some(i % people)));
        }
        for i in 0..of_strangers {
            let (photo, index) = put(i % 12, None, picture(&mut rng, &others[i % others.len()]));
            loose.push((photo, index, None));
        }
    }
    for (id, regions) in ids.iter().zip(photos) {
        set_regions(&mut s, *id, regions);
    }
    for (id, rect, v) in vectors {
        s.faces.index.insert(id.0, &rect, v);
    }
    Library { s, dir, common: loose[..120].to_vec(), loose }
}

impl Library {
    fn setting(&mut self) -> Value {
        self.s.execute("faces.suggestionSetting", &json!({})).unwrap()
    }

    /// The names the loupe suggests for `faces`, at the setting there is or at the one given.
    fn suggested(&mut self, faces: &[Loose], at: Option<(f64, f64)>) -> Vec<Option<String>> {
        let mut ids: Vec<u64> = faces.iter().map(|f| f.0.0).collect();
        ids.sort_unstable();
        ids.dedup();
        let mut p = json!({"ids": ids, "budgetMs": 0});
        if let Some((threshold, margin)) = at {
            p["threshold"] = json!(threshold);
            p["margin"] = json!(margin);
        }
        let r = self.s.execute("faces.suggest", &p).unwrap();
        let mut names = std::collections::HashMap::new();
        for photo in r["photos"].as_array().unwrap() {
            for f in photo["faces"].as_array().unwrap() {
                names.insert((photo["id"].as_u64().unwrap(), f["index"].as_u64().unwrap()), f["suggestion"]["name"].as_str().map(str::to_string));
            }
        }
        faces.iter().map(|f| names.get(&(f.0.0, f.1 as u64)).cloned().flatten()).collect()
    }

    /// How many of the unnamed faces are suggested the right name and how many a wrong one.
    fn right_and_wrong(&mut self, at: Option<(f64, f64)>) -> (f64, f64) {
        let loose = self.loose.clone();
        let names = self.suggested(&loose, at);
        let (mut right, mut wrong) = (0.0, 0.0);
        for (face, suggested) in loose.iter().zip(names) {
            match (suggested, face.2) {
                (Some(n), Some(who)) if n == name(who) => right += 1.0,
                (Some(_), _) => wrong += 1.0,
                (None, _) => {}
            }
        }
        (right, wrong)
    }
}

fn num(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("not a number: {v}"))
}

#[test]
fn the_known_share_follows_how_many_unnamed_faces_belong_to_someone_named() {
    let mut last = 0.0;
    for (known, strangers) in [(0, 600), (240, 360), (600, 0)] {
        let mut lib = library(&format!("setting-share-{known}"), 25, known, strangers);
        let r = lib.setting();
        assert_eq!((r["workedOut"].clone(), r["complete"].clone(), r["why"].clone()), (json!(true), json!(true), json!(null)), "{r}");
        assert_eq!(r["unnamedFaces"], 720, "{r}");
        let (share, truth) = (num(&r["knownShare"]), (known + 60) as f64 / 720.0);
        assert!((share - truth).abs() < 0.12, "estimated {share}, in truth {truth}");
        assert!(share > last, "{share} after {last}");
        last = share;
        let _ = std::fs::remove_dir_all(&lib.dir);
    }
}

#[test]
fn the_same_named_faces_suggest_more_freely_when_most_unnamed_faces_are_known_people() {
    let mut freely = library("setting-known", 25, 600, 0);
    let mut strictly = library("setting-strangers", 25, 0, 1200);
    freely.setting();
    strictly.setting();
    let count = |lib: &mut Library| {
        let common = lib.common.clone();
        lib.suggested(&common, None).iter().flatten().count()
    };
    let (many, few) = (count(&mut freely), count(&mut strictly));
    assert!(many > few, "the same 120 faces: {many} suggestions among known people, {few} among strangers");
    for lib in [freely, strictly] {
        let _ = std::fs::remove_dir_all(&lib.dir);
    }
}

#[test]
fn however_low_the_known_share_comes_out_one_in_a_hundred_strangers_may_get_a_name() {
    let mut lib = library("setting-floor", 25, 0, 600);
    // all but ten of the unnamed faces look like nobody at all, far less than a stranger of a named one's family does: the known
    // share comes out too low, and going by it alone would suggest hardly anything
    let mut rng = Rng(11);
    for &(id, index, _) in &lib.loose[10..] {
        let rect = lib.s.catalog.photo(id).unwrap().meta.regions[index].rect;
        lib.s.faces.index.insert(id.0, &rect, rng.unit());
    }
    let r = lib.setting();
    assert!(num(&r["knownShare"]) < 10.0 / lib.loose.len() as f64, "too low: {r}");
    assert_eq!((r["workedOut"].clone(), r["atFloor"].clone()), (json!(true), json!(true)), "{r}");
    assert!(num(&r["strangersNamed"]) <= 0.01, "{r}");
    // the ten are still suggested their names about as often as any known face is
    let ten = lib.loose[..10].to_vec();
    let right = lib.suggested(&ten, None).iter().zip(&ten).filter(|(n, face)| **n == face.2.map(name)).count();
    assert!(right > 0, "{r}");
    let _ = std::fs::remove_dir_all(&lib.dir);
}

#[test]
fn what_the_setting_is_expected_to_give_is_about_what_it_gives_and_no_other_setting_gives_much_more() {
    let mut lib = library("setting-expected", 25, 120, 600);
    let r = lib.setting();
    let (right, wrong) = lib.right_and_wrong(None);
    assert!((num(&r["expectedRight"]) - right).abs() < 0.2 * right, "{right} right names: {r}");
    // (few wrong names, so counted by the faces)
    assert!((num(&r["expectedWrong"]) - wrong).abs() < 0.05 * lib.loose.len() as f64, "{wrong} wrong names: {r}");
    let worth = |(right, wrong): (f64, f64)| right - wrong / 10.0;
    let shown = worth((right, wrong));
    for threshold in [0.45, 0.5, 0.55, 0.6, 0.65, 0.7, 0.8] {
        for margin in [0.0, 0.03, 0.06, 0.1, 0.15] {
            let other = worth(lib.right_and_wrong(Some((threshold, margin))));
            assert!(shown > 0.93 * other, "{shown} at the setting, {other} at {threshold} and {margin}: {r}");
        }
    }
    let _ = std::fs::remove_dir_all(&lib.dir);
}

#[test]
fn with_too_few_named_faces_or_people_the_models_own_setting_applies() {
    // enough unnamed faces, but one person too few for the faces; then hardly any unnamed face
    let mut lib = library("setting-few", 16, 100, 100);
    let r = lib.setting();
    assert_eq!((r["workedOut"].clone(), r["why"].clone(), r["complete"].clone()), (json!(false), json!("fewNamed"), json!(true)), "{r}");
    assert!(num(&r["namedFaces"]) < num(&r["needs"]["namedFaces"]), "{r}");
    assert_eq!((r["threshold"].clone(), r["margin"].clone()), (r["counting"]["threshold"].clone(), r["counting"]["margin"].clone()), "{r}");
    assert!(r["knownShare"].is_null() && r["expectedRight"].is_null(), "{r}");
    let _ = std::fs::remove_dir_all(&lib.dir);
    let mut lib = library("setting-few-unnamed", 25, 0, 0);
    let first = lib.loose[0].0;
    for id in lib.s.catalog.photos().map(|p| p.id).filter(|id| *id != first).collect::<Vec<_>>() {
        let mut regions = lib.s.catalog.photo(id).unwrap().meta.regions.clone();
        regions.retain(|r| r.name.is_some());
        set_regions(&mut lib.s, id, regions);
    }
    let r = lib.setting();
    assert_eq!((r["workedOut"].clone(), r["why"].clone()), (json!(false), json!("fewUnnamed")), "{r}");
    let _ = std::fs::remove_dir_all(&lib.dir);
}

#[test]
fn the_loupe_the_unnamed_faces_and_the_command_go_by_one_setting_whatever_the_view_shows() {
    let mut lib = library("setting-one", 25, 0, 1200);
    let loose = lib.loose.clone();
    // nothing is worked out yet: the loupe goes by the model's own and starts nothing
    let before = lib.suggested(&loose, None);
    let r = lib.s.execute("faces.suggestionSetting", &json!({"wait": false})).unwrap();
    assert_eq!((r["workedOut"].clone(), r["why"].clone(), r["complete"].clone()), (json!(false), json!("notYet"), json!(false)), "{r}");
    let own = (num(&r["counting"]["threshold"]), num(&r["counting"]["margin"]));
    assert_eq!(before, lib.suggested(&loose, Some(own)));
    // the People view shows one photo; its run works the setting out from the whole library
    let photo = loose[0].0;
    let album = lib.s.execute("album.create", &json!({"name": "One"})).unwrap()["id"].as_u64().unwrap();
    lib.s.execute("album.addPhotos", &json!({"id": album, "ids": [photo.0]})).unwrap();
    lib.s.execute("library.source", &json!({"kind": "album", "id": album})).unwrap();
    let listed = lib.s.execute("faces.unnamed", &json!({"scope": "view"})).unwrap();
    let now = lib.s.execute("faces.suggestionSetting", &json!({"wait": false})).unwrap();
    assert_eq!((now["workedOut"].clone(), now["complete"].clone(), now["unnamedFaces"].clone()), (json!(true), json!(true), json!(1320)), "{now}");
    let pump = lib.s.execute("faces.pump", &json!({"pace": "pause"})).unwrap();
    assert_eq!((pump["suggesting"]["threshold"].clone(), pump["suggesting"]["margin"].clone()), (now["threshold"].clone(), now["margin"].clone()));
    let after = lib.suggested(&loose, None);
    assert_ne!(after, before, "the loupe follows");
    for (face, suggestion) in loose.iter().zip(&after).filter(|(f, _)| f.0 == photo) {
        let entry = entry_listing(&listed, photo.0, face.1 as u64).expect("listed");
        assert_eq!(entry["suggestion"]["name"].as_str(), suggestion.as_deref(), "face {}: {entry}", face.1);
    }
    // the whole library gives the same setting
    lib.s.execute("faces.unnamed", &json!({})).unwrap();
    assert_eq!(lib.setting(), now);
    let _ = std::fs::remove_dir_all(&lib.dir);
}

#[test]
fn after_a_change_the_setting_is_what_working_it_out_afresh_gives_and_only_the_change_is_compared() {
    let mut lib = library("setting-again", 25, 200, 400);
    lib.setting();
    let first = lib.s.faces.arrange.hidden_scored;
    let faces = lib.loose.clone();
    let at = |i: usize| json!([{"photo": faces[i].0.0, "index": faces[i].1}]);
    let album = json!({"name": "Else"});
    let changes: Vec<(&str, Value)> = vec![
        ("faces.nameFaces", json!({"faces": at(0), "name": name(0)})),
        ("faces.nameFaces", json!({"faces": at(70), "name": "Someone new"})),
        ("faces.reject", json!({"faces": at(1), "name": name(1)})),
        ("faces.nameFaces", json!({"faces": at(0), "name": null})),
        ("faces.renamePerson", json!({"from": name(2), "to": name(3), "merge": true})),
        ("faces.removeBoxes", json!({"faces": at(119)})),
        ("edit.undo", json!({})),
        ("album.create", album),
    ];
    for (i, (command, p)) in changes.iter().enumerate() {
        lib.s.execute(command, p).unwrap_or_else(|e| panic!("{command}: {e}"));
        let kept = lib.setting();
        let compared = lib.s.faces.arrange.hidden_scored;
        assert!(i > 0 || compared * 5 < first, "one naming: {compared} scores after {first}");
        let state = std::mem::take(&mut lib.s.faces.arrange);
        assert_eq!(kept, lib.setting(), "after {command} {p}");
        lib.s.faces.arrange = state;
    }
    let _ = std::fs::remove_dir_all(&lib.dir);
}

#[test]
fn another_recognition_model_has_a_setting_of_its_own() {
    let mut lib = library("setting-model", 25, 100, 500);
    let first = lib.setting();
    assert_eq!(first["workedOut"], true, "{first}");
    let model = lib.dir.join("other.onnx");
    std::fs::write(&model, lightcraft_faces::synthetic::tiny_embedder_model(32)).unwrap();
    lib.s.execute("faces.models.install", &json!({"path": model.to_string_lossy(), "acknowledged": true})).unwrap();
    let r = lib.s.execute("faces.suggestionSetting", &json!({"wait": false})).unwrap();
    assert_ne!(r["model"], first["model"]);
    assert_eq!(
        (r["workedOut"].clone(), r["threshold"].clone()),
        (json!(false), r["counting"]["threshold"].clone()),
        "nothing of the first model's: {r}"
    );
    // the same faces as the second model sees them: the first half of the numbers, so everybody looks different
    let faces: Vec<(PhotoId, Rect)> =
        lib.s.catalog.photos().flat_map(|p| p.meta.regions.iter().map(|r| (p.id, r.rect)).collect::<Vec<_>>()).collect();
    let mut rng = Rng(7);
    let people: Vec<Vec<f32>> = (0..60).map(|_| rng.unit()).collect();
    for (i, (id, rect)) in faces.iter().enumerate() {
        let v: Vec<f32> = mix(&[(&people[i % 60], 1.0), (&rng.unit(), 0.5)])[..32].to_vec();
        let n = v.iter().map(|x| x * x).sum::<f32>().sqrt();
        lib.s.faces.index.insert(id.0, rect, v.into_iter().map(|x| x / n).collect());
    }
    let r = lib.setting();
    assert_eq!((r["complete"].clone(), r["model"] == first["model"]), (json!(true), false), "{r}");
    assert!(r["why"] != "notYet", "worked out again for this model: {r}");
    let _ = std::fs::remove_dir_all(&lib.dir);
}
