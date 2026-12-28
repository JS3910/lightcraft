//! The keyword set's buttons.

use serde_json::json;

use super::{all_have, ask, give, has, none_has, rect, two_selected};
use crate::headless::Headless;

/// The keyword set's buttons say whether the selection has each keyword, as their ⌥1–⌥9 toggle it
/// on the selection: on when every selected photo has it, partly on when only some do.
#[test]
fn keyword_set_buttons_reflect_the_selection() {
    let (mut h, _) = two_selected();
    let sets = h.app.session.execute("keyword.sets", &json!({})).unwrap();
    let at = |k: &str| sets["keywords"].as_array().unwrap().iter().position(|x| x == k).map(|i| i + 1).unwrap_or_else(|| panic!("{k} in {sets}"));
    assert!(has(&h, &format!("kwSetOn:{}", at("beach"))), "both have beach");
    assert!(has(&h, &format!("kwSetSome:{}", at("Weddings"))), "only the active one has Weddings");
    assert!(!has(&h, &format!("kwSetOn:{}", at("Weddings"))));
}

/// Two photos selected, "beach" on both and "Weddings" on the first, with a set of these two and
/// "Harbour", which neither photo has, on places 1 to 3.
fn with_a_set() -> (Headless, Vec<u64>) {
    let (mut h, ids) = two_selected();
    let set = json!({"name": "Coast", "keywords": ["beach", "Weddings", "Harbour"]});
    ask(&mut h, "engine.execute", json!({"command": "keyword.saveSet", "params": set}));
    ask(&mut h, "engine.execute", json!({"command": "keyword.useSet", "params": {"name": "Coast"}}));
    (h, ids)
}

/// Place `n` of the set as it is painted.
fn painted(h: &Headless, n: usize) -> Vec<egui::Color32> {
    let (image, r) = (h.paint(), rect(h, &format!("kwSet:{n}")));
    let (xs, ys) = (r.left().round() as usize..r.right().round() as usize, r.top().round() as usize..r.bottom().round() as usize);
    ys.flat_map(|y| xs.clone().map(move |x| (x, y))).map(|(x, y)| image.pixels[y * image.size[0] + x]).collect()
}

/// A keyword of the set looks different on all, on some and on none of the selected photos.
#[test]
fn a_place_shows_whether_the_photos_have_its_keyword() {
    let (mut h, ids) = with_a_set();
    let (on_all, idle) = (painted(&h, 1), painted(&h, 3));
    give(&mut h, &ids[..1], &["Weddings".into()]);
    let on_some = painted(&h, 1);
    give(&mut h, &ids[1..], &["Weddings".into()]);
    let on_none = painted(&h, 1);
    assert!(on_all != on_none, "on all looks like on none");
    assert!(on_some != on_none, "on some looks like on none");
    assert!(on_all != on_some, "on all looks like on some");
    assert!(painted(&h, 3) == idle, "a place whose keyword did not change looks the same");
}

/// The bounds of the lines painted after the name on place `n` of the set, none without a mark.
fn mark(h: &Headless, n: usize) -> Option<egui::Rect> {
    let (place, shapes) = (rect(h, &format!("kwSet:{n}")), h.view.painted_shapes());
    let inside = |s: &egui::Shape| Some(s.visual_bounding_rect()).filter(|r| r.is_positive() && place.contains_rect(*r));
    let name = shapes.iter().filter(|s| matches!(s, egui::Shape::Text(_))).find_map(inside).expect("the place shows its name");
    let lines = shapes.iter().filter(|s| matches!(s, egui::Shape::Path(_) | egui::Shape::LineSegment { .. }));
    lines.filter_map(inside).filter(|r| r.left() >= name.right()).reduce(|a, b| a.union(b))
}

/// The state is not told by colour alone: a check follows a keyword all selected photos have, a flat
/// dash one that only some have, and nothing one that none has.
#[test]
fn a_place_marks_its_keyword_with_a_check_or_a_dash() {
    let (h, _) = with_a_set();
    let check = mark(&h, 1).expect("a check on a keyword all photos have");
    let dash = mark(&h, 2).expect("a dash on a keyword only some have");
    assert!(check.height() > dash.height() * 2.0, "the check {check:?} looks like the dash {dash:?}");
    assert_eq!(mark(&h, 3), None, "no mark on a keyword no photo has");
}

/// A screen reader hears a place as on, partly on or off.
#[test]
fn a_place_says_its_state() {
    use egui::accesskit::Toggled;
    let (mut h, _) = with_a_set();
    h.view.ctx.enable_accesskit();
    for _ in 0..3 {
        h.step();
    }
    let tree = h.view.accesskit.as_ref().expect("AccessKit is on");
    let state = |name: &str| {
        let place = |label: &str| label.starts_with(&format!("{name} — "));
        tree.nodes.iter().map(|(_, n)| n).find(|n| n.label().is_some_and(place)).unwrap_or_else(|| panic!("no place {name}")).toggled()
    };
    assert_eq!(state("beach"), Some(Toggled::True));
    assert_eq!(state("Weddings"), Some(Toggled::Mixed));
    assert_eq!(state("Harbour"), Some(Toggled::False));
}

/// A click on a keyword only some photos have gives it to all; a click on one they all have takes it off.
#[test]
fn a_click_on_a_place_adds_or_removes_its_keyword() {
    let (mut h, ids) = with_a_set();
    ask(&mut h, "ui.clickWidget", json!({"id": "kwSet:2"}));
    assert!(all_have(&h, &ids, "Weddings"));
    ask(&mut h, "ui.clickWidget", json!({"id": "kwSet:2"}));
    assert!(none_has(&h, &ids, "Weddings"));
}
