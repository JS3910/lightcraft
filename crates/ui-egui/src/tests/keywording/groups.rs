//! The photos' keywords, the set's places and the suggestions: each one Tab stop, with the arrow keys inside.

use egui::Key;
use serde_json::json;

use super::boxes::tree;
use super::keys::{focused, hold, key, tab_to};
use super::{all_have, ask, choose_a_set, give, has, rect, two_selected};
use crate::headless::Headless;

/// The starts of the names of each group's members.
const GROUPS: [&[&str]; 3] = [&["keywordChip:", "keywordChipRemove:"], &["kwSet:"], &["kwSuggest:"]];

/// The member of `group` with the focus.
fn member(h: &Headless, group: &[&str]) -> Option<String> {
    group.iter().find_map(|start| focused(h, start))
}

/// Two photos with "beach" on both and "Weddings" on one, and a set whose third place is empty.
fn with_a_set() -> Headless {
    let (mut h, _) = two_selected();
    choose_a_set(&mut h, &["beach", "Harbour", "", "Places|Italy|Rome", "dusk"]);
    h
}

/// The suggestions shown, from top to bottom.
fn suggested(h: &Headless) -> Vec<String> {
    let mut rows: Vec<_> = h.app.widgets.iter().filter(|(name, _)| name.starts_with("kwSuggest:")).collect();
    rows.sort_by(|a, b| a.1.top().total_cmp(&b.1.top()));
    rows.into_iter().map(|(name, _)| name.clone()).collect()
}

// Given the focus in a group,
// when the arrow keys, Home and End are pressed,
// then the focus goes to the member that stands there, passes an empty place, and stays at the edges; no photo is stepped
// to. One Tab or Shift+Tab leaves the group, and the way back leads to the member used last.
#[test]
fn a_group_is_one_tab_stop_with_the_arrows_inside() {
    let mut h = with_a_set();
    let rows = suggested(&h);
    let rows: Vec<&str> = rows.iter().map(String::as_str).collect();
    let &[first, second, .., last] = rows.as_slice() else { panic!("too few suggestions: {rows:?}") };
    assert_eq!(rect(&h, "keywordChip:beach").top(), rect(&h, "keywordChip:Weddings").top(), "on one line");
    assert_eq!(rect(&h, "kwSet:1").top(), rect(&h, "kwSet:2").top(), "in two columns");
    let applied = [
        ("Home", "keywordChip:beach"),
        ("ArrowLeft", "keywordChip:beach"),
        ("ArrowUp", "keywordChip:beach"),
        ("ArrowRight", "keywordChipRemove:beach"),
        ("ArrowRight", "keywordChip:Weddings"),
        ("End", "keywordChipRemove:Weddings"),
        ("ArrowRight", "keywordChipRemove:Weddings"),
        ("ArrowDown", "keywordChipRemove:Weddings"),
        ("ArrowLeft", "keywordChip:Weddings"),
    ];
    let set = [
        ("Home", "kwSet:1"),
        ("ArrowUp", "kwSet:1"),
        ("ArrowRight", "kwSet:2"),
        ("ArrowRight", "kwSet:2"),
        ("ArrowDown", "kwSet:4"),
        ("ArrowLeft", "kwSet:4"),
        ("End", "kwSet:5"),
        ("ArrowDown", "kwSet:5"),
        ("ArrowUp", "kwSet:1"),
        ("ArrowDown", "kwSet:5"),
    ];
    let suggestions = [
        ("Home", first),
        ("ArrowUp", first),
        ("ArrowLeft", first),
        ("End", last),
        ("ArrowDown", last),
        ("ArrowRight", last),
        ("Home", first),
        ("ArrowDown", second),
    ];
    let active = h.app.session.active();
    for (group, steps) in GROUPS.into_iter().zip([&applied[..], &set, &suggestions]) {
        tab_to(&mut h, group[0]);
        for (at, (press, expected)) in steps.iter().enumerate() {
            key(&mut h, press);
            assert_eq!(member(&h, group).as_deref(), Some(*expected), "{group:?}, step {at}: {press}");
        }
        let used = member(&h, group);
        for shift in [false, true] {
            ask(&mut h, "ui.key", json!({"key": "Tab", "shift": shift}));
            assert_eq!(member(&h, group), None, "{group:?}: one press leaves, backwards: {shift}");
            ask(&mut h, "ui.key", json!({"key": "Tab", "shift": !shift}));
            assert_eq!(member(&h, group), used, "{group:?}: back, left backwards: {shift}");
        }
        assert_eq!(h.app.session.active(), active, "{group:?}: the photos stay");
    }
}

// Given the focus on a place of the set or on a suggestion,
// when Return or Space is held,
// then its keyword goes to the photos once, and the focus stays; pressed again, it is taken back once.
#[test]
fn a_held_key_on_a_place_or_a_suggestion_acts_once() {
    for (press, typed) in [(Key::Enter, None), (Key::Space, Some(" "))] {
        let (mut h, ids) = two_selected();
        choose_a_set(&mut h, &["dusk", "Places|Italy|Rome"]);
        for (control, keyword) in [("kwSet:2", "Places|Italy|Rome"), ("kwSuggest:Weddings", "Weddings")] {
            tab_to(&mut h, control);
            let undo = h.app.session.undo.len();
            for (steps, on) in [(1, true), (2, false)] {
                hold(&mut h, press, typed);
                assert_eq!(all_have(&h, &ids, keyword), on, "{press:?} on {control}");
                assert_eq!(h.app.session.undo.len(), undo + steps, "{press:?} on {control}: once");
                assert_eq!(focused(&h, control).as_deref(), Some(control), "{press:?}");
            }
        }
        assert!(h.app.ui.view.is_grid(), "{press:?} is not the photos'");
    }
}

// Given the focus in a group,
// when one of its members is clicked with the mouse, or its menu is opened with it and closed,
// then the arrow keys move between photos.
#[test]
fn a_click_in_a_group_gives_the_arrows_back_to_the_photos() {
    for control in ["keywordChip:beach", "keywordChipRemove:beach", "kwSet:1", "kwSuggest:Weddings"] {
        let mut h = with_a_set();
        tab_to(&mut h, control);
        ask(&mut h, "ui.clickWidget", json!({"id": control}));
        if has(&h, "keywordChipMenu:show") {
            key(&mut h, "Escape");
        }
        for _ in 0..30 {
            h.step();
        }
        let active = h.app.session.active();
        key(&mut h, "ArrowRight");
        assert_ne!(h.app.session.active(), active, "{control}");
    }
}

// However short a keyword is and however narrow the panel, each member is a target of 24 by 24 points, and the focus rings
// around the places and the rows, 2 points outside them, stay clear of the neighbours.
#[test]
fn every_member_is_large_enough_and_has_room_for_its_ring() {
    let (mut h, ids) = two_selected();
    give(&mut h, &ids, &["i".to_owned(), "waves".to_owned()]);
    choose_a_set(&mut h, &["i", "waves", "", "dusk"]);
    for width in [250, 400] {
        ask(&mut h, "ui.set", json!({"rightWidth": width}));
        for group in GROUPS {
            let members: Vec<_> = h.app.widgets.iter().filter(|(name, _)| group.iter().any(|start| name.starts_with(start))).cloned().collect();
            assert!(members.len() > 1, "{group:?}");
            for (at, (name, r)) in members.iter().enumerate() {
                assert!(r.width() >= 24.0 && r.height() >= 24.0, "{name} in {width}: {r:?}");
                if group != GROUPS[0] {
                    let ring = r.expand(2.0);
                    assert!(members.iter().skip(at + 1).all(|(_, o)| !ring.intersects(o.shrink(0.1))), "{name} in {width}: {members:?}");
                }
            }
        }
    }
}

// The focus ring of a member at the edge of its group is not cut there: it shows on every side.
#[test]
fn the_ring_shows_on_every_side_of_a_member() {
    let mut h = with_a_set();
    for control in ["kwSet:1", "kwSuggest:Weddings"] {
        tab_to(&mut h, control);
        key(&mut h, "Home");
        let on = member(&h, &[&control[..control.find(':').unwrap() + 1]]).expect("a member");
        let (r, focused) = (rect(&h, &on), h.paint());
        key(&mut h, "Escape");
        let plain = h.paint();
        for (side, from, way) in [
            ("left", r.left_center(), egui::vec2(-1.0, 0.0)),
            ("right", r.right_center(), egui::vec2(1.0, 0.0)),
            ("top", r.center_top(), egui::vec2(0.0, -1.0)),
            ("bottom", r.center_bottom(), egui::vec2(0.0, 1.0)),
        ] {
            let differs = |by: i32| {
                let at = from + way * by as f32;
                let i = at.y as usize * plain.size[0] + at.x as usize;
                focused.pixels[i] != plain.pixels[i]
            };
            assert!((2..=4).any(differs), "{on}: no ring on the {side}");
        }
    }
}

// Screen readers hear each group by a name of its own, and a place of the set by its keyword's own name first, with its
// state and its key.
#[test]
fn a_screen_reader_hears_the_groups_and_what_a_place_is() {
    use egui::accesskit::{Role, Toggled};
    let (mut h, ids) = two_selected();
    ask(&mut h, "engine.execute", json!({"command": "photo.setMeta", "params": {"ids": [ids[0]], "addKeywords": ["Places|Italy|Rome"]}}));
    choose_a_set(&mut h, &["dusk", "Places|Italy|Rome"]);
    let tree = tree(&mut h);
    for group in ["Keywords of the selected photos", "Coast", "Suggested keywords"] {
        assert!(tree.iter().any(|n| n.role() == Role::Group && n.label() == Some(group)), "{group}");
    }
    let rome = tree.iter().find(|n| n.label() == Some("Rome, in Places, Italy") && n.keyboard_shortcut().is_some()).expect("the place");
    assert_eq!(rome.toggled(), Some(Toggled::Mixed));
    assert!(rome.keyboard_shortcut().is_some_and(|k| k.contains('2')), "{:?}", rome.keyboard_shortcut());
}
