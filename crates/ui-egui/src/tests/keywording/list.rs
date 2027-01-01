//! What All Keywords shows of the selection's keywords.

use serde_json::json;

use super::boxes::tree;
use super::keys::{focused, hold, key, tab_to};
use super::{SETTLE, all_have, ask, give, has, none_has, on_screen, rect, two_selected};
use crate::headless::Headless;

/// Given a selection with keywords inside another, when All Keywords is shown, then the row of a closed level says how many
/// keywords are ticked inside it, whether its own box is ticked or not, and names them in its tooltip. An open level says
/// nothing, for its rows are there, nor does a keyword with nothing ticked inside.
#[test]
fn a_closed_level_says_how_many_keywords_are_ticked_inside_it() {
    let (mut h, ids) = two_selected();
    let give = |h: &mut Headless, ids: &[u64], keywords: &[&str]| {
        ask(h, "engine.execute", json!({"command": "photo.setMeta", "params": {"ids": ids, "addKeywords": keywords}}));
    };
    let number = |h: &Headless, path: &str| {
        let area = rect(h, &format!("keywordInside:{path}"));
        let texts = h.view.painted_shapes().into_iter().filter_map(|shape| match shape {
            egui::epaint::Shape::Text(text) if area.contains(text.visual_bounding_rect().center()) => Some(text.galley.text().to_owned()),
            _ => None,
        });
        texts.collect::<Vec<_>>().join(" ")
    };
    // (one keyword on both photos, one on one of them, two of one name)
    give(&mut h, &ids, &["travel|Italy|Rome", "travel|Georgia|Rome"]);
    give(&mut h, &ids[..1], &["travel|Italy|Venice"]);
    crate::tests::keyword_list::scroll_row_to(&mut h, "keywordRow:travel", 600.0);
    assert!(has(&h, "keywordRow:travel") && !has(&h, "keywordRow:travel|Italy"), "closed");
    assert_eq!(number(&h, "travel"), "3");
    ask(&mut h, "ui.hoverWidget", json!({"id": "keywordInside:travel"}));
    for _ in 0..90 {
        h.step();
    }
    assert!(on_screen(&h).contains("Inside: Rome, Rome, Venice"), "{}", on_screen(&h));
    // (the rows are built: nothing said means nothing inside, not out of view)
    assert!(has(&h, "keywordRow:beach") && has(&h, "keywordRow:Weddings"));
    assert!(!has(&h, "keywordInside:beach") && !has(&h, "keywordInside:Weddings"));
    // its own tick changes nothing
    give(&mut h, &ids, &["travel"]);
    assert_eq!(number(&h, "travel"), "3");
    // open: the levels inside it that are closed say it instead
    h.app.ui.keyword_list_open.push("travel".to_string());
    h.settle(SETTLE);
    assert!(!has(&h, "keywordInside:travel"));
    assert_eq!((number(&h, "travel|Georgia"), number(&h, "travel|Italy")), ("1".to_owned(), "2".to_owned()));
    // with nothing selected nothing is ticked, inside or not
    select(&mut h, &[]);
    assert!(has(&h, "keywordRow:travel|Italy") && !h.app.widgets.iter().any(|(w, _)| w.starts_with("keywordInside:")));
}
fn select(h: &mut Headless, ids: &[u64]) {
    ask(h, "engine.execute", json!({"command": "library.select", "params": {"ids": ids}}));
}

/// Given one photo, several, a closed stack or none selected, when All Keywords is shown, then a line over its rows
/// says what a tick does or that it needs a photo; when no keyword matches the filter there is nothing to tick and no
/// line.
#[test]
fn a_line_over_the_rows_says_what_a_tick_does() {
    const LINES: [&str; 3] = ["Tick to add to this photo", "Tick to add to the 2 selected photos", "Select photos to use the tick boxes"];
    let (mut h, ids) = two_selected();
    let said = |h: &Headless| LINES.into_iter().filter(|line| h.painted_text().iter().any(|text| text == line)).collect::<Vec<_>>();
    assert_eq!(said(&h), [LINES[1]]);
    select(&mut h, &ids[..1]);
    assert_eq!(said(&h), [LINES[0]]);
    ask(&mut h, "engine.execute", json!({"command": "stack.group", "params": {"ids": ids, "collapsed": true}}));
    select(&mut h, &ids[..1]);
    assert_eq!(said(&h), [LINES[1]], "a tick changes every photo of a closed stack");
    select(&mut h, &[]);
    assert_eq!(said(&h), [LINES[2]]);
    ask(&mut h, "ui.clickWidget", json!({"id": "field:keywordFilter"}));
    ask(&mut h, "ui.text", json!({"text": "no such keyword"}));
    assert!(said(&h).is_empty() && !has(&h, "keywordListHint"), "{:?}", said(&h));
}

/// Given no keyword picked, the trash button is greyed and its tooltip says what to do first; once one is picked, it can
/// be used and its tooltip is its name.
#[test]
fn the_trash_button_waits_for_a_picked_keyword_and_says_so() {
    const WHY: &str = "Click a keyword's name in the list first";
    const NAME: &str = "Delete Keyword from Library…";
    let (mut h, _) = two_selected();
    let hovered = |h: &mut Headless| {
        ask(h, "ui.hoverWidget", json!({"id": "keywordList:delete"}));
        for _ in 0..90 {
            h.step();
        }
        let enabled = h.app.widget_hits.iter().find(|(name, _)| name == "keywordList:delete").expect("the button").1.enabled;
        (enabled, on_screen(h))
    };
    let (enabled, said) = hovered(&mut h);
    assert!(!enabled && said.contains(WHY), "{said}");
    crate::tests::keyword_list::scroll_row_to(&mut h, "keywordRow:beach", 500.0);
    ask(&mut h, "ui.clickWidget", json!({"id": "keywordRow:beach"}));
    let (enabled, said) = hovered(&mut h);
    assert!(enabled && said.contains(NAME) && !said.contains(WHY), "{said}");
}

/// Given the menus and dialogs that make or edit a keyword, when each is open, then it speaks of a keyword and of All
/// Keywords, never of a keyword tag or of the Keyword List.
#[test]
fn keywords_are_not_called_tags() {
    let (mut h, _) = two_selected();
    crate::tests::keyword_list::scroll_row_to(&mut h, "keywordRow:beach", 500.0);
    let shows = |h: &Headless, expected: &str| {
        let said = on_screen(h);
        assert!(said.contains(expected), "{expected}: {said}");
        assert!(!said.contains("Keyword Tag") && !said.contains("Keyword List"), "{expected}: {said}");
    };
    ask(&mut h, "ui.clickWidget", json!({"id": "keywordRow:beach", "button": "right"}));
    shows(&h, "New Keyword Inside “beach”…");
    shows(&h, "Edit Keyword…");
    ask(&mut h, "ui.clickWidget", json!({"id": "keywordMenu:create"}));
    shows(&h, "New Keyword");
    shows(&h, "Keyword Options");
    ask(&mut h, "ui.dialog.cancel", json!({}));
    ask(&mut h, "ui.clickWidget", json!({"id": "keywordRow:beach", "count": 2}));
    shows(&h, "Edit Keyword");
}

/// Given a window so low that the rows of All Keywords are below the panel's edge, when Tab goes on from the last button
/// beside the filter, then it reaches the first row and scrolls it into view.
#[test]
fn tab_goes_on_to_the_rows_below_the_edge() {
    for (picked, last) in [(None, "keywordList:create"), (Some("beach"), "keywordList:delete")] {
        let (mut h, _) = two_selected();
        h.app.ui.keyword_list_selected = picked.map(str::to_owned);
        ask(&mut h, "ui.resize", json!({"width": 1400, "height": 500}));
        tab_to(&mut h, last);
        key(&mut h, "Tab");
        let row = focused(&h, "keywordRow:").unwrap_or_else(|| panic!("no row after {last}"));
        // (the scroll glides over a few frames)
        let in_view = |h: &Headless| rect(h, "panel:right_panel").expand(1.0).contains_rect(rect(h, &row));
        assert!(h.step_until(SETTLE, in_view), "{row} after {last}: {:?} in {:?}", rect(&h, &row), rect(&h, "panel:right_panel"));
        assert_eq!(focused(&h, "keywordRow:").as_deref(), Some(row.as_str()), "it keeps the focus");
    }
}

/// The control of All Keywords with the focus.
fn on(h: &Headless) -> Option<String> {
    ["keywordRow:", "keywordRowToggle:", "keywordCheck:", "keywordShow:"].iter().find_map(|start| focused(h, start))
}

/// Presses the keys `steps` one after another, each of which leads to the row of the keyword beside it.
fn walk(h: &mut Headless, steps: &[(&str, &str)]) {
    for (at, (press, path)) in steps.iter().enumerate() {
        key(h, press);
        assert_eq!(on(h), Some(format!("keywordRow:{path}")), "step {at}: {press}");
    }
}

/// Two photos selected, and a level "a" with "a|b" and "a|b|c" in it at the start of the list, closed.
fn with_levels() -> (Headless, Vec<u64>) {
    let (mut h, ids) = two_selected();
    ask(&mut h, "engine.execute", json!({"command": "keyword.create", "params": {"name": "a|b|c"}}));
    ask(&mut h, "engine.execute", json!({"command": "keyword.create", "params": {"name": "aa"}}));
    (h, ids)
}

/// Given the list with a closed level, when Tab comes to it, then it is one stop, on the first row; the arrow keys go to
/// the row above or below, Right opens a level and goes into it, Left goes out of it and closes it, and Home and End go
/// to the ends, also where no row is drawn yet. The row with the focus is in sight, no photo is stepped to, one Tab leaves
/// the list, and Shift+Tab comes back to the row used last.
#[test]
fn the_list_is_one_tab_stop_with_the_arrows_inside() {
    let (mut h, _) = with_levels();
    for i in 0..80 {
        ask(&mut h, "engine.execute", json!({"command": "keyword.create", "params": {"name": format!("zz{i:02}")}}));
    }
    let active = h.app.session.active();
    assert_eq!(tab_to(&mut h, "keywordRow:"), "keywordRow:a");
    walk(
        &mut h,
        &[
            ("ArrowUp", "a"),
            ("ArrowDown", "aa"),
            ("ArrowLeft", "aa"),
            ("ArrowRight", "aa"),
            ("ArrowUp", "a"),
            // (opens it, goes in, opens the next and goes in)
            ("ArrowRight", "a"),
            ("ArrowRight", "a|b"),
            ("ArrowRight", "a|b"),
            ("ArrowRight", "a|b|c"),
            ("ArrowDown", "aa"),
            ("ArrowUp", "a|b|c"),
            ("ArrowLeft", "a|b"),
            // (closes it)
            ("ArrowLeft", "a|b"),
            ("ArrowDown", "aa"),
            ("ArrowUp", "a|b"),
            ("ArrowLeft", "a"),
            ("ArrowLeft", "a"),
            ("ArrowDown", "aa"),
        ],
    );
    assert!(!has(&h, "keywordRow:zz79"), "the last row is not drawn yet");
    for (press, path) in [("End", "zz79"), ("ArrowDown", "zz79"), ("ArrowUp", "zz78"), ("Home", "a"), ("End", "zz79")] {
        walk(&mut h, &[(press, path)]);
        let row = format!("keywordRow:{path}");
        // (the scroll glides over a few frames)
        let in_view = |h: &Headless| rect(h, "panel:right_panel").expand(1.0).contains_rect(rect(h, &row));
        assert!(h.step_until(SETTLE, in_view), "{press}: {:?}", rect(&h, &row));
        assert_eq!(on(&h).as_deref(), Some(row.as_str()), "it keeps the focus");
    }
    key(&mut h, "ArrowUp");
    for shift in [false, true] {
        ask(&mut h, "ui.key", json!({"key": "Tab", "shift": shift}));
        assert_eq!(on(&h), None, "one press leaves, backwards: {shift}");
        ask(&mut h, "ui.key", json!({"key": "Tab", "shift": !shift}));
        assert_eq!(on(&h).as_deref(), Some("keywordRow:zz78"), "back, left backwards: {shift}");
    }
    assert_eq!(h.app.session.active(), active, "the photos stay");
}

/// Given the focus on a row with two photos selected, when Space is pressed, then the keyword goes to both, and pressed
/// again off both, one undo step each, also when the key is held; when Return is pressed, the keyword is picked and the
/// photos keep what they have.
#[test]
fn space_ticks_the_focused_row_and_return_picks_it() {
    let (mut h, ids) = with_levels();
    tab_to(&mut h, "keywordRow:");
    walk(&mut h, &[("ArrowDown", "aa")]);
    let undo = h.app.session.undo.len();
    for (steps, ticked) in [(1, true), (2, false), (3, true)] {
        hold(&mut h, egui::Key::Space, Some(" "));
        assert_eq!((all_have(&h, &ids, "aa"), none_has(&h, &ids, "aa")), (ticked, !ticked), "press {steps}");
        assert_eq!(h.app.session.undo.len(), undo + steps, "one step for each press");
        assert_eq!(on(&h).as_deref(), Some("keywordRow:aa"));
    }
    assert_eq!(h.app.ui.keyword_list_selected, None, "Space picks nothing");
    key(&mut h, "Enter");
    assert_eq!(h.app.ui.keyword_list_selected.as_deref(), Some("aa"));
    assert_eq!(h.app.session.undo.len(), undo + 3, "Return ticks nothing");
    assert!(h.app.ui.view.is_grid(), "neither key is the photos'");
}

/// A keyword inside another is called by its own name first, on its row and on its tick box, however the capsules are
/// shown.
#[test]
fn a_row_and_its_tick_say_the_keywords_own_name_first() {
    use egui::accesskit::Role;
    let (mut h, _) = with_levels();
    tab_to(&mut h, "keywordRow:");
    walk(&mut h, &[("ArrowRight", "a"), ("ArrowRight", "a|b")]);
    for shown in [crate::state::KeywordChips::Paths, crate::state::KeywordChips::Grouped] {
        h.app.ui.settings.keyword_chips = shown;
        h.settle(SETTLE);
        let tree = tree(&mut h);
        for (role, name) in [(Role::TreeItem, "b, in a"), (Role::CheckBox, "Add b, in a to the selected photos (2)")] {
            assert!(tree.iter().any(|n| n.role() == role && n.label() == Some(name)), "{shown:?}: no {name}");
        }
    }
}

/// A screen reader gets a tree called All Keywords: each row is an item of it, with its level and, when it holds keywords,
/// whether it is open, and the row's triangle, tick box and arrow are inside that item.
#[test]
fn the_list_is_a_tree_to_a_screen_reader() {
    let (mut h, _) = with_levels();
    h.app.ui.keyword_list_open.push("a".to_owned());
    h.settle(SETTLE);
    tab_to(&mut h, "keywordRow:");
    let said = h.request("ui.accessibility", json!({}), SETTLE)["result"].clone();
    let nodes = said["nodes"].as_array().expect("the tree");
    assert_eq!(nodes[said["focus"].as_u64().unwrap() as usize]["name"], "a", "the row with the focus");
    let found = h.request("ui.accessibility", json!({"filter": "B, in"}), SETTLE)["result"]["nodes"].clone();
    assert!(found.as_array().unwrap().iter().all(|n| n.to_string().contains("b, in a")) && found[0]["role"] == "TreeItem", "{found}");
    let inside = |node: &serde_json::Value| node["parent"].as_u64().map(|at| &nodes[at as usize]);
    let item = |name: &str| nodes.iter().find(|n| n["role"] == "TreeItem" && n["name"] == name).unwrap_or_else(|| panic!("no row {name}"));
    for (name, level, open) in [("a", 1, json!(true)), ("b, in a", 2, json!(false)), ("aa", 1, json!(null))] {
        let row = item(name);
        assert_eq!((&row["level"], &row["expanded"]), (&json!(level), &open), "{name}");
        let tree = inside(row).unwrap();
        assert_eq!((&tree["role"], &tree["name"]), (&json!("Tree"), &json!("All Keywords")), "{name}");
        let controls = nodes.iter().filter(|n| inside(n).is_some_and(|p| p["id"] == row["id"])).count();
        assert_eq!(controls, if open.is_null() { 2 } else { 3 }, "{name}");
    }
}

/// Given no photo selected, when the list is shown, then its tick boxes are unavailable, to a screen reader too, and the
/// row says why; Space on a row changes nothing. With a photo the row says whether its keyword is ticked.
#[test]
fn without_a_photo_the_ticks_are_unavailable() {
    use egui::accesskit::{Role, Toggled};
    let (mut h, _) = with_levels();
    // (the last of the rows asked for, so that the others are in sight too)
    crate::tests::keyword_list::scroll_row_to(&mut h, "keywordRow:Weddings", 1400.0);
    let node = |h: &mut Headless, role: Role, name: &str| {
        tree(h)
            .into_iter()
            .find(|n| n.role() == role && n.label() == Some(name) && (role == Role::CheckBox || n.level().is_some()))
            .unwrap_or_else(|| panic!("no {name}"))
    };
    assert_eq!(node(&mut h, Role::TreeItem, "beach").toggled(), Some(Toggled::True));
    assert_eq!(node(&mut h, Role::TreeItem, "Weddings").toggled(), Some(Toggled::Mixed));
    assert_eq!(node(&mut h, Role::TreeItem, "aa").toggled(), Some(Toggled::False));
    assert_eq!(node(&mut h, Role::TreeItem, "a").is_expanded(), Some(false));
    assert!(!node(&mut h, Role::CheckBox, "Add aa to the selected photos (2)").is_disabled());
    select(&mut h, &[]);
    assert!(node(&mut h, Role::CheckBox, "Keyword aa").is_disabled());
    let row = node(&mut h, Role::TreeItem, "aa");
    assert_eq!((row.toggled(), row.description()), (None, Some("Select photos to use the tick boxes")));
    // (from the filter past New Keyword; Delete Keyword waits for a picked one)
    ask(&mut h, "ui.clickWidget", json!({"id": "field:keywordFilter"}));
    key(&mut h, "Tab");
    key(&mut h, "Tab");
    assert!(on(&h).is_some(), "Tab still comes to the list");
    let undo = h.app.session.undo.len();
    key(&mut h, "Space");
    assert_eq!(h.app.session.undo.len(), undo);
    assert!(h.app.ui.view.is_grid() && on(&h).is_some(), "Space stays in the list");
}

/// Given the focus on a row, when its menu is opened by keyboard, then Show Photos with Keyword in it shows the keyword's
/// photos: what the arrow at the row's end does for the mouse.
#[test]
fn a_rows_menu_shows_its_photos_by_keyboard() {
    let (mut h, _) = two_selected();
    tab_to(&mut h, "keywordRow:");
    ask(&mut h, "ui.key", json!({"key": "F10", "shift": true}));
    assert!(has(&h, "keywordMenu:show"), "the menu is open");
    for _ in 0..12 {
        if focused(&h, "keywordMenu:show").is_some() {
            break;
        }
        key(&mut h, "ArrowDown");
    }
    key(&mut h, "Enter");
    assert!(h.app.session.filter.keyword.is_some(), "the photos with it are shown");
}

/// Given a level that was open when the last keyword in it was deleted, when Right is pressed on its row, then the focus
/// stays there: there is nothing inside to go into, and the row below is another keyword's.
#[test]
fn right_stays_on_a_keyword_that_has_nothing_inside_any_more() {
    let (mut h, _) = two_selected();
    for name in ["a", "a|b", "aa"] {
        ask(&mut h, "engine.execute", json!({"command": "keyword.create", "params": {"name": name}}));
    }
    tab_to(&mut h, "keywordRow:");
    walk(&mut h, &[("ArrowRight", "a"), ("ArrowRight", "a|b"), ("ArrowLeft", "a")]);
    ask(&mut h, "engine.execute", json!({"command": "keyword.delete", "params": {"keyword": "a|b"}}));
    assert!(has(&h, "keywordRow:a") && !has(&h, "keywordRow:a|b"));
    walk(&mut h, &[("ArrowRight", "a"), ("ArrowRight", "a"), ("ArrowDown", "aa")]);
}

/// At the panel's usual width and at its least, each thing to click on a row, however deep it is, takes clicks in an area
/// of 24 by 24 points or more, none of these areas lies over another, and the name keeps some room between them. A level
/// stands further in than the one it is in.
#[test]
fn a_rows_controls_are_large_enough_to_hit() {
    let names: Vec<String> = ('a'..='l').map(String::from).collect();
    // (every level above the last one, which stays closed: its keyword is ticked, so the row over it has the check too)
    let paths: Vec<String> = (1..names.len()).map(|n| names[..n].join("|")).collect();
    for width in [250.0, 400.0] {
        let (mut h, ids) = two_selected();
        ask(&mut h, "ui.set", json!({"rightWidth": width}));
        give(&mut h, &ids, &[names.join("|")]);
        h.app.ui.keyword_list_open.extend_from_slice(&paths[..paths.len() - 1]);
        h.settle(SETTLE);
        let mut above = f32::NEG_INFINITY;
        for path in &paths {
            ask(&mut h, "ui.revealWidget", json!({"id": format!("keywordRow:{path}")}));
            let areas = ["keywordRowToggle", "keywordCheck", "keywordShow"].map(|control| {
                let name = format!("{control}:{path}");
                h.app.widget_hits.iter().find(|(w, _)| *w == name).unwrap_or_else(|| panic!("no {name}")).1.interact_rect
            });
            for (i, area) in areas.iter().enumerate() {
                assert!(area.width() >= 23.99 && area.height() >= 23.99, "{path} at {width}: {area:?}");
                assert!(areas.iter().skip(i + 1).all(|other| area.right() <= other.left() + 0.01), "{path} at {width}: {areas:?}");
            }
            let [toggle, tick, arrow] = areas;
            assert!(arrow.left() - tick.right() > 24.0, "no room for the name of {path} at {width}: {areas:?}");
            assert!(toggle.left() > above, "{path} at {width}: {toggle:?} after {above}");
            above = toggle.left();
        }
        assert!(has(&h, &format!("keywordInside:{}", paths[paths.len() - 1])), "the deepest row has the check");
    }
}

/// Given a keyword that new ones go inside, one that the keyword shortcut adds and a closed level with a ticked keyword in
/// it, when the pointer rests on the mark on its row, then the tooltip says what the mark means, and not the keyword's path
/// too, which the rest of the row shows. The same holds for a tick box that waits for a photo.
#[test]
fn the_marks_after_a_name_say_what_they_mean() {
    let (mut h, ids) = with_levels();
    ask(&mut h, "engine.execute", json!({"command": "keyword.create", "params": {"name": "a|d"}}));
    give(&mut h, &ids, &["a|b|c".to_owned()]);
    ask(&mut h, "engine.execute", json!({"command": "keyword.setDefaultParent", "params": {"keyword": "a|b"}}));
    ask(&mut h, "engine.execute", json!({"command": "keyword.setShortcut", "params": {"keywords": ["a|d"]}}));
    h.app.ui.keyword_list_open.push("a".to_owned());
    h.settle(SETTLE);
    let hover = |h: &mut Headless, widget: &str| {
        ask(h, "ui.hoverWidget", json!({"id": widget}));
        for _ in 0..90 {
            h.step();
        }
    };
    let shows_path = |h: &Headless| h.painted_text().iter().any(|text| text == "a › b" || text == "a › d");
    let marks = [
        ("keywordDefault:a|b", "New keywords go inside this keyword"),
        ("keywordInside:a|b", "Inside: c"),
        ("keywordShortcut:a|d", "Part of the keyword shortcut"),
    ];
    for (mark, says) in marks {
        assert!(!on_screen(&h).contains(says));
        hover(&mut h, mark);
        assert!(on_screen(&h).contains(says) && !shows_path(&h), "{mark}: {}", on_screen(&h));
    }
    hover(&mut h, "keywordRow:a|b");
    assert!(shows_path(&h), "the row itself: {}", on_screen(&h));
    select(&mut h, &[]);
    ask(&mut h, "ui.revealWidget", json!({"id": "keywordRow:a|b"}));
    hover(&mut h, "keywordCheck:a|b");
    assert!(on_screen(&h).contains("Select photos to tick") && !shows_path(&h), "{}", on_screen(&h));
}
