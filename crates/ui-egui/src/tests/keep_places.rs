//! The unnamed faces on screen keep their places when their list is sorted again. Driven through the control channel
//! on the real engine. Recognition is off here, so the engine lists the faces in photo order: the tests put another
//! order on the screen first, as a finished run of the background order would.

use std::sync::Arc;
use std::time::Duration;

use lightcraft_catalog::{Op, PhotoId};
use serde_json::{Value, json};

use crate::headless::Headless;
use crate::{LightcraftApp, Services};

const T: Duration = Duration::from_secs(20);

fn run(h: &mut Headless, command: &str, params: Value) -> Value {
    let r = h.request("engine.execute", json!({"command": command, "params": params}), T);
    assert_eq!(r["ok"], true, "{command}: {r}");
    h.step();
    h.step();
    h.settle(T);
    r["result"].clone()
}

/// The unnamed tiles on screen as `(photo, region)`, top to bottom, left to right, and the top of the first one.
fn tiles(h: &mut Headless) -> (Vec<(u64, usize)>, i64) {
    let r = h.request("ui.widgets", json!({"filter": "unnamed-face:"}), T);
    let mut out: Vec<(u64, usize, i64, i64)> = r["result"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|w| {
            let id = w["id"].as_str()?.strip_prefix("unnamed-face:")?;
            let (photo, index) = id.split_once(':')?;
            Some((photo.parse().ok()?, index.parse().ok()?, w["rect"][1].as_f64()? as i64, w["rect"][0].as_f64()? as i64))
        })
        .collect();
    out.sort_by_key(|(_, _, y, x)| (*y, *x));
    (out.iter().map(|t| (t.0, t.1)).collect(), out.first().map_or(0, |t| t.2))
}

/// The People view of the demo library with four unnamed faces in each of six photos, shown in the reverse of the
/// engine's order.
fn reversed() -> Headless {
    reversed_in([1000.0, 420.0])
}

fn reversed_in(size: [f32; 2]) -> Headless {
    let mut h = with_faces(size, 4);
    let (asked, list) = h.app.caches.unnamed.clone().expect("the list was asked for");
    let mut list = (*list).clone();
    assert_eq!(list.faces.len(), 24);
    list.faces.reverse();
    h.app.caches.unnamed = Some((asked, Arc::new(list)));
    h.step();
    h.step();
    h
}

/// The People view of the demo library with `per_photo` unnamed faces in each of six photos.
fn with_faces(size: [f32; 2], per_photo: u32) -> Headless {
    let services = Services { png: None, write_shared: Some(Arc::new(|_: &str, _: &[u8]| Ok(()))), ..Default::default() };
    let mut h = Headless::new(LightcraftApp::new(lightcraft_engine::Session::with_demo(), services), size, 1.0);
    h.settle(T);
    let ids: Vec<PhotoId> = h.app.session.catalog.photos().map(|p| p.id).take(6).collect();
    for id in ids {
        let mut meta = h.app.session.catalog.photo(id).unwrap().meta.clone();
        let apart = 0.8 / f64::from(per_photo);
        meta.regions = (0..per_photo)
            .map(|i| unnamed_region(lightcraft_geom::Rect { x0: 0.1 + apart * f64::from(i), y0: 0.2, x1: 0.2 + apart * f64::from(i), y1: 0.6 }))
            .collect();
        h.app.session.commit("setup", Op::SetMeta { id, meta: Box::new(meta) }).unwrap();
    }
    run(&mut h, "view.people", json!({}));
    h
}

fn unnamed_region(rect: lightcraft_geom::Rect) -> lightcraft_meta::Region {
    lightcraft_meta::Region { rect, kind: lightcraft_meta::RegionKind::Face, name: None, description: None }
}

/// With more unnamed faces than are listed, a new order can put the ones on the screen past the end of the list.
#[test]
fn faces_on_the_screen_stay_when_the_new_order_has_them_past_the_end_of_the_list() {
    use crate::panels::unnamed::UnnamedFace;
    let mut h = with_faces([1000.0, 420.0], 110);
    let (asked, list) = h.app.caches.unnamed.clone().unwrap();
    assert_eq!((list.total, list.faces.len()), (660, 600));
    // the order shown has the last faces of the engine's order first, those it does not list among them
    let mut all: Vec<UnnamedFace> = Vec::new();
    for photo in h.app.session.catalog.photos() {
        let faces = photo.meta.regions.iter().enumerate().filter(|(_, r)| r.name.is_none());
        all.extend(faces.map(|(index, r)| UnnamedFace { photo: photo.id.0, index, rect: r.rect, view: r.rect, suggestion: None }));
    }
    all.sort_by_key(|f| std::cmp::Reverse((f.photo, f.index)));
    all.truncate(600);
    h.app.caches.unnamed = Some((asked, Arc::new(crate::panels::unnamed::Unnamed { faces: all, ..(*list).clone() })));
    h.step();
    h.step();
    let (before, _) = tiles(&mut h);
    assert!(before.len() >= 6 && before.iter().all(|f| !list.faces.iter().any(|l| (l.photo, l.index) == *f)), "{before:?}");
    let named = before[1];
    run(&mut h, "faces.nameFaces", json!({"faces": [{"photo": named.0, "index": named.1}], "name": "Ann Lee"}));
    let (after, _) = tiles(&mut h);
    let mut expected = before.clone();
    expected.remove(1);
    assert_eq!(after.get(..expected.len()), Some(&expected[..]), "the next face took its place and nothing else moved");
    run(&mut h, "edit.undo", json!({}));
    assert_eq!(tiles(&mut h).0.get(..before.len()), Some(&before[..]), "the face is back where it was");
}

/// The last row of the grid has one face, and the view is scrolled to the end: a face named higher up empties that row,
/// and the page keeps its length, or the view would jump up.
#[test]
fn a_last_row_that_emptied_at_the_end_of_the_page_does_not_move_the_unnamed_faces() {
    let mut h = reversed();
    let name = |h: &mut Headless, ids: &[(String, [i64; 2])]| {
        let faces: Vec<Value> = ids
            .iter()
            .map(|(id, _)| {
                let (photo, index) = id.strip_prefix("unnamed-face:").unwrap().split_once(':').unwrap();
                json!({"photo": photo.parse::<u64>().unwrap(), "index": index.parse::<usize>().unwrap()})
            })
            .collect();
        run(h, "faces.nameFaces", json!({"faces": faces, "name": "Ann Lee"}));
    };
    let at_top = places(&mut h);
    let cols = at_top.iter().take_while(|p| p.1[1] == at_top[0].1[1]).count();
    assert!(cols >= 3, "{at_top:?}");
    // (at least one, so that she has a card before the faces are looked at)
    let over = (24 - 1) % cols;
    name(&mut h, &at_top[..if over == 0 { cols } else { over }]);
    let start = places(&mut h);
    to_the_end(&mut h, "unnamed-face:");
    let before = places(&mut h);
    assert_ne!(before, start, "the view scrolled");
    let last = before.len() - 1;
    assert!(before[last].1[1] > before[last - 1].1[1], "one face in the last row: {before:?}");
    name(&mut h, &before[last - 2..last - 1]);
    for _ in 0..6 {
        let after = places(&mut h);
        assert_eq!(after.len(), last, "the last row is gone");
        for (i, (id, at)) in after.iter().enumerate() {
            let was = &before[if i < last - 2 { i } else { i + 1 }].0;
            assert_eq!(id, was);
            assert!(at[0] == before[i].1[0] && (at[1] - before[i].1[1]).abs() <= 1, "{id}: {at:?}, place {i} was at {:?}", before[i].1);
        }
        h.step();
    }
}

/// After a confirmation the engine lists the faces of More again as it is done with them: one it has not come to yet keeps
/// its tile, and only the finished list says who left.
#[test]
fn a_face_of_more_that_is_not_compared_again_yet_keeps_its_place() {
    use crate::panels::person::{Face, PersonPage, place_more};
    let mut h = on_her_page();
    let photo = h.app.session.catalog.photos().nth(1).unwrap().id;
    let own = |i: usize| lightcraft_geom::Rect { x0: 0.1 * i as f64, y0: 0.2, x1: 0.1 * i as f64 + 0.1, y1: 0.6 };
    let mut meta = h.app.session.catalog.photo(photo).unwrap().meta.clone();
    meta.regions = (0..4).map(|i| unnamed_region(own(i))).collect();
    h.app.session.commit("setup", Op::SetMeta { id: photo, meta: Box::new(meta) }).unwrap();
    show_page(&mut h, 1, 0);
    let page = (*h.app.caches.person_page.as_ref().unwrap().4).clone();
    let answer = |more: &[usize], done: usize| PersonPage {
        more: more.iter().map(|i| Face { photo: photo.0, index: *i, region: own(*i), rect: own(*i), score: 0.9 }).collect(),
        matching: (done, 3),
        ..page.clone()
    };
    let put = |h: &mut Headless, page: PersonPage| {
        let (revision, indexed) = (h.app.session.catalog.revision, h.app.session.face_index_generation());
        h.app.caches.person_page = Some(("Ann Lee".into(), revision, indexed, 0.0, Arc::new(page)));
        h.step();
        h.step();
    };
    let take_in = |h: &mut Headless, mut page: PersonPage| {
        let old = h.app.caches.person_page.as_ref().unwrap().4.clone();
        let shown = h.app.caches.more_seen.shown.unwrap();
        place_more(&mut h.app, &mut page, &old.more, shown);
        put(h, page);
    };
    let left = |h: &mut Headless| -> Vec<(String, i64)> {
        let r = h.request("ui.widgets", json!({"filter": "more-face:"}), T);
        let tile = |w: &Value| Some((w["id"].as_str()?.to_string(), w["rect"][0].as_f64()? as i64));
        let mut out: Vec<(String, i64)> = r["result"].as_array().unwrap().iter().filter_map(tile).collect();
        out.sort_by_key(|t| t.1);
        out
    };
    let id = |i: usize| format!("more-face:{}:{i}", photo.0);
    put(&mut h, answer(&[0, 1, 2, 3], 3));
    let at: Vec<i64> = left(&mut h).iter().map(|t| t.1).collect();
    assert_eq!(at.len(), 4);
    h.app.session.execute("faces.setName", &json!({"id": photo.0, "index": 0, "name": "Ann Lee"})).unwrap();
    // the engine is done with the last two
    take_in(&mut h, answer(&[3, 2], 2));
    let partly = [(id(1), at[0]), (id(2), at[1]), (id(3), at[2])];
    assert_eq!(left(&mut h), partly, "the face after the confirmed one is in its place");
    // its score is an old one, so ↑ on it confirms nothing
    gesture(&mut h, "ui.clickWidget", json!({"id": format!("more-face-above:{}:1", photo.0)}));
    h.step();
    assert!((1..4).all(|i| region(&h, (photo.0, i)).1.is_none()), "nothing was named");
    assert_eq!(left(&mut h), partly);
    // and then with all of them
    take_in(&mut h, answer(&[3, 2, 1], 3));
    assert_eq!(left(&mut h), partly);
    assert!(h.app.caches.person_page.as_ref().unwrap().4.uncompared.is_empty());
    // a finished list without a face says that it left
    take_in(&mut h, answer(&[3, 1], 3));
    assert_eq!(left(&mut h), [(id(1), at[0]), (id(3), at[1])]);
    // ↑ on a face with a new score leaves out one with an old score, though that is as high
    take_in(&mut h, answer(&[3], 2));
    assert_eq!(left(&mut h), [(id(1), at[0]), (id(3), at[1])]);
    gesture(&mut h, "ui.clickWidget", json!({"id": format!("more-face-above:{}:3", photo.0)}));
    h.step();
    assert_eq!((region(&h, (photo.0, 1)).1, region(&h, (photo.0, 3)).1), (None, Some("Ann Lee".into())));
}

#[test]
fn a_named_face_leaves_and_the_others_stay_where_they_are_and_undo_puts_it_back() {
    let mut h = reversed();
    let (before, _) = tiles(&mut h);
    assert!(before.len() >= 6, "several tiles are on screen: {before:?}");
    assert!(before[0] > before[1], "in the order put there, not the engine's: {before:?}");
    let named = before[1];
    run(&mut h, "faces.nameFaces", json!({"faces": [{"photo": named.0, "index": named.1}], "name": "Ann Lee"}));
    let (after, _) = tiles(&mut h);
    let mut expected = before.clone();
    expected.remove(1);
    assert_eq!(after.get(..expected.len()), Some(&expected[..]), "the next face took its place and nothing else moved");
    run(&mut h, "edit.undo", json!({}));
    let (undone, _) = tiles(&mut h);
    assert_eq!(undone.get(..before.len()), Some(&before[..]), "the face is back where it was");
}

#[test]
fn an_undo_after_every_face_was_named_brings_the_list_back_in_the_order_it_had() {
    let mut h = reversed();
    let listed = |h: &Headless| -> Vec<(u64, usize)> { h.app.caches.unnamed.as_ref().unwrap().1.faces.iter().map(|f| (f.photo, f.index)).collect() };
    let before = listed(&h);
    let faces: Vec<Value> = before.iter().map(|(photo, index)| json!({"photo": photo, "index": index})).collect();
    run(&mut h, "faces.nameFaces", json!({"faces": faces, "name": "Ann Lee"}));
    assert!(listed(&h).is_empty() && tiles(&mut h).0.is_empty(), "every face has a name");
    run(&mut h, "edit.undo", json!({}));
    assert_eq!(listed(&h), before, "not in the engine's order");
}

#[test]
fn opening_people_again_shows_the_faces_in_the_engines_order() {
    let mut h = reversed();
    let named = tiles(&mut h).0[0];
    run(&mut h, "faces.nameFaces", json!({"faces": [{"photo": named.0, "index": named.1}], "name": "Ann Lee"}));
    let (kept, _) = tiles(&mut h);
    assert!(kept[0] > kept[1], "the faces kept their places: {kept:?}");
    run(&mut h, "view.photoGrid", json!({}));
    for _ in 0..3 {
        h.step();
    }
    run(&mut h, "view.people", json!({}));
    let (again, _) = tiles(&mut h);
    assert!(again.len() > 1 && again.is_sorted(), "in the engine's order: {again:?}");
}

#[test]
fn an_off_screen_screenshot_leaves_the_faces_where_they_are() {
    let mut h = reversed();
    let named = tiles(&mut h).0[0];
    run(&mut h, "faces.nameFaces", json!({"faces": [{"photo": named.0, "index": named.1}], "name": "Ann Lee"}));
    let (kept, _) = tiles(&mut h);
    assert!(kept[0] > kept[1], "the faces kept their places: {kept:?}");
    let ctx = h.view.ctx.clone();
    h.app.headless_screenshot(&ctx, false);
    h.step();
    h.step();
    assert_eq!(tiles(&mut h).0, kept);
}

/// The tiles whose id starts with `prefix`: the id and the top, top to bottom.
fn tops(h: &mut Headless, prefix: &str) -> Vec<(String, i64)> {
    let r = h.request("ui.widgets", json!({"filter": prefix}), T);
    let mut out: Vec<(String, i64)> = r["result"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|w| Some((w["id"].as_str().filter(|id| id.starts_with(prefix))?.to_string(), w["rect"][1].as_f64()? as i64)))
        .collect();
    out.sort_by_key(|t| t.1);
    out
}

/// The app on the page of Ann Lee.
fn on_her_page() -> Headless {
    let services = Services { png: None, write_shared: Some(Arc::new(|_: &str, _: &[u8]| Ok(()))), ..Default::default() };
    let mut h = Headless::new(LightcraftApp::new(lightcraft_engine::Session::with_demo(), services), [1000.0, 700.0], 1.0);
    h.settle(T);
    run(&mut h, "view.person", json!({"name": "Ann Lee"}));
    h
}

/// Her page as the engine gives it with recognition on: `confirmed` faces of hers, and `more` that look like her.
fn show_page(h: &mut Headless, confirmed: usize, more: usize) {
    put_page(h, confirmed, 0..more);
    h.step();
    h.step();
}

/// The same, to be drawn by the next step, with the boxes number `more` of the other photo under More. They are numbered
/// from 0, as they are once the boxes before them were removed.
fn put_page(h: &mut Headless, confirmed: usize, more: std::ops::Range<usize>) {
    use crate::panels::person::{Face, PersonPage};
    let ids: Vec<PhotoId> = h.app.session.catalog.photos().map(|p| p.id).take(2).collect();
    let rect = lightcraft_geom::Rect { x0: 0.2, y0: 0.2, x1: 0.5, y1: 0.6 };
    let own = |number: usize| lightcraft_geom::Rect { x0: 0.001 * number as f64, ..rect };
    let face = |photo: PhotoId, index: usize, number: usize| Face { photo: photo.0, index, region: own(number), rect, score: 0.9 };
    let page = PersonPage {
        name: "Ann Lee".into(),
        total: confirmed,
        confirmed: (0..confirmed).map(|i| face(ids[0], i, i)).collect(),
        more: more.enumerate().map(|(i, number)| face(ids[1], i, number)).collect(),
        ready: true,
        ..Default::default()
    };
    let (revision, indexed) = (h.app.session.catalog.revision, h.app.session.face_index_generation());
    h.app.caches.person_page = Some(("Ann Lee".into(), revision, indexed, 0.0, Arc::new(page)));
}

/// How many confirmed faces there are in a row of her page.
fn faces_per_row(h: &mut Headless) -> usize {
    show_page(h, 60, 60);
    let tiles = tops(h, "person-face:");
    tiles.iter().take_while(|t| t.1 == tiles[0].1).count()
}

/// Her page with `more` faces under More, scrolled to near its end; the number of confirmed faces, in full rows.
fn near_the_end(h: &mut Headless, more: usize) -> usize {
    let confirmed = 12 * faces_per_row(h);
    show_page(h, confirmed, more);
    to_the_end(h, "person-face:");
    gesture(h, "ui.scroll", json!({"dy": 30.0}));
    come_to_rest(h);
    confirmed
}

#[test]
fn an_undo_after_all_of_more_was_confirmed_brings_it_back_where_it_was_on_the_screen() {
    for more in [1, 30] {
        let mut h = on_her_page();
        let confirmed = near_the_end(&mut h, more);
        let before = tops(&mut h, "more-face:");
        assert!(!before.is_empty(), "More is in view");
        show_page(&mut h, confirmed + more, 0);
        come_to_rest(&mut h);
        assert!(!tops(&mut h, "person-face:").is_empty(), "the view is not left on an empty part of the page");
        show_page(&mut h, confirmed, more);
        assert_eq!(tops(&mut h, "more-face:"), before, "{more} faces");
    }
}

#[test]
fn an_undo_does_not_move_the_confirmed_faces_someone_scrolled_to_meanwhile() {
    let mut h = on_her_page();
    let confirmed = near_the_end(&mut h, 1);
    show_page(&mut h, confirmed + 1, 0);
    gesture(&mut h, "ui.scroll", json!({"dy": 450.0}));
    come_to_rest(&mut h);
    let before = tops(&mut h, "person-face:");
    show_page(&mut h, confirmed, 1);
    assert!(tops(&mut h, "more-face:").is_empty(), "More is below the window");
    assert_eq!(tops(&mut h, "person-face:"), before);
}

#[test]
fn an_undo_after_every_face_was_named_brings_them_back_where_they_were_on_the_screen() {
    let mut h = reversed();
    let over = places(&mut h)[0].1;
    gesture(&mut h, "ui.move", json!({"x": over[0] + 5, "y": over[1] + 5}));
    gesture(&mut h, "ui.scroll", json!({"dy": -60.0}));
    come_to_rest(&mut h);
    let before = places(&mut h);
    assert_ne!(before[0].1, over, "the view scrolled");
    let list = h.app.caches.unnamed.as_ref().unwrap().1.clone();
    let faces: Vec<Value> = list.faces.iter().map(|f| json!({"photo": f.photo, "index": f.index})).collect();
    run(&mut h, "faces.nameFaces", json!({"faces": faces, "name": "Ann Lee"}));
    come_to_rest(&mut h);
    assert!(places(&mut h).is_empty());
    run(&mut h, "edit.undo", json!({}));
    assert_eq!(places(&mut h), before);
}

#[test]
fn a_screenshot_taken_before_the_next_frame_does_not_use_up_the_scroll_of_a_new_row() {
    let mut h = on_her_page();
    let per_row = faces_per_row(&mut h);
    show_page(&mut h, per_row, 60);
    let before = tops(&mut h, "more-face:");
    put_page(&mut h, per_row + 1, 0..60);
    let ctx = h.view.ctx.clone();
    h.app.headless_screenshot(&ctx, false);
    h.step();
    h.step();
    let after = tops(&mut h, "more-face:");
    let top = after.iter().find(|t| t.0 == before[0].0).expect("still in view").1;
    assert!((top - before[0].1).abs() <= 1, "{:?}, then {top}", before[0]);
}

#[test]
fn a_face_hidden_from_more_stays_hidden_when_the_boxes_of_its_photo_are_numbered_anew() {
    let mut h = on_her_page();
    show_page(&mut h, 1, 5);
    let photo = h.app.session.catalog.photos().nth(1).unwrap().id.0;
    let listed = |h: &mut Headless| tops(h, "more-face:").into_iter().map(|t| t.0).collect::<std::collections::BTreeSet<_>>();
    // the × of box number 2, at the top right of its tile
    gesture(&mut h, "ui.clickWidget", json!({"id": format!("more-face:{photo}:2"), "fx": 0.9, "fy": 0.1}));
    h.step();
    h.step();
    let id = |index: usize| format!("more-face:{photo}:{index}");
    assert_eq!(listed(&mut h), [id(0), id(1), id(3), id(4)].into());
    // box number 0 is removed: the hidden one is number 1 of what is left
    put_page(&mut h, 1, 1..5);
    h.step();
    h.step();
    assert_eq!(listed(&mut h), [id(0), id(2), id(3)].into());
}

/// The box of the region `face` (photo, index), and the name it has.
fn region(h: &Headless, face: (u64, usize)) -> (lightcraft_geom::Rect, Option<String>) {
    let r = &h.app.session.catalog.photo(PhotoId(face.0)).unwrap().meta.regions[face.1];
    (r.rect, r.name.clone())
}

#[test]
fn a_selected_face_stays_selected_when_an_earlier_box_of_its_photo_is_removed_in_the_loupe() {
    let mut h = reversed();
    let face = tiles(&mut h).0.into_iter().find(|f| f.1 == 2).unwrap();
    let own = region(&h, face).0;
    gesture(&mut h, "ui.clickWidget", json!({"id": format!("unnamed-face:{}:2", face.0)}));
    let selected = |h: &Headless| h.app.ui.unnamed_selected.keys().copied().collect::<Vec<_>>();
    assert_eq!(selected(&h), [face]);
    run(&mut h, "view.detail", json!({}));
    run(&mut h, "photo.removeRegion", json!({"id": face.0, "index": 0}));
    run(&mut h, "view.people", json!({}));
    assert_eq!(selected(&h), [(face.0, 1)], "the same face, by its number now");
    // another box goes, and Enter comes in the very next frame
    h.app.ui.unnamed_name = "Bo Ray".into();
    h.app.ui.unnamed_focus = true;
    h.step();
    h.step();
    h.app.session.execute("photo.removeRegion", &json!({"id": face.0, "index": 0})).unwrap();
    let enter = egui::Event::Key { key: egui::Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE };
    h.events.push(enter);
    h.step();
    assert_eq!(region(&h, (face.0, 0)), (own, Some("Bo Ray".into())), "the face that was selected has the name");
    assert_eq!(region(&h, (face.0, 1)).1, None);
}

#[test]
fn a_selection_does_not_pass_to_the_face_that_takes_the_number_of_a_removed_one() {
    let mut h = reversed();
    let face = tiles(&mut h).0.into_iter().find(|f| f.1 == 1).unwrap();
    gesture(&mut h, "ui.clickWidget", json!({"id": format!("unnamed-face:{}:1", face.0)}));
    assert_eq!(h.app.ui.unnamed_selected.len(), 1);
    run(&mut h, "photo.removeRegion", json!({"id": face.0, "index": 1}));
    assert!(h.app.ui.unnamed_selected.is_empty());
}

#[test]
fn a_new_row_of_confirmed_faces_does_not_move_more_on_the_screen() {
    let mut h = on_her_page();
    let per_row = faces_per_row(&mut h);
    // one full row, and More below it
    show_page(&mut h, per_row, 60);
    let before = tops(&mut h, "more-face:");
    let (first, top) = before.first().cloned().expect("More is in view");
    show_page(&mut h, per_row + 1, 60);
    let after = tops(&mut h, "more-face:");
    let top_after = after.iter().find(|t| t.0 == first).expect("still in view").1;
    assert!((top_after - top).abs() <= 1, "at the same height on the screen: {top}, then {top_after}");
}

#[test]
fn a_row_of_more_that_emptied_at_the_end_of_the_page_does_not_move_the_others() {
    let mut h = on_her_page();
    show_page(&mut h, 1, 60);
    to_the_end(&mut h, "more-face:");
    let before = tops(&mut h, "more-face:");
    let (first, last) = (before.first().cloned().unwrap(), before.last().cloned().unwrap());
    let in_last_row = before.iter().filter(|t| t.1 == last.1).count();
    show_page(&mut h, 1, 60 - in_last_row);
    for _ in 0..6 {
        let after = tops(&mut h, "more-face:");
        assert_eq!(after.len(), before.len() - in_last_row, "the last row is gone");
        assert!((after[0].1 - first.1).abs() <= 1 && after[0].0 == first.0, "{first:?}, then {:?}", after[0]);
        h.step();
    }
}

#[test]
fn a_new_row_of_person_cards_does_not_move_the_faces_on_the_screen() {
    let mut h = reversed();
    let (before, top) = tiles(&mut h);
    let named = before[0];
    // the first person: a row of cards appears above the faces
    run(&mut h, "faces.nameFaces", json!({"faces": [{"photo": named.0, "index": named.1}], "name": "Ann Lee"}));
    let (after, top_after) = tiles(&mut h);
    assert_eq!(after.first(), before.get(1), "the next face took its place");
    // (to the pixel: the tops are whole pixels of positions that are not, and a row of cards is a hundred or more)
    assert!((top_after - top).abs() <= 1, "at the same height on the screen: {top}, then {top_after}");
}

/// The left and top of every unnamed tile on screen, by id, top to bottom, left to right.
fn places(h: &mut Headless) -> Vec<(String, [i64; 2])> {
    let r = h.request("ui.widgets", json!({"filter": "unnamed-face:"}), T);
    let mut out: Vec<(String, [i64; 2])> = r["result"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|w| Some((w["id"].as_str()?.to_string(), [w["rect"][0].as_f64()? as i64, w["rect"][1].as_f64()? as i64])))
        .collect();
    out.sort_by_key(|(_, [x, y])| (*y, *x));
    out
}

fn gesture(h: &mut Headless, method: &str, params: Value) {
    let r = h.request(method, params, T);
    assert_eq!(r["ok"], true, "{method}: {r}");
}

/// The tile `id` is at `at` in each of the next frames, not only once the view has settled.
#[track_caller]
fn stays(h: &mut Headless, id: &str, at: [i64; 2], when: &str) {
    for frame in 0..6 {
        let now = places(h).into_iter().find(|p| p.0 == id).unwrap_or_else(|| panic!("{when}: {id} is not on screen")).1;
        assert!(now[0] == at[0] && (now[1] - at[1]).abs() <= 1, "{when}, look {frame}: {id} was at {at:?} and is at {now:?}");
        h.step();
    }
}

/// Click a face, type a name that lists a matching person on the way, press Enter: no tile moves, and the next face is
/// where the named one was. Again right after, at the same spot.
fn name_two_faces_through_the_bar(size: [f32; 2], scrolled: f32) {
    let mut h = reversed_in(size);
    let first = tiles(&mut h).0[0];
    run(&mut h, "faces.nameFaces", json!({"faces": [{"photo": first.0, "index": first.1}], "name": "Ann Lee"}));
    let over = places(&mut h)[0].1;
    let scroll = |h: &mut Headless, dy: f32| {
        gesture(h, "ui.move", json!({"x": over[0] + 5, "y": over[1] + 5}));
        gesture(h, "ui.scroll", json!({"dy": dy}));
        for _ in 0..60 {
            h.step();
        }
        h.settle(T);
    };
    scroll(&mut h, 5000.0);
    let at_top = places(&mut h);
    if scrolled > 0.0 {
        scroll(&mut h, -scrolled);
        assert_ne!(places(&mut h), at_top, "the view scrolled");
    }
    for _ in 0..2 {
        let before = places(&mut h);
        // (a tile of the second row in view: the bar covers part of the first)
        let i = before.iter().position(|p| p.1[1] > before[0].1[1]).expect("two rows are in view");
        let ((face, at), (next, next_at)) = (before[i].clone(), before[i + 1].clone());
        gesture(&mut h, "ui.clickWidget", json!({"id": face}));
        h.step();
        assert_eq!(h.app.ui.unnamed_selected.len(), 1);
        stays(&mut h, &face, at, "selected");
        gesture(&mut h, "ui.text", json!({"text": "Ann"}));
        stays(&mut h, &face, at, "a matching name is listed");
        let r = h.request("ui.widgets", json!({"filter": "unnamed:pick:"}), T);
        assert_eq!(r["result"].as_array().map(Vec::len), Some(1), "{r}");
        gesture(&mut h, "ui.text", json!({"text": " Lee"}));
        stays(&mut h, &next, next_at, "the whole name is typed");
        gesture(&mut h, "ui.key", json!({"key": "Enter"}));
        h.step();
        assert!(h.app.ui.unnamed_selected.is_empty(), "the face was named");
        stays(&mut h, &next, at, "named: the next face took its place");
    }
}

#[test]
fn the_naming_bar_does_not_move_the_faces_at_the_top_of_the_view() {
    name_two_faces_through_the_bar([1000.0, 700.0], 0.0);
}

#[test]
fn the_naming_bar_does_not_move_the_faces_of_a_scrolled_view() {
    name_two_faces_through_the_bar([1000.0, 700.0], 60.0);
}

#[test]
fn the_naming_bar_does_not_move_faces_that_all_fit_in_the_view() {
    name_two_faces_through_the_bar([1000.0, 1300.0], 0.0);
}

/// Scroll to the end of the page with the wheel, over a tile whose id starts with `prefix`.
fn to_the_end(h: &mut Headless, prefix: &str) {
    let r = h.request("ui.widgets", json!({"filter": prefix}), T);
    let over = &r["result"][0]["rect"];
    gesture(h, "ui.move", json!({"x": over[0].as_f64().unwrap() + 5.0, "y": over[1].as_f64().unwrap() + 5.0}));
    gesture(h, "ui.scroll", json!({"dy": -9000.0}));
    come_to_rest(h);
}

fn come_to_rest(h: &mut Headless) {
    for _ in 0..60 {
        h.step();
    }
    h.settle(T);
}

/// Fingers on a trackpad pull the page past its end and let it go: it comes back to where it ended.
#[track_caller]
fn a_pull_past_the_end_comes_back(h: &mut Headless, prefix: &str) {
    to_the_end(h, prefix);
    let at_the_end = tops(h, prefix);
    assert!(!at_the_end.is_empty());
    gesture(h, "ui.scroll", json!({"dy": 0.0, "source": "trackpad", "phase": "start"}));
    for _ in 0..5 {
        gesture(h, "ui.scroll", json!({"dy": -80.0, "source": "trackpad"}));
        h.step();
    }
    assert_ne!(tops(h, prefix), at_the_end, "past the end");
    gesture(h, "ui.scroll", json!({"dy": 0.0, "source": "trackpad", "phase": "end"}));
    come_to_rest(h);
    assert_eq!(tops(h, prefix), at_the_end);
}

#[test]
fn scrolling_past_the_last_face_does_not_make_the_page_longer() {
    a_pull_past_the_end_comes_back(&mut reversed_in([1000.0, 700.0]), "unnamed-face:");
}

#[test]
fn scrolling_past_the_last_face_of_more_does_not_make_a_persons_page_longer() {
    let mut h = on_her_page();
    show_page(&mut h, 1, 60);
    a_pull_past_the_end_comes_back(&mut h, "more-face:");
}
