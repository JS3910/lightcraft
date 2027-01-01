//! The boxes themselves: their folds, and the settings kept for them.

use serde_json::json;

use super::clicks::first_box;
use super::{ask, choose_a_set, give, has, none_has, on_screen, rect, two_selected};
use crate::headless::Headless;

/// The four boxes that fold and something inside each.
const FOLDS: [(&str, &str); 4] = [
    ("keywordSet", "button:keywordSetNew"),
    ("keywordSuggestions", "kwSuggest:Weddings"),
    ("keywordTagging", "field:keywordPainter"),
    ("keywordList", "field:keywordFilter"),
];

pub(super) fn select(h: &mut Headless, ids: &[u64]) {
    ask(h, "engine.execute", json!({"command": "library.select", "params": {"ids": ids}}));
}

/// Whether the widget `id` can be used.
fn enabled(h: &Headless, id: &str) -> bool {
    h.app.widget_hits.iter().find(|(name, _)| name == id).unwrap_or_else(|| panic!("no widget {id}")).1.enabled
}

/// The name of the control with the keyboard focus.
pub(super) fn focused(h: &Headless) -> Option<String> {
    let stop = craft::ui::runtime::focus::focused_rec(&h.view.ctx)?.stop.id;
    // (a text field is registered by its text part)
    let text = crate::text_field::text_id(stop);
    h.app.widget_hits.iter().rev().find(|(_, hit)| hit.id == stop || hit.id == text).map(|(name, _)| name.clone())
}

// Given settings without folds, every box is open. Its title folds a box shut, the others stay, and the fold is kept with
// the interface's settings.
#[test]
fn each_box_folds_by_its_title_and_the_fold_is_kept() {
    let (mut h, _) = two_selected();
    for (fold, inside) in FOLDS {
        assert!(has(&h, inside), "{fold} is open the first time");
    }
    for (fold, inside) in FOLDS {
        ask(&mut h, "ui.clickWidget", json!({"id": format!("section:{fold}")}));
        assert!(!has(&h, inside), "{fold} is shut");
        for (other, inside) in FOLDS.iter().filter(|(other, _)| *other != fold) {
            assert!(has(&h, inside), "{other} stays open");
        }
        let kept: crate::UiState = serde_json::from_str(&serde_json::to_string(&h.app.ui).unwrap()).unwrap();
        assert!(kept.sanitized().section_folded(fold), "{fold} is kept");
        ask(&mut h, "ui.clickWidget", json!({"id": format!("section:{fold}")}));
        assert!(has(&h, inside), "{fold} opens again");
    }
}

// Given a closed stack selected as the one photo it shows, the first box counts the photos inside it too, because a click
// changes them all, and its tooltip says so. Without a closed stack there is no such tooltip.
#[test]
fn the_title_counts_the_photos_of_a_closed_stack() {
    const TIP: &str = "closed stack";
    let (mut h, ids) = two_selected();
    let hovered = |h: &mut Headless| {
        ask(h, "ui.hoverWidget", json!({"id": "keywordScope"}));
        for _ in 0..90 {
            h.step();
        }
        on_screen(h)
    };
    assert!(!hovered(&mut h).contains(TIP));
    ask(&mut h, "engine.execute", json!({"command": "stack.group", "params": {"ids": ids, "collapsed": true}}));
    select(&mut h, &ids[..1]);
    assert_eq!(h.app.session.selected_shown().len(), 1, "one photo shows");
    let said = hovered(&mut h);
    assert!(said.contains("On 2 Selected Photos") && said.contains(TIP), "{said}");
    ask(&mut h, "ui.clickWidget", json!({"id": "keywordChipRemove:beach"}));
    assert!(none_has(&h, &ids, "beach"), "and a click changes both");
}

// Given no photo selected, the tool strip's button opens the panel: the first box says what to do, the set shows its places
// greyed, tagging can be used, and All Keywords is there.
#[test]
fn without_a_photo_the_strip_opens_the_panel_with_a_hint() {
    let (mut h, _) = two_selected();
    choose_a_set(&mut h, &["beach"]);
    ask(&mut h, "ui.set", json!({"right": "none"}));
    select(&mut h, &[]);
    ask(&mut h, "ui.clickWidget", json!({"id": "icon:keywords"}));
    assert_eq!(h.app.ui.right, crate::state::RightPanel::Keywords);
    assert!(on_screen(&h).contains("Select photos to give them keywords."));
    assert!(!has(&h, "field:keyword") && !has(&h, "section:keywordSuggestions"));
    assert!(has(&h, "kwSet:1") && !enabled(&h, "kwSet:1"), "a place waits for a photo");
    assert!(enabled(&h, "keywordSetCombo") && enabled(&h, "field:keywordPainter") && enabled(&h, "field:keywordFilter"));
}

// Given the panel at its top, scrolled a little, or scrolled down to the list,
// when the selection goes to nothing and comes back,
// then All Keywords is at the same place all along.
#[test]
fn all_keywords_stays_in_place_when_the_selection_goes_and_comes_back() {
    for scrolled in [0.0, 60.0, 400.0] {
        let (mut h, ids) = two_selected();
        for i in 0..60 {
            h.app.session.execute("keyword.create", &json!({"name": format!("zz{i:02}")})).unwrap();
        }
        ask(&mut h, "ui.resize", json!({"width": 1400, "height": 760}));
        let from = rect(&h, "field:keywordFilter").top();
        ask(&mut h, "ui.hoverWidget", json!({"id": "section:keywordSet"}));
        if scrolled > 0.0 {
            ask(&mut h, "ui.scroll", json!({"dx": 0, "dy": -scrolled}));
            // (the wheel glides over a few frames)
            for _ in 0..60 {
                h.step();
            }
        }
        let at = rect(&h, "field:keywordFilter").top();
        assert!((from - at - scrolled).abs() < 1.0, "the panel scrolled by {scrolled}: {from} to {at}");
        for round in 0..2 {
            select(&mut h, &[]);
            assert!(!has(&h, "keywordChip:beach"));
            let gone = rect(&h, "field:keywordFilter").top();
            assert!((gone - at).abs() < 1.0, "scrolled {scrolled}, round {round}: without a photo at {gone}, was {at}");
            select(&mut h, &ids);
            let back = rect(&h, "field:keywordFilter").top();
            assert!((back - at).abs() < 1.0, "scrolled {scrolled}, round {round}: back at {back}, was {at}");
        }
    }
}

// Given the panel at its top,
// when the photos are deselected, with the pointer on the panel or over the photos,
// then All Keywords stays where it is until the pointer has been on the panel and left it. Then it is where it is when the
// panel is opened without a photo.
#[test]
fn the_empty_room_goes_when_the_pointer_has_left_the_panel() {
    let list = |h: &Headless| rect(h, "field:keywordFilter").top();
    for on_the_panel in [true, false] {
        let (mut h, ids) = two_selected();
        let (panel, photo) = (json!({"id": "section:keywordSet"}), json!({"id": format!("thumb:{}", ids[0])}));
        ask(&mut h, "ui.hoverWidget", if on_the_panel { panel.clone() } else { photo.clone() });
        let at = list(&h);
        select(&mut h, &[]);
        let gone = list(&h);
        ask(&mut h, "ui.hoverWidget", panel);
        let visited = list(&h);
        ask(&mut h, "ui.hoverWidget", photo);
        let left = list(&h);
        ask(&mut h, "ui.set", json!({"right": "none"}));
        ask(&mut h, "ui.set", json!({"right": "keywords"}));
        let fresh = list(&h);
        assert!(fresh < at - 1.0, "a photo gives the boxes more: the list at {at}, {fresh} without one");
        for held in [gone, visited] {
            assert!((held - at).abs() < 1.0, "on the panel first: {on_the_panel}: the list at {gone}, then {visited}, was {at}");
        }
        assert!((left - fresh).abs() < 1.0, "on the panel first: {on_the_panel}: the list at {left}, {fresh} when opened anew");
    }
}
// Given the empty room kept for a deselected photo, or a photo still selected,
// when a library without photos opens,
// then its first box is as tall as when the panel is opened there.
#[test]
fn another_library_does_not_get_the_room_kept_in_the_one_before() {
    for deselected in [true, false] {
        let (mut h, _) = two_selected();
        if deselected {
            select(&mut h, &[]);
        }
        let before = first_box(&h);
        let stores = lightcraft_engine::library::LibraryStores {
            dir: "keywords-empty-library".into(),
            catalog: Box::new(lightcraft_catalog::MemStore::new()),
            files: Box::new(lightcraft_catalog::MemStore::new()),
            on_disk: false,
        };
        h.app.session.open_library_in(stores, false).unwrap();
        h.settle(super::SETTLE);
        assert!(h.app.session.selected().is_empty() && has(&h, "section:keywordSet"), "the panel shows, without a photo");
        let opened = first_box(&h);
        ask(&mut h, "ui.set", json!({"right": "none"}));
        ask(&mut h, "ui.set", json!({"right": "keywords"}));
        let fresh = first_box(&h);
        assert!(fresh < before, "there was more in the box: {before}, now {fresh}");
        assert!((opened - fresh).abs() < 1.0, "deselected first: {deselected}: {opened} tall, {fresh} when opened anew");
    }
}

/// Presses the mouse on the widget `id` and lets go over the photos.
fn press_and_slide_off(h: &mut Headless, id: &str) {
    let from = rect(h, id).center();
    let to = egui::pos2(500.0, 600.0);
    let button = |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
    h.events.extend([egui::Event::PointerMoved(from), button(from, true)]);
    h.step();
    for i in 1..=8 {
        h.events.push(egui::Event::PointerMoved(from + (to - from) * (i as f32 / 8.0)));
        h.step();
    }
    h.events.push(button(to, false));
    h.settle(super::SETTLE);
}

/// Presses Tab twice in the dialog that is open.
fn tab_in_the_dialog(h: &mut Headless) {
    assert!(h.app.ui.dialog.is_some(), "the dialog is open");
    for _ in 0..2 {
        ask(h, "ui.key", json!({"key": "Tab"}));
    }
}

// Given a keyword reached with Tab, which has the arrow keys,
// when any control of the panel is clicked with the mouse, or pressed and let go elsewhere, or a menu or a dialog is
// opened with it and left with the mouse or the keyboard, also after Tab in the dialog,
// then the arrow keys move between photos.
#[test]
fn a_mouse_click_in_the_panel_leaves_the_arrows_with_the_photos() {
    type Act = fn(&mut Headless);
    fn click(h: &mut Headless, id: &str) {
        ask(h, "ui.clickWidget", json!({"id": id}));
    }
    let acts: [(&str, Act); 15] = [
        ("a suggestion", |h| click(h, "kwSuggest:Weddings")),
        ("a keyword's ×", |h| click(h, "keywordChipRemove:Weddings")),
        ("a keyword's name, its menu given up", |h| {
            click(h, "keywordChip:beach");
            assert!(has(h, "keywordChipMenu:show"), "the menu is open");
            ask(h, "ui.key", json!({"key": "Escape"}));
        }),
        ("a keyword's name and a row of its menu", |h| {
            click(h, "keywordChip:Weddings");
            click(h, "keywordChipMenu:remove");
        }),
        ("a set place", |h| {
            choose_a_set(h, &["dusk"]);
            click(h, "kwSet:1");
        }),
        ("a box's title", |h| click(h, "section:keywordTagging")),
        ("a tick", |h| click(h, "keywordCheck:beach")),
        ("a row", |h| click(h, "keywordRow:beach")),
        ("a menu from the mouse", |h| {
            ask(h, "ui.clickWidget", json!({"id": "keywordChip:Weddings", "button": "right"}));
            click(h, "keywordChipMenu:add");
        }),
        ("the set's menu, given up", |h| {
            choose_a_set(h, &["dusk"]);
            click(h, "keywordSetCombo");
            assert!(has(h, "keywordSetMenu:edit"), "the menu is open");
            ask(h, "ui.key", json!({"key": "Escape"}));
        }),
        ("the + dialog, Tab, Escape", |h| {
            click(h, "keywordList:create");
            tab_in_the_dialog(h);
            ask(h, "ui.key", json!({"key": "Escape"}));
            assert!(h.app.ui.dialog.is_none(), "the dialog is gone");
        }),
        ("a keyword's dialog, Tab, saved", |h| {
            ask(h, "ui.clickWidget", json!({"id": "keywordChip:beach", "button": "right"}));
            click(h, "keywordChipMenu:edit");
            tab_in_the_dialog(h);
            ask(h, "ui.dialog.confirm", json!({}));
            assert!(h.app.ui.dialog.is_none(), "the dialog is gone");
        }),
        ("the set's dialog, Tab, Cancel", |h| {
            click(h, "button:keywordSetNew");
            tab_in_the_dialog(h);
            click(h, "button:dialogCancel");
            assert!(h.app.ui.dialog.is_none(), "the dialog is gone");
        }),
        ("a keyword's ×, let go over the photos", |h| press_and_slide_off(h, "keywordChipRemove:Weddings")),
        ("a row, dropped on the photos", |h| press_and_slide_off(h, "keywordRow:beach")),
    ];
    for (what, act) in acts {
        let (mut h, _) = two_selected();
        ask(&mut h, "ui.resize", json!({"width": 1400, "height": 1600}));
        ask(&mut h, "ui.clickWidget", json!({"id": "field:keyword"}));
        for _ in 0..12 {
            ask(&mut h, "ui.key", json!({"key": "Tab"}));
            if focused(&h).as_deref() == Some("keywordChip:beach") {
                break;
            }
        }
        assert_eq!(focused(&h).as_deref(), Some("keywordChip:beach"), "Tab reaches the keyword");
        let first = h.app.session.active();
        ask(&mut h, "ui.key", json!({"key": "ArrowRight"}));
        assert_eq!(h.app.session.active(), first, "the keyword has the arrows");
        act(&mut h);
        for _ in 0..30 {
            h.step();
        }
        assert_eq!(focused(&h), None, "{what}: nothing in the panel keeps the keys");
        let first = h.app.session.active();
        ask(&mut h, "ui.key", json!({"key": "ArrowRight"}));
        assert_ne!(h.app.session.active(), first, "{what}: the arrows move between photos");
    }
}

// Tab right after a mouse click keeps the control it reached.
#[test]
fn tab_right_after_a_click_keeps_its_place() {
    let (mut h, _) = two_selected();
    let at = rect(&h, "section:keywordSet").center();
    for pressed in [true, false] {
        h.events.extend([
            egui::Event::PointerMoved(at),
            egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE },
        ]);
        h.step();
    }
    h.events.push(egui::Event::Key { key: egui::Key::Tab, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE });
    for _ in 0..30 {
        h.step();
    }
    assert!(focused(&h).is_some(), "the focus Tab moved stays");
}

// Given the only keyword reached with Tab,
// when its × is clicked with the mouse,
// then the cursor does not go to the Add keyword field, as it does after Delete: the arrow keys move between photos.
#[test]
fn a_click_on_the_last_keywords_cross_leaves_the_arrows_with_the_photos() {
    let (mut h, ids) = two_selected();
    give(&mut h, &ids, &["beach".to_owned()]);
    ask(&mut h, "ui.clickWidget", json!({"id": "field:keyword"}));
    for _ in 0..12 {
        ask(&mut h, "ui.key", json!({"key": "Tab"}));
        if focused(&h).as_deref() == Some("keywordChip:beach") {
            break;
        }
    }
    assert_eq!(focused(&h).as_deref(), Some("keywordChip:beach"), "Tab reaches the keyword");
    ask(&mut h, "ui.clickWidget", json!({"id": "keywordChipRemove:beach"}));
    assert!(none_has(&h, &ids, "beach"));
    assert_eq!(focused(&h), None);
    let first = h.app.session.active();
    ask(&mut h, "ui.key", json!({"key": "ArrowRight"}));
    assert_ne!(h.app.session.active(), first, "the arrows move between photos");
}

// A keyword's menu opened from the keyboard gives the keys back to the keyword.
#[test]
fn a_menu_from_the_keyboard_gives_the_keys_back_to_its_keyword() {
    let (mut h, _) = two_selected();
    ask(&mut h, "ui.clickWidget", json!({"id": "field:keyword"}));
    for _ in 0..12 {
        ask(&mut h, "ui.key", json!({"key": "Tab"}));
        if focused(&h).as_deref() == Some("keywordChip:beach") {
            break;
        }
    }
    ask(&mut h, "ui.key", json!({"key": "F10", "shift": true}));
    assert!(has(&h, "keywordChipMenu:show"), "the menu is open");
    ask(&mut h, "ui.key", json!({"key": "Escape"}));
    for _ in 0..30 {
        h.step();
    }
    assert_eq!(focused(&h).as_deref(), Some("keywordChip:beach"));
}

// Given a button beside the filter of All Keywords, reached with Tab,
// when a box above it goes with the selection, or is folded by a command,
// then the button keeps the focus, and Enter presses it.
#[test]
fn the_buttons_beside_the_filter_keep_the_focus_when_the_boxes_above_change() {
    for (button, tabs) in [("keywordList:create", 1), ("keywordList:delete", 2)] {
        let (mut h, _) = two_selected();
        ask(&mut h, "ui.resize", json!({"width": 1400, "height": 1600}));
        // (Delete can be used once a keyword is picked)
        ask(&mut h, "ui.clickWidget", json!({"id": "keywordRow:beach"}));
        ask(&mut h, "ui.clickWidget", json!({"id": "field:keywordFilter"}));
        for _ in 0..tabs {
            ask(&mut h, "ui.key", json!({"key": "Tab"}));
        }
        assert_eq!(focused(&h).as_deref(), Some(button), "Tab reaches it");
        // (another selection ends the pick, which greys Delete: only the button for a new keyword is there for both)
        if button == "keywordList:create" {
            select(&mut h, &[]);
            assert!(!has(&h, "section:keywordSuggestions"), "a box above is gone");
            assert_eq!(focused(&h).as_deref(), Some(button), "without a photo");
        }
        assert!(has(&h, "button:keywordSetNew"), "a box above is open");
        h.app.ui.toggle_folded("keywordSet");
        h.settle(super::SETTLE);
        assert!(!has(&h, "button:keywordSetNew"), "a box above is shut");
        assert_eq!(focused(&h).as_deref(), Some(button), "with a box folded");
        ask(&mut h, "ui.key", json!({"key": "Enter"}));
        assert!(h.app.ui.dialog.is_some(), "Enter presses {button}");
    }
}

/// What screen readers hear of the window.
pub(super) fn tree(h: &mut Headless) -> Vec<egui::accesskit::Node> {
    h.view.ctx.enable_accesskit();
    for _ in 0..3 {
        h.step();
    }
    h.view.accesskit.as_ref().expect("AccessKit is on").nodes.iter().map(|(_, n)| n.clone()).collect()
}

/// The first box's title in `tree`.
fn heading(tree: &[egui::accesskit::Node]) -> &egui::accesskit::Node {
    tree.iter().find(|n| n.role() == egui::accesskit::Role::Heading && n.label().is_some_and(|l| l.starts_with("On "))).expect("the heading")
}

// Screen readers hear every box's title as a heading. Those that fold have a button in them that says open or shut.
#[test]
fn the_boxes_titles_say_what_they_are() {
    let (mut h, _) = two_selected();
    ask(&mut h, "ui.clickWidget", json!({"id": "section:keywordTagging"}));
    let tree = tree(&mut h);
    let title = heading(&tree);
    assert_eq!((title.label(), title.description()), (Some("On 2 Selected Photos"), None));
    for (title, open) in [("Your Keyword Set", true), ("Suggestions", true), ("Tag Photos by Clicking", false), ("All Keywords", true)] {
        let node = tree.iter().find(|n| n.label() == Some(title) && n.is_expanded().is_some());
        assert_eq!(node.unwrap_or_else(|| panic!("no {title}")).is_expanded(), Some(open), "{title}");
        assert!(tree.iter().any(|n| n.label() == Some(title) && n.role() == egui::accesskit::Role::Heading), "{title} is a heading");
    }
}

// Screen readers hear that a closed stack's photos count, and without a photo the hint, and that the set's places can't be
// used.
#[test]
fn screen_readers_hear_the_closed_stack_and_that_no_photo_is_selected() {
    let (mut h, ids) = two_selected();
    choose_a_set(&mut h, &["beach"]);
    ask(&mut h, "engine.execute", json!({"command": "stack.group", "params": {"ids": ids, "collapsed": true}}));
    select(&mut h, &ids[..1]);
    let stacked = tree(&mut h);
    assert!(heading(&stacked).description().is_some_and(|d| d.contains("closed stack")), "{:?}", heading(&stacked));
    let place = |tree: &[egui::accesskit::Node]| {
        // (only a place names its key)
        tree.iter().find(|n| n.label() == Some("beach") && n.keyboard_shortcut().is_some()).expect("a place of the set").is_disabled()
    };
    assert!(!place(&stacked));
    select(&mut h, &[]);
    let none = tree(&mut h);
    let hint = "Select photos to give them keywords.";
    assert!(none.iter().any(|n| n.label() == Some(hint) || n.value() == Some(hint)), "the hint is read");
    assert!(place(&none), "a place waits for a photo");
}

// Given the Keywords panel,
// when the title of the panel or of All Keywords is clicked,
// then that part folds shut and the other stays; a second click opens it, and what is folded is
// kept with the interface's settings.
#[test]
fn the_sections_fold_by_their_titles() {
    let (mut h, _) = two_selected();
    assert!(has(&h, "field:keyword") && has(&h, "field:keywordFilter"));
    let list_before = rect(&h, "field:keywordFilter").top();
    ask(&mut h, "ui.clickWidget", json!({"id": "section:keywording"}));
    assert!(!has(&h, "field:keyword") && !has(&h, "keywordChip:beach") && !has(&h, "section:keywordSet"), "the boxes are shut");
    assert!(has(&h, "field:keywordFilter"), "All Keywords stays");
    assert!(rect(&h, "field:keywordFilter").top() < list_before - 100.0);
    let saved = serde_json::to_string(&h.app.ui).unwrap();
    let back = serde_json::from_str::<crate::UiState>(&saved).unwrap().sanitized();
    assert!(back.section_folded("keywording") && !back.section_folded("keywordList"));
    assert!(!serde_json::from_str::<crate::UiState>("{}").unwrap().section_folded("keywording"), "settings from before: open");

    ask(&mut h, "ui.clickWidget", json!({"id": "section:keywordList"}));
    assert!(!has(&h, "field:keywordFilter") && !has(&h, "keywordCheck:beach"), "All Keywords is shut");
    ask(&mut h, "ui.clickWidget", json!({"id": "section:keywording"}));
    ask(&mut h, "ui.clickWidget", json!({"id": "section:keywordList"}));
    assert!(has(&h, "field:keyword") && has(&h, "field:keywordFilter") && has(&h, "keywordChip:beach"));
}

// A settings file from before Edit as Text still has the view that was chosen then: it loads with every other setting, and
// is saved without it.
#[test]
fn a_settings_file_with_the_old_keyword_view_loads() {
    for view in [json!("enter"), json!("willExport"), json!("something else"), json!({"a": 1})] {
        let file = json!({"keywordingView": view, "foldedSections": ["keywordList"], "rightWidth": 300.0, "settings": {"filmNames": true}});
        let ui: crate::UiState = serde_json::from_str(&file.to_string()).unwrap();
        assert!(ui.section_folded("keywordList") && ui.right_width == 300.0 && ui.settings.film_names, "{view}");
        assert_eq!(serde_json::to_value(&ui).unwrap().get("keywordingView"), None);
    }
}

// Settings files with something else under the two new keys keep every other setting (and these
// two at their defaults): a wrong value used to discard the whole file.
#[test]
fn wrong_values_for_the_new_settings_keep_the_rest() {
    let ui: crate::UiState = serde_json::from_str(r#"{"foldedSections": "oops", "rightWidth": 300.0}"#).unwrap();
    assert!(!ui.section_folded("keywording") && ui.right_width == 300.0);
    let ui: crate::UiState =
        serde_json::from_str(r#"{"foldedSections": [1, "keywordList", null], "settings": {"keywordChips": "bogus", "filmNames": true}}"#).unwrap();
    assert!(ui.section_folded("keywordList") && !ui.section_folded("keywording"));
    assert_eq!(ui.settings.keyword_chips, crate::state::KeywordChips::Paths);
    assert!(ui.settings.film_names, "the other settings are read");
    let ui: crate::UiState = serde_json::from_str(r#"{"keywordSuggestionsAll": "oops", "rightWidth": 300.0}"#).unwrap();
    assert!(!ui.keyword_suggestions_all && ui.right_width == 300.0);
    let ui: crate::UiState = serde_json::from_str(r#"{"settings": {"keywordChips": "grouped"}}"#).unwrap();
    assert_eq!(ui.settings.keyword_chips, crate::state::KeywordChips::Grouped);
}
