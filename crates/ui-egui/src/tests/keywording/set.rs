//! Your Keyword Set: the chooser and the nine places.

use serde_json::json;

use super::boxes::tree;
use super::{SETTLE, all_have, ask, choose_a_set, count, give, has, none_has, on_screen, rect, two_selected};
use crate::headless::Headless;

/// Two photos selected, "beach" on both and "Weddings" on the first, with a set of these two and
/// "Harbour", which neither photo has, on places 1 to 3.
fn with_a_set() -> (Headless, Vec<u64>) {
    let (mut h, ids) = two_selected();
    choose_a_set(&mut h, &["beach", "Weddings", "Harbour"]);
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
    // (the number, then the name)
    let texts: Vec<egui::Rect> = shapes.iter().filter(|s| matches!(s, egui::Shape::Text(_))).filter_map(inside).collect();
    let name = texts.iter().copied().max_by(|a, b| a.right().total_cmp(&b.right())).expect("the place shows its name");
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
    choose_a_set(&mut h, &["beach", "Weddings", "Places|Harbour"]);
    let tree = tree(&mut h);
    let place = |n: usize, name: &str| {
        let keyed = |k: &str| k.contains(&n.to_string());
        tree.iter().find(|x| x.label() == Some(name) && x.keyboard_shortcut().is_some_and(keyed)).unwrap_or_else(|| panic!("no place {name}"))
    };
    assert_eq!(place(1, "beach").toggled(), Some(Toggled::True));
    assert_eq!(place(2, "Weddings").toggled(), Some(Toggled::Mixed));
    let harbour = place(3, "Harbour, in Places");
    assert_eq!(harbour.toggled(), Some(Toggled::False));
    assert!(harbour.description().is_some_and(|d| d.contains("Not in your library")), "{:?}", harbour.description());
    assert!(place(1, "beach").description().is_none_or(|d| !d.contains("Not in your library")));
    assert!(tree.iter().any(|x| x.label() == Some("Place 4, empty") && x.is_disabled()));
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

/// The button pressed on a place for one photo and let go when another is selected changes neither.
#[test]
fn a_press_on_a_place_does_nothing_to_another_photo() {
    let (mut h, ids) = with_a_set();
    // (alike, so the box above keeps its height)
    give(&mut h, &ids, &["beach".into()]);
    ask(&mut h, "engine.execute", json!({"command": "library.select", "params": {"ids": ids[..1]}}));
    let at = rect(&h, "kwSet:3").center();
    let button = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
    h.events.extend([egui::Event::PointerMoved(at), button(true)]);
    h.step();
    h.app.run("library.select", json!({"ids": ids[1..]})).unwrap();
    h.step();
    assert!(rect(&h, "kwSet:3").contains(at), "the place is still under the pointer");
    h.events.push(button(false));
    h.settle(SETTLE);
    assert!(none_has(&h, &ids, "Harbour"));
}

fn click(h: &mut Headless, id: &str) {
    ask(h, "ui.clickWidget", json!({"id": id}));
}

/// Where the nine places are, the empty ones included.
fn places(h: &Headless) -> Vec<egui::Rect> {
    (1..=9).map(|n| rect(h, &if has(h, &format!("kwSet:{n}")) { format!("kwSet:{n}") } else { format!("kwSetEmpty:{n}") })).collect()
}

/// How many columns the places stand in.
fn columns(h: &Headless) -> usize {
    let mut lefts: Vec<i32> = places(h).iter().map(|r| r.left().round() as i32).collect();
    lefts.sort_unstable();
    lefts.dedup();
    lefts.len()
}

/// The texts painted on place `n`, from left to right.
fn texts(h: &Headless, n: usize) -> Vec<String> {
    let place = rect(h, &format!("kwSet:{n}"));
    let shapes = h.view.painted_shapes();
    let mut texts: Vec<(f32, String)> = shapes
        .iter()
        .filter_map(|s| match s {
            egui::Shape::Text(t) if place.contains(s.visual_bounding_rect().center()) => Some((t.pos.x, t.galley.text().to_owned())),
            _ => None,
        })
        .collect();
    texts.sort_by(|a, b| a.0.total_cmp(&b.0));
    texts.into_iter().map(|(_, text)| text).collect()
}

/// All nine places are there, in the order of their numbers: in two columns when the names fit beside a check, in one when
/// one of them doesn't, however wide the panel is. A click on any of them leaves them all where they were.
#[test]
fn nine_places_stand_in_one_or_two_columns_and_a_click_moves_none() {
    let short: &[&str] = &["beach", "", "dusk", "Fog", "Rome"];
    let long: &[&str] = &["beach", "A keyword with quite a long name to read", "dusk"];
    for (keywords, width, expected) in [(short, 270.0, 2), (short, 520.0, 2), (long, 270.0, 1), (long, 250.0, 1)] {
        let (mut h, _) = two_selected();
        ask(&mut h, "ui.resize", json!({"width": 1400, "height": 1600}));
        ask(&mut h, "ui.set", json!({"rightWidth": width}));
        choose_a_set(&mut h, keywords);
        assert_eq!(columns(&h), expected, "{keywords:?} in {width}");
        let before = places(&h);
        assert!(before.windows(2).all(|w| w[1].top() > w[0].top() || w[1].left() > w[0].right()), "in order: {before:?}");
        // (measured from the first place: the box above may grow by a line)
        let shape = |h: &Headless| places(h).iter().map(|r| r.translate(-places(h)[0].min.to_vec2())).collect::<Vec<_>>();
        let before = shape(&h);
        for n in (1..=9).filter(|n| keywords.get(n - 1).is_some_and(|k| !k.is_empty())) {
            for _ in 0..2 {
                click(&mut h, &format!("kwSet:{n}"));
                assert_eq!(shape(&h), before, "{keywords:?} in {width}: a click on {n}");
            }
        }
    }
}

/// Before any set is made the box says what a set is for and what the keys do until then, and offers to make one: no
/// chooser and no places.
#[test]
fn without_any_set_the_box_offers_to_make_one() {
    let (h, _) = two_selected();
    let said = on_screen(&h).replace('\n', " ");
    assert!(said.contains("nine keywords of your own") && said.contains("Recently added"), "{said}");
    assert!(has(&h, "button:keywordSetNew") && !has(&h, "keywordSetCombo") && count(&h, "kwSet") == 0);
}

/// The chooser lists the sets in the order they were made and No set, and not Recent Keywords. With No set chosen the box
/// says what the keys do, and shows no places.
#[test]
fn the_chooser_lists_the_sets_and_no_set() {
    let (mut h, _) = with_a_set();
    ask(&mut h, "engine.execute", json!({"command": "keyword.saveSet", "params": {"name": "Alps", "keywords": ["snow"]}}));
    click(&mut h, "keywordSetCombo");
    let tree = tree(&mut h);
    let rows = ["keywordSetChoice:Coast", "keywordSetChoice:Alps", "keywordSetNone", "keywordSetMenu:new"];
    assert!(rows.map(|r| rect(&h, r).top()).is_sorted());
    assert_eq!(count(&h, "keywordSetChoice:"), 2);
    assert!(!on_screen(&h).contains("Recent Keywords"));
    // (the sets are a choice, the rest are not)
    let row = |label: &str| tree.iter().find(|n| n.label() == Some(label)).map(egui::accesskit::Node::role);
    use egui::accesskit::Role;
    assert_eq!((row("Alps"), row("No set"), row("New Set…")), (Some(Role::MenuItemRadio), Some(Role::MenuItemRadio), Some(Role::MenuItem)));
    click(&mut h, "keywordSetChoice:Coast");
    assert!(texts(&h, 1).contains(&"beach".to_owned()));
    click(&mut h, "keywordSetCombo");
    click(&mut h, "keywordSetNone");
    assert_eq!(h.app.session.execute("keyword.sets", &json!({})).unwrap()["current"], "Recent Keywords", "the command's answer");
    let said = on_screen(&h);
    assert!(said.contains("No set") && said.contains("Until you choose a set"), "{said}");
    assert_eq!(count(&h, "kwSet:") + count(&h, "kwSetEmpty:"), 0);
}

/// A stored set name that has no set is No set.
#[test]
fn a_chosen_set_that_is_gone_is_no_set() {
    let (mut h, _) = with_a_set();
    h.app.session.keyword_set = Some("Gone".into());
    h.settle(SETTLE);
    let said = on_screen(&h);
    assert!(said.contains("No set") && !said.contains("Gone") && said.contains("Until you choose a set"), "{said}");
    assert_eq!(count(&h, "kwSet:"), 0);
}

/// A set without keywords says so and offers its editor.
#[test]
fn an_empty_set_offers_to_edit_it() {
    let (mut h, _) = two_selected();
    choose_a_set(&mut h, &[]);
    assert!(on_screen(&h).contains("Nothing in this set yet."));
    click(&mut h, "button:keywordSetEdit");
    let Some(crate::state::Dialog::KeywordSet { replaces, .. }) = &h.app.ui.dialog else { panic!("{:?}", h.app.ui.dialog) };
    assert_eq!(replaces.as_deref(), Some("Coast"));
}

/// Rests the pointer on the widget `id` until its tooltip shows, and gives the text on screen.
fn hovered(h: &mut Headless, id: &str) -> String {
    ask(h, "ui.hoverWidget", json!({"id": id}));
    for _ in 0..90 {
        h.step();
    }
    on_screen(h)
}

/// A keyword the library doesn't have looks different from one that no photo has, its tooltip says what a click does, and
/// the click makes it again.
#[test]
fn a_keyword_the_library_lost_is_made_again_by_a_click() {
    let (mut h, ids) = with_a_set();
    assert!(hovered(&mut h, "kwSet:3").contains("Not in your library. A click makes it again."));
    ask(&mut h, "ui.hoverWidget", json!({"id": "section:keywordSet"}));
    let lost = painted(&h, 3);
    ask(&mut h, "engine.execute", json!({"command": "keyword.create", "params": {"name": "Harbour"}}));
    assert!(painted(&h, 3) != lost, "no longer dimmed");
    assert!(!hovered(&mut h, "kwSet:3").contains("Not in your library"));

    choose_a_set(&mut h, &["Rome"]);
    assert!(!h.app.session.catalog.has_keyword("Rome"));
    click(&mut h, "kwSet:1");
    assert!(all_have(&h, &ids, "Rome") && h.app.session.catalog.has_keyword("Rome"));
}

/// A place shows the keyword's own name, with its parents only when another place has a keyword of that name. The tooltip
/// has the whole path, also while no photo is selected.
#[test]
fn a_place_shows_parents_only_for_a_name_that_occurs_twice() {
    let (mut h, _) = two_selected();
    ask(&mut h, "ui.set", json!({"rightWidth": 400.0}));
    choose_a_set(&mut h, &["Places|Italy|Rome", "Food|Market", "Trips|market"]);
    assert_eq!(texts(&h, 1), ["1", "Rome"]);
    assert_eq!((texts(&h, 2), texts(&h, 3)), (vec!["2".to_owned(), "Food › Market".to_owned()], vec!["3".to_owned(), "Trips › market".to_owned()]));
    assert!(hovered(&mut h, "kwSet:1").contains("Places › Italy › Rome"));
    ask(&mut h, "ui.hoverWidget", json!({"id": "section:keywordSet"}));
    ask(&mut h, "engine.execute", json!({"command": "library.select", "params": {"ids": []}}));
    assert!(hovered(&mut h, "kwSet:1").contains("Places › Italy › Rome"), "greyed");
}
