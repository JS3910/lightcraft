//! Boxes without a recognisable face come last in the Unnamed faces: where `faces.unnamed` lists them, what `faces.quality` says,
//! and measuring the faces that were embedded before there was a quality, in the background and without embedding them again.

use std::path::Path;
use std::time::{Duration, Instant};

use lightcraft_catalog::PhotoId;
use serde_json::{Value, json};

use super::face_recognize::{fresh_library, import_three_photos, region, set_regions, temp};
use super::face_stacks::{Key, NEAR_ANN, ask, entries, entry_of, library, settle, suggested};
use crate::Session;
use crate::faces_quality::Measured;

const CLEAR: f32 = 0.9;
const NO_FACE: f32 = 0.2;

/// Say how sure the detector was of the face at `x` of `photo`, as the scan would have measured it.
fn look(s: &mut Session, photo: PhotoId, x: f64, look: f32) {
    s.faces.quality.insert(photo.0, &region(x, None).rect, Some(Measured { look, length: 20.0 }));
}

/// The faces of the entries at the end that say they are there, and that no entry before them does.
fn last(r: &Value) -> Vec<Vec<Key>> {
    let flags: Vec<bool> = r["faces"].as_array().unwrap().iter().map(|f| f["last"] == true).collect();
    let clear = flags.iter().take_while(|l| !**l).count();
    assert!(flags[clear..].iter().all(|l| *l), "the boxes without a clear face are together at the end: {flags:?}");
    entries(r).split_off(clear)
}

#[test]
fn boxes_without_a_clear_face_come_after_all_others_clearest_first_and_nothing_else_moves() {
    let (mut s, d, [a, b, c]) = library("quality-order");
    let before = settle(&mut s);
    assert!(last(&before).is_empty() && before["last"] == 0, "nothing was measured: every face keeps its place: {before}");
    // the face like Ann (a 4) is no clear face, nor is b's lone face (b 4), nor one that was not embedded (b 5); others are clear
    look(&mut s, a, 0.8, NO_FACE);
    look(&mut s, b, 0.5, NO_FACE + 0.2);
    look(&mut s, b, 0.6, NO_FACE + 0.1);
    look(&mut s, a, 0.85, CLEAR);
    look(&mut s, c, 0.1, CLEAR);
    let r = settle(&mut s);
    assert_eq!(last(&r), vec![vec![(b.0, 4)], vec![(b.0, 5)], vec![(a.0, 4)]], "clearest first, the one suggested Ann too: {r}");
    assert_eq!(r["last"], 3);
    assert_eq!(r["faces"].as_array().unwrap().last().unwrap()["suggestion"]["name"], "Ann", "it keeps its suggestion");
    let moved = [(b.0, 4), (b.0, 5), (a.0, 4)];
    let mut rest = entries(&before);
    rest.retain(|e| !moved.contains(&e[0]));
    let clear = entries(&r).len() - 3;
    assert_eq!(entries(&r)[..clear], rest[..], "every other face is where it was");
    // they are acted on like any other face
    s.execute("faces.nameFaces", &json!({"faces": [{"photo": b.0, "index": 4}], "name": "Zed"})).unwrap();
    s.execute("faces.reject", &json!({"faces": [{"photo": a.0, "index": 4}], "name": "Ann"})).unwrap();
    s.execute("faces.removeBoxes", &json!({"faces": [{"photo": b.0, "index": 5}]})).unwrap();
    let r = settle(&mut s);
    assert_eq!(last(&r), vec![vec![(a.0, 4)]], "named and removed ones are gone, a rejected one has no suggestion: {r}");
    assert!(r["faces"].as_array().unwrap().last().unwrap()["suggestion"].is_null());
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_stack_goes_by_its_most_typical_face_also_with_stacks_first() {
    let (mut s, d, [a, b, c]) = library("quality-stacks");
    // the trio's most typical face (b 0) is clear and its others are not; of the pair in c the most typical one is not
    for (photo, x, l) in [(b, 0.1, CLEAR), (a, 0.5, NO_FACE), (a, 0.7, NO_FACE)] {
        look(&mut s, photo, x, l);
    }
    let pair = entries(&settle(&mut s)).into_iter().find(|e| e.len() == 2 && e[0].0 == c.0).unwrap();
    for (i, x) in [0.1, 0.2].into_iter().enumerate() {
        look(&mut s, c, x, if pair[0].1 == i as u64 { NO_FACE } else { CLEAR });
    }
    for stacks_first in [false, true] {
        let r = s.execute("faces.unnamed", &json!({"stacksFirst": stacks_first})).unwrap();
        assert_eq!(last(&r), vec![pair.clone()], "stacksFirst {stacks_first}: {r}");
        assert_eq!((r["last"].clone(), r["stacks"].clone()), (json!(2), json!(3)), "two faces, one stack");
    }
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_stack_with_one_suggestion_goes_last_with_it_and_comes_back_when_its_unclear_face_leaves_for_rejecting_the_name() {
    let faces: Vec<Vec<(usize, f32)>> = (0..5).map(|i| vec![NEAR_ANN[0], NEAR_ANN[1], (20 + i, 0.02)]).collect();
    let mut refs: Vec<&[(usize, f32)]> = faces.iter().map(Vec::as_slice).collect();
    refs.push(&[(50, 1.0)]);
    let (mut s, d, [_, p]) = suggested("quality-together", &refs, &[]);
    let (stack, name) = entry_of(&settle(&mut s), (p.0, 0));
    assert_eq!((stack.len(), name.as_deref()), (5, Some("Ann")));
    // the face it is shown by is no clear one, the others are
    let shown = stack[0];
    for i in 0..6 {
        look(&mut s, p, 0.1 * (i + 1) as f64, if i == shown.1 { NO_FACE } else { CLEAR });
    }
    for stacks_first in [false, true] {
        let r = s.execute("faces.unnamed", &json!({"stacksFirst": stacks_first})).unwrap();
        assert_eq!((last(&r), r["last"].clone()), (vec![stack.clone()], json!(5)), "after the face nobody is suggested for: {r}");
        assert_eq!(entry_of(&r, shown).1.as_deref(), Some("Ann"), "with the suggestion of all its faces");
    }
    s.execute("faces.reject", &json!({"faces": [{"photo": shown.0, "index": shown.1}], "name": "Ann"})).unwrap();
    let r = settle(&mut s);
    assert_eq!(last(&r), vec![vec![shown]], "only that face: {r}");
    let (rest, name) = entry_of(&r, stack[1]);
    assert_eq!((rest.len(), name.as_deref()), (4, Some("Ann")));
    assert_eq!(entries(&r)[0], rest, "among the suggested faces again: {r}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_command_says_how_clear_a_face_is() {
    let (mut s, d, [a, b, _]) = library("quality-command");
    look(&mut s, a, 0.05, CLEAR);
    look(&mut s, a, 0.1, NO_FACE);
    let r = s.execute("faces.quality", &json!({"id": a.0})).unwrap();
    let faces = r["faces"].as_array().unwrap();
    assert_eq!(faces.len(), 6, "every face of the photo, named ones too: {r}");
    let cut = r["cut"].as_f64().unwrap();
    assert!(faces[0]["quality"].as_f64().unwrap() > cut && faces[0]["last"] == false, "{r}");
    assert!(faces[1]["quality"].as_f64().unwrap() < cut && faces[1]["last"] == true, "{r}");
    assert!(faces[2]["quality"].is_null() && faces[2]["last"] == false, "not measured: {r}");
    let one = s.execute("faces.quality", &json!({"id": a.0, "index": 1})).unwrap();
    assert_eq!(one["faces"], json!([faces[1]]));
    let totals = s.execute("faces.quality", &json!({})).unwrap();
    assert!(totals["measured"] == 2 && totals["faces"].is_null(), "{totals}");
    for bad in [json!({"id": b.0, "index": 99}), json!({"id": 987_654}), json!({"id": a.0, "index": "x"}), json!({"restart": 1})] {
        assert!(s.execute("faces.quality", &bad).is_err(), "{bad}");
    }
    let _ = std::fs::remove_dir_all(&d);
}

/// Put a detector in the models folder that never finds a face, as if it had just been downloaded: every box measured with it is
/// one without a face.
fn add_blind_detector(d: &Path) {
    let home = d.join("models").join(lightcraft_faces::known::YUNET_ID);
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(home.join("model.onnx"), lightcraft_faces::synthetic::tiny_detector_model()).unwrap();
    std::fs::write(home.join("face-model.json"), serde_json::to_vec(&lightcraft_faces::synthetic::tiny_detector_manifest()).unwrap()).unwrap();
}

/// A library on disk with a face in each of its three photos, embedded before there was a detector, so none is measured.
fn scanned_before(name: &str) -> (Session, std::path::PathBuf, std::path::PathBuf, [PhotoId; 3]) {
    let d = temp(name);
    let (mut s, lib) = fresh_library(&d, 64);
    let (a, b, c) = import_three_photos(&mut s, &d);
    for id in [a, b, c] {
        set_regions(&mut s, id, vec![region(0.3, None)]);
    }
    s.execute("faces.index", &json!({"budgetMs": 600_000})).unwrap();
    assert_eq!((s.faces.index.len(), s.faces.quality.len()), (3, 0));
    add_blind_detector(&d);
    (s, d, lib, [a, b, c])
}

fn pump(s: &mut Session, pace: &str) -> Value {
    s.execute("faces.pump", &json!({"pace": pace})).unwrap()
}

/// Pump until `done` says so.
fn pump_until(s: &mut Session, done: impl Fn(&Session, &Value) -> bool) -> Value {
    let until = Instant::now() + Duration::from_secs(120);
    loop {
        let r = pump(s, "normal");
        if done(s, &r) {
            return r;
        }
        assert!(Instant::now() < until, "it never got there: {r}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn row(s: &mut Session) -> Option<Value> {
    let r = s.execute("activity.list", &json!({})).unwrap();
    r["tasks"].as_array().unwrap().iter().find(|t| t["kind"] == "faceQuality").cloned()
}

#[test]
fn faces_scanned_before_are_measured_in_the_background_once_and_their_embeddings_are_left_alone() {
    let (mut s, d, lib, _) = scanned_before("quality-backfill");
    let embeddings = s.faces.index.path.clone().unwrap();
    let was = (std::fs::read(&embeddings).unwrap(), s.faces.index.generation);
    assert!(last(&ask(&mut s)).is_empty(), "until then they keep their places");
    let r = pump(&mut s, "pause");
    assert_eq!((r["measuringPhotos"].clone(), r["pendingPhotos"].clone()), (json!(3), json!(0)), "it is no scan of photos: {r}");
    assert_eq!(row(&mut s).unwrap()["cancellable"], true);
    let revision = r["qualityRevision"].clone();
    let r = pump_until(&mut s, |_, r| r["measuringPhotos"] == 0);
    assert_ne!(r["qualityRevision"], revision, "who shows the list can tell that it changed");
    assert!(row(&mut s).is_none());
    assert_eq!(s.faces.quality.len(), 3);
    assert_eq!(ask(&mut s)["last"], 3, "this detector sees no face in any of them");
    s.close_library().unwrap();
    assert_eq!(std::fs::read(&embeddings).unwrap(), was.0, "no face was embedded and stored again");
    // the next session has them
    s.open_library(&lib, false).unwrap();
    let r = pump_until(&mut s, |s, _| s.faces.index.len() == 3);
    assert_eq!((s.faces.quality.len(), r["measuringPhotos"].clone()), (3, json!(0)), "{r}");
    drop(s);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn measuring_can_be_cancelled_and_goes_on_where_it_was_when_asked_or_at_the_next_launch() {
    let (mut s, d, lib, [a, _, _]) = scanned_before("quality-cancel");
    look(&mut s, a, 0.3, CLEAR);
    let r = pump(&mut s, "pause");
    assert_eq!(r["measuringPhotos"], 2, "only those not measured: {r}");
    let id = row(&mut s).unwrap()["id"].clone();
    s.execute("activity.cancel", &json!({"id": id})).unwrap();
    for _ in 0..3 {
        assert_eq!(pump(&mut s, "normal")["measuringPhotos"], 0);
    }
    assert!(row(&mut s).is_none() && s.faces.quality.len() == 1);
    assert_eq!(s.execute("faces.quality", &json!({})).unwrap()["stopped"], true);
    // asked for again
    let r = s.execute("faces.quality", &json!({"restart": true})).unwrap();
    assert_eq!(r["stopped"], false);
    assert_eq!(pump(&mut s, "pause")["measuringPhotos"], 2);
    // or in the next session, without being asked
    let id = row(&mut s).unwrap()["id"].clone();
    s.execute("activity.cancel", &json!({"id": id})).unwrap();
    pump(&mut s, "normal");
    s.close_library().unwrap();
    s.open_library(&lib, false).unwrap();
    pump_until(&mut s, |s, _| s.faces.quality.len() == 3);
    assert!(s.faces.quality.get(a.0, &region(0.3, None).rect).unwrap() > 1.0, "what was measured before is kept");
    drop(s);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_new_face_goes_before_the_measuring_and_is_measured_with_its_own_scan() {
    let (mut s, d, _, [a, b, _]) = scanned_before("quality-new-face");
    assert_eq!(pump(&mut s, "pause")["measuringPhotos"], 3);
    set_regions(&mut s, a, vec![region(0.3, None), region(0.6, None)]);
    pump(&mut s, "normal");
    assert!(s.faces.in_flight.contains(&a) && s.faces.backfill.in_flight.is_empty(), "the new face is what is worked on");
    let new = region(0.6, None).rect;
    pump_until(&mut s, |s, _| s.faces.index.len() == 4);
    assert!(s.faces.quality.get(a.0, &new).is_some(), "embedded and measured in one go");
    pump_until(&mut s, |s, _| s.faces.quality.len() == 4);
    // another file in the photo's place: what was measured of the old one is forgotten
    s.faces.content_replaced(b);
    assert!(s.faces.quality.get(b.0, &region(0.3, None).rect).is_none() && s.faces.quality.len() == 3);
    drop(s);
    let _ = std::fs::remove_dir_all(&d);
}

/// A picture of `docs/images` as the scan reads it: its bytes, width and height.
fn picture(name: &str) -> (Vec<u8>, usize, usize) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/images").join(name);
    let (img, _) = lightcraft_codecs::decode_jpeg_srgb8_fit(&std::fs::read(path).unwrap(), 2048, 2048).unwrap().unwrap();
    (img.data.iter().flat_map(|p| [p[0], p[1], p[2]]).collect(), img.width, img.height)
}

/// What the quality costs a face, on the CPU (`docs/faces.md`): needs `LC_YUNET_MODEL` and `LC_SFACE_MODEL`.
#[test]
#[ignore = "a measurement, not a check: needs the real models"]
fn face_quality_cost() {
    use lightcraft_faces::align::{Rgb, align_to_template};
    use lightcraft_faces::look::{self, CutOut};
    use lightcraft_faces::yunet::{Detector, Options};

    let model = |name: &str| std::env::var_os(name).unwrap_or_else(|| panic!("{name} is not set"));
    let detector = Detector::new(&std::fs::read(model("LC_YUNET_MODEL")).unwrap()).unwrap();
    let sface = lightcraft_faces::known::lookup(lightcraft_faces::known::SFACE_SHA256).unwrap();
    let embedder = lightcraft_faces::runtime::Embedder::load(Path::new(&model("LC_SFACE_MODEL")), &sface).unwrap();
    let (rgb, w, h) = picture("ba-migrant-mother.jpg");
    let img = Rgb { data: &rgb, width: w, height: h };
    let f = detector.detect(&rgb, w, h, &Options::default()).unwrap().remove(0);
    let crop = align_to_template(&img, &f.landmarks.map(|(x, y)| (x * w as f32, y * h as f32)), 112, 112).unwrap();
    let bounds = [f.x0 * w as f32, f.y0 * h as f32, f.x1 * w as f32, f.y1 * h as f32].map(f64::from);
    let cut = || CutOut::new(&img, (bounds[0], bounds[1], bounds[2], bounds[3])).unwrap();
    let sure = |cut: &CutOut| cut.sureness(&detector.detect_prepared(vec![cut.prepare(&detector).unwrap()], &look::options()).remove(0).unwrap());
    // the middle one of a few runs, in ms
    let time = |work: &dyn Fn()| {
        let mut all: Vec<f64> = (0..15)
            .map(|_| {
                let t = Instant::now();
                work();
                t.elapsed().as_secs_f64() * 1e3
            })
            .collect();
        all.sort_by(f64::total_cmp);
        all[all.len() / 2]
    };
    println!("the whole picture through the detector: {:.1} ms", time(&|| drop(detector.detect(&rgb, w, h, &Options::default()).unwrap())));
    println!("the face through the recognition model, as it is and mirrored: {:.1} ms", time(&|| drop(embedder.embed_faces(&[&crop]))));
    println!("cutting the face out: {:.1} ms", time(&|| drop(cut())));
    println!("the second look, upright: {:.1} ms", time(&|| assert!(sure(&cut()) > 0.0)));
    let turned = time(&|| {
        let a = cut();
        let (b, c) = (a.turned(), a.turned().turned());
        let d = c.turned();
        let _ = look::score(sure(&a), &[sure(&b), sure(&c), sure(&d)]);
    });
    println!("the second look, turned round too: {turned:.1} ms");
}

/// The picture turned a quarter clockwise.
fn turned((rgb, w, h): &(Vec<u8>, usize, usize)) -> (Vec<u8>, usize, usize) {
    let from = |x: usize, y: usize| ((h - 1 - x) * w + y) * 3;
    ((0..*w).flat_map(|y| (0..*h).map(move |x| (x, y))).flat_map(|(x, y)| rgb[from(x, y)..from(x, y) + 3].to_vec()).collect(), *h, *w)
}

/// The quality of boxes on real pictures (public domain, `docs/images`) with the real models: a clear face is over the cut
/// whichever way round the photo is, and boxes with no face in them are under it. Prints the figures.
#[test]
fn a_clear_face_is_over_the_cut_whichever_way_round_and_boxes_without_one_are_under_it() {
    use lightcraft_faces::align::{FaceCrop, Rgb, align_to_template, crop_box};
    use lightcraft_faces::look;
    use lightcraft_faces::yunet::{Detector, Options};
    use lightcraft_geom::Rect;

    use crate::faces_quality::{CUT, Qualities};

    let (Some(detector), Some(sface)) = (std::env::var_os("LC_YUNET_MODEL"), std::env::var_os("LC_SFACE_MODEL")) else {
        lightcraft_testkit::skip!(Model, "LC_YUNET_MODEL and LC_SFACE_MODEL are not set, so the quality is not checked on real pictures");
        return;
    };
    let detector = std::sync::Arc::new(Detector::new(&std::fs::read(detector).unwrap()).unwrap());
    let known = lightcraft_faces::known::lookup(lightcraft_faces::known::SFACE_SHA256).unwrap();
    let embedder = lightcraft_faces::runtime::Embedder::load(Path::new(&sface), &known).unwrap();
    let mut qualities = Qualities::default();
    qualities.reset(&format!("sface@{}", lightcraft_faces::known::SFACE_SHA256), None);
    // (look, length, quality) of a box, as the scan works them out
    let mut measure = |(rgb, w, h): &(Vec<u8>, usize, usize), rect: Rect| {
        let (w, h) = (*w, *h);
        let img = Rgb { data: rgb, width: w, height: h };
        let found = detector.detect(rgb, w, h, &look::options()).unwrap();
        let look = crate::faces_worker::second_looks(&detector, None, &img, &found, &[rect])[0].unwrap();
        let bounds = (rect.x0 as f32 * w as f32, rect.y0 as f32 * h as f32, rect.x1 as f32 * w as f32, rect.y1 as f32 * h as f32);
        let middle = ((rect.x0 + rect.x1) as f32 / 2.0, (rect.y0 + rect.y1) as f32 / 2.0);
        let there = |f: &&lightcraft_faces::yunet::Face| f.score >= 0.5 && f.x0 < middle.0 && middle.0 < f.x1 && f.y0 < middle.1 && middle.1 < f.y1;
        let crop = match found.iter().find(there) {
            Some(f) => align_to_template(&img, &f.landmarks.map(|(x, y)| (x * w as f32, y * h as f32)), 112, 112),
            None => crop_box(&img, FaceCrop { bounds, padding: 1.5, output_size: (112, 112) }),
        };
        let length = embedder.embed_faces(&[&crop.unwrap()]).remove(0).unwrap().length;
        qualities.insert(1, &rect, Some(Measured { look, length }));
        (look, length, qualities.get(1, &rect).unwrap())
    };
    let mut faces = Vec::new();
    for name in ["ba-migrant-mother.jpg", "grading-migrant-mother.jpg", "grid-pd.jpg"] {
        let mut photo = picture(name);
        for f in detector.detect(&photo.0, photo.1, photo.2, &Options { score: 0.6, ..Options::default() }).unwrap() {
            let mut rect = Rect { x0: f.x0.into(), y0: f.y0.into(), x1: f.x1.into(), y1: f.y1.into() };
            for quarter in 0..4 {
                let m = measure(&photo, rect);
                println!("{name}, {quarter} quarters: look {:.3}, length {:.1}, quality {:.3}", m.0, m.1, m.2);
                faces.push(m.2);
                photo = turned(&photo);
                rect = Rect { x0: 1.0 - rect.y1, y0: rect.x0, x1: 1.0 - rect.y0, y1: rect.x1 };
            }
        }
    }
    assert!(!faces.is_empty(), "the detector finds the faces");
    let mut others = Vec::new();
    for name in ["ba-tetons.jpg", "ba-blue-marble.jpg", "ba-earthrise.jpg"] {
        let photo = picture(name);
        for (i, side) in [60.0f64, 120.0, 240.0].into_iter().cycle().take(24).enumerate() {
            let (w, h) = (photo.1 as f64, photo.2 as f64);
            let (x, y) = ((i % 6) as f64 / 6.0, (i / 6) as f64 / 4.0);
            others.push(measure(&photo, Rect { x0: x, y0: y, x1: x + side * 0.8 / w, y1: y + side / h }).2);
        }
    }
    let (worst_face, best_other) = (faces.iter().copied().fold(f32::MAX, f32::min), others.iter().copied().fold(0.0, f32::max));
    println!("{} looks at faces, the lowest {worst_face:.3}; {} boxes without a face, the highest {best_other:.3}", faces.len(), others.len());
    assert!(worst_face >= CUT, "a clear face, however it lies: {worst_face}");
    assert!(best_other < CUT, "a box without a face: {best_other}");
}
