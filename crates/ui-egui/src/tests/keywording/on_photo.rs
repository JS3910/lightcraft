//! The selection's keywords as capsules.

use serde_json::json;

use super::{SETTLE, T, all_have, ask, count, give, has, keywords_of, none_has, on_screen, others, rect, sixteen, toast, two_selected, typed};
use crate::headless::Headless;

/// Closes the open menu with Esc and waits until it has faded.
fn close_menu(h: &mut Headless) {
    ask(h, "ui.key", json!({"key": "Escape"}));
    for _ in 0..30 {
        h.step();
    }
    assert!(!has(h, "keywordChipMenu:show"), "the menu is shut");
}

/// Moves the keyboard focus from the Add keyword field to the name of `keyword`.
fn tab_to_name(h: &mut Headless, keyword: &str) {
    ask(h, "ui.clickWidget", json!({"id": "field:keyword"}));
    let widget = format!("keywordChip:{keyword}");
    for _ in 0..40 {
        ask(h, "ui.key", json!({"key": "Tab"}));
        let on = craft::ui::runtime::focus::focused_rec(&h.view.ctx).map(|rec| rec.stop.id);
        if h.app.widget_hits.iter().any(|(name, hit)| *name == widget && Some(hit.id) == on) {
            return;
        }
    }
    panic!("Tab does not reach {widget}");
}

/// The chips are the keywords of every selected photo, not only the active one's; a keyword only
/// some of them have is marked.
#[test]
fn the_chips_are_the_selections_keywords() {
    let (h, _) = two_selected();
    assert!(
        has(&h, "keywordChip:beach") && has(&h, "keywordChip:Weddings"),
        "{:?}",
        h.app.widgets.iter().filter(|(w, _)| w.starts_with("keywordChip")).collect::<Vec<_>>()
    );
    assert!(has(&h, "keywordChipPartial:Weddings"), "only one of the two has Weddings");
    assert!(!has(&h, "keywordChipPartial:beach"), "both have beach");
}

// A keyword that only some of the selected photos have says how many, on screen and to a screen reader; one they all have
// says no number.
#[test]
fn a_keyword_only_some_photos_have_says_how_many() {
    let (mut h, _) = two_selected();
    let said = h.painted_text();
    assert_eq!(said.iter().filter(|text| *text == "1 of 2").count(), 1, "{said:?}");
    assert!(!said.iter().any(|text| text.ends_with('*') || text == "2 of 2"), "{said:?}");
    h.view.ctx.enable_accesskit();
    for _ in 0..3 {
        h.step();
    }
    let tree = h.view.accesskit.as_ref().expect("AccessKit is on");
    let name = |label: &str| {
        let button = |n: &&egui::accesskit::Node| n.label() == Some(label) && n.has_popup().is_some();
        tree.nodes.iter().map(|(_, n)| n).find(button).unwrap_or_else(|| panic!("no {label}"))
    };
    assert!(name("Weddings").description().is_some_and(|d| d.contains("1 of 2")), "{:?}", name("Weddings"));
    assert!(!name("beach").description().is_some_and(|d| d.contains(" of ")), "{:?}", name("beach"));
    assert_eq!(name("beach").has_popup(), Some(egui::accesskit::HasPopup::Menu));
}

// A screen reader hears whether a keyword's menu is open, however it was opened, and which keyword its × removes.
#[test]
fn a_capsule_tells_a_screen_reader_of_its_menu_and_its_cross() {
    let (mut h, _) = two_selected();
    h.view.ctx.enable_accesskit();
    let expanded = |h: &mut Headless| {
        for _ in 0..3 {
            h.step();
        }
        let tree = h.view.accesskit.as_ref().expect("AccessKit is on");
        let cross = tree.nodes.iter().map(|(_, n)| n).find(|n| n.label() == Some("Remove “beach”")).expect("the ×");
        assert_eq!((cross.role(), cross.has_popup()), (egui::accesskit::Role::Button, None));
        let name = |label: &str| tree.nodes.iter().map(|(_, n)| n).find(|n| n.label() == Some(label) && n.has_popup().is_some());
        ["beach", "Weddings"].map(|label| name(label).unwrap_or_else(|| panic!("no {label}")).is_expanded())
    };
    assert_eq!(expanded(&mut h), [Some(false), Some(false)]);
    for button in ["left", "right"] {
        ask(&mut h, "ui.clickWidget", json!({"id": "keywordChip:beach", "button": button}));
        assert_eq!(expanded(&mut h), [Some(true), Some(false)], "{button}");
        close_menu(&mut h);
        assert_eq!(expanded(&mut h), [Some(false), Some(false)], "{button}");
    }
}

/// Only the × removes a keyword, from every selected photo; a click on the chip itself doesn't.
#[test]
fn only_the_cross_removes_a_keyword() {
    let (mut h, ids) = two_selected();
    ask(&mut h, "ui.clickWidget", json!({"id": "keywordChip:beach"}));
    assert!(ids.iter().all(|id| keywords_of(&h, *id).contains(&"beach".to_string())), "a click on the chip keeps it");
    close_menu(&mut h);
    ask(&mut h, "ui.clickWidget", json!({"id": "keywordChipRemove:beach"}));
    assert!(ids.iter().all(|id| !keywords_of(&h, *id).contains(&"beach".to_string())), "× took it off both");
}

// Given a keyword's name,
// when it is clicked, right-clicked, or has the focus and Return, Space, Shift+F10 or the Menu key is pressed,
// then its menu opens and no photo's keywords change. "Add to All Selected Photos" is in it only while a photo lacks the
// keyword.
#[test]
fn a_click_and_the_menu_keys_open_a_keywords_menu() {
    let (mut h, ids) = two_selected();
    let before: Vec<_> = ids.iter().map(|id| keywords_of(&h, *id)).collect();
    let undo = h.app.session.undo.len();
    for (keyword, partial) in [("Weddings", true), ("beach", false)] {
        for (how, by_key, params) in [
            ("click", false, json!({"id": format!("keywordChip:{keyword}")})),
            ("right-click", false, json!({"id": format!("keywordChip:{keyword}"), "button": "right"})),
            ("Return", true, json!({"key": "Enter"})),
            ("Space", true, json!({"key": "Space"})),
            ("Shift+F10", true, json!({"key": "F10", "shift": true})),
            ("the Menu key", true, json!({"key": "Menu"})),
        ] {
            if by_key {
                tab_to_name(&mut h, keyword);
            }
            ask(&mut h, if by_key { "ui.key" } else { "ui.clickWidget" }, params);
            for item in ["remove", "show", "edit"] {
                assert!(has(&h, &format!("keywordChipMenu:{item}")), "{how} on {keyword}: {item}");
            }
            assert_eq!(has(&h, "keywordChipMenu:add"), partial, "{how} on {keyword}");
            assert!(!has(&h, "keywordChipMenu:delete"), "no library-wide delete");
            close_menu(&mut h);
        }
    }
    assert_eq!(ids.iter().map(|id| keywords_of(&h, *id)).collect::<Vec<_>>(), before);
    assert_eq!(h.app.session.undo.len(), undo);
}

// A key held on a keyword's name opens the menu and does nothing in it: the menu's first row would change the photos.
#[test]
fn a_held_key_on_a_keywords_name_only_opens_its_menu() {
    for (key, typed) in [(egui::Key::Enter, None), (egui::Key::Space, Some(" "))] {
        let (mut h, ids) = two_selected();
        let before: Vec<_> = ids.iter().map(|id| keywords_of(&h, *id)).collect();
        tab_to_name(&mut h, "Weddings");
        let event = |pressed| egui::Event::Key { key, physical_key: Some(key), pressed, repeat: false, modifiers: egui::Modifiers::NONE };
        for _ in 0..12 {
            h.events.push(event(true));
            h.events.extend(typed.map(|text: &str| egui::Event::Text(text.to_owned())));
            h.step();
        }
        h.events.push(event(false));
        h.settle(SETTLE);
        assert!(has(&h, "keywordChipMenu:add"), "{key:?}: the menu is open");
        assert_eq!(ids.iter().map(|id| keywords_of(&h, *id)).collect::<Vec<_>>(), before, "{key:?}");
    }
}

/// A chip's menu acts on the selection, never on the whole library: give a keyword only some have
/// to all of them, take it off them, show its photos, or edit it (Edit Keyword). Deleting a
/// keyword from every photo of the library is All Keywords'.
#[test]
fn a_chips_menu_acts_on_the_selection() {
    let (mut h, ids) = two_selected();
    ask(&mut h, "ui.clickWidget", json!({"id": "keywordChip:Weddings"}));
    ask(&mut h, "ui.clickWidget", json!({"id": "keywordChipMenu:add"}));
    assert!(all_have(&h, &ids, "Weddings"), "given to both");
    assert!(!on_screen(&h).contains("1 of 2"));
    ask(&mut h, "ui.clickWidget", json!({"id": "keywordChip:Weddings", "button": "right"}));
    ask(&mut h, "ui.clickWidget", json!({"id": "keywordChipMenu:edit"}));
    assert!(matches!(&h.app.ui.dialog, Some(crate::state::Dialog::KeywordTag { editing: Some(k), .. }) if k == "Weddings"), "{:?}", h.app.ui.dialog);
}

// Show Photos with Keyword shows the photos of the library that have it.
#[test]
fn a_keywords_menu_shows_its_photos() {
    let (mut h, ids) = two_selected();
    ask(&mut h, "ui.clickWidget", json!({"id": "keywordChip:Weddings"}));
    ask(&mut h, "ui.clickWidget", json!({"id": "keywordChipMenu:show"}));
    let shown: Vec<u64> = h.app.session.visible_cloned().iter().map(|p| p.0).collect();
    assert!(shown.contains(&ids[0]) && !shown.contains(&ids[1]), "{shown:?}");
    assert!(shown.iter().all(|id| keywords_of(&h, *id).iter().any(|k| k == "Weddings")), "{shown:?}");
}

// Given the panel at its least width and a keyword deep inside others that only one of two photos has,
// then its upper levels give way: its own name, "1 of 2" and the × stay. The tooltip has the whole path.
#[test]
fn a_long_path_keeps_its_own_name_and_count() {
    let (mut h, ids) = two_selected();
    ask(
        &mut h,
        "engine.execute",
        json!({"command": "photo.setMeta", "params": {"ids": [ids[0]], "keywords": ["Places|Italy|Lazio|Rome|Trastevere"]}}),
    );
    ask(&mut h, "ui.set", json!({"rightWidth": 250}));
    let said = h.painted_text();
    let shown = said.iter().find(|text| text.ends_with(" › Trastevere")).unwrap_or_else(|| panic!("{said:?}"));
    assert!(shown.starts_with('…') && !shown.contains("Places"), "{shown}");
    assert!(said.iter().any(|text| text == "1 of 2"));
    let (panel, chip) = (rect(&h, "panel:right_panel"), "Places|Italy|Lazio|Rome|Trastevere");
    assert!(rect(&h, &format!("keywordChipRemove:{chip}")).right() < panel.right());
    ask(&mut h, "ui.hoverWidget", json!({"id": format!("keywordChip:{chip}")}));
    for _ in 0..90 {
        h.step();
    }
    assert!(on_screen(&h).contains("Places › Italy › Lazio › Rome › Trastevere"), "{:?}", h.painted_text());
}

/// Chips wrap whole and stay inside the panel: none overlaps another or runs past the panel's
/// edge, and one longer than the panel is shortened to fit (a chip laid out in what was left of a
/// line used to wrap its own text, a letter a line, over the others).
#[test]
fn chips_wrap_whole_inside_the_panel() {
    let (mut h, ids) = two_selected();
    let long = "Places|Portugal|Lisbon|Belém tower and the old town square on the river";
    let r = h.request(
        "engine.execute",
        json!({"command": "photo.setMeta", "params": {"ids": ids, "addKeywords": ["Events|Weddings", "sunset", "Places|Portugal|Lisbon", "harbour", long]}}),
        T,
    );
    assert_eq!(r["ok"], true, "{r}");
    h.settle(SETTLE);
    let panel = h.app.widgets.iter().find(|(w, _)| w == "panel:right_panel").map(|(_, r)| *r).expect("the right panel");
    let chips: Vec<(String, egui::Rect)> = h.app.widgets.iter().filter(|(w, _)| w.starts_with("keywordChip:")).cloned().collect();
    assert!(chips.len() >= 6, "{chips:?}");
    for (i, (id, r)) in chips.iter().enumerate() {
        assert!(r.height() < 30.0, "{id} on one line: {r:?}");
        assert!(r.left() >= panel.left() && r.right() <= panel.right(), "{id} inside the panel: {r:?} in {panel:?}");
        for (other, o) in chips.iter().skip(i + 1) {
            assert!(!r.intersects(o.shrink(0.5)), "{id} overlaps {other}");
        }
    }
}

/// With an active photo and nothing else selected, the box is that photo's, as the commands are:
/// its chips show (keywords typed go to it), and All Keywords ticks what it has.
#[test]
fn the_active_photo_alone_is_the_selection() {
    let (mut h, ids) = two_selected();
    ask(&mut h, "engine.execute", json!({"command": "library.select", "params": {"ids": [], "active": ids[0]}}));
    assert_eq!(h.app.session.selection.active.map(|p| p.0), Some(ids[0]));
    assert!(h.app.session.selection.ids.is_empty());
    assert!(has(&h, "keywordChip:Weddings") && !has(&h, "keywordChipPartial:Weddings"), "the active photo's keywords");
    let ticks = crate::panels::keyword_list::Ticks::of(&h.app.session.catalog, &h.app.session.selected());
    assert_eq!(ticks.tick("Weddings"), crate::panels::keyword_list::Tick::All);
    assert!(has(&h, "keywordCheck:beach"));
}

// Given keywords inside the same keyword and the box set to group them,
// when the panel is drawn,
// then they share a line naming that keyword and their chips say only what is below it, side by
// side where they fit; each chip still acts on its whole keyword.
#[test]
fn grouped_keywords_share_a_line_naming_their_parent() {
    let (mut h, ids) = two_selected();
    let keywords: Vec<String> = ["Places|Italy|Rome", "Places|Italy|Venice", "Transport|Ferry", "sea"].iter().map(|s| s.to_string()).collect();
    give(&mut h, &ids, &keywords);
    assert_eq!(
        count(&h, "keywordGroup:"),
        0,
        "whole names unless asked: {:?}",
        h.app.widgets.iter().filter(|(w, _)| w.starts_with("keywordGroup")).collect::<Vec<_>>()
    );
    let whole = rect(&h, "keywordChip:Places|Italy|Rome").width();

    h.app.ui.settings.keyword_chips = crate::state::KeywordChips::Grouped;
    h.settle(SETTLE);
    let heading = rect(&h, "keywordGroup:Places|Italy");
    let (rome, venice) = (rect(&h, "keywordChip:Places|Italy|Rome"), rect(&h, "keywordChip:Places|Italy|Venice"));
    assert!(rome.top() >= heading.bottom(), "under its heading: {rome:?} {heading:?}");
    assert_eq!(rome.top(), venice.top(), "side by side");
    assert!(rome.width() < whole, "the chip says only “Rome”: {} < {whole}", rome.width());
    // a keyword that shares nothing has no heading and comes first
    assert!(!has(&h, "keywordGroup:Transport") && !has(&h, "keywordGroup:"), "one keyword is no group");
    assert!(rect(&h, "keywordChip:sea").top() < heading.top());
    // the × still takes the whole keyword off both
    ask(&mut h, "ui.clickWidget", json!({"id": "keywordChipRemove:Places|Italy|Rome"}));
    assert!(ids.iter().all(|id| !keywords_of(&h, *id).iter().any(|k| k == "Places|Italy|Rome")));
    assert!(ids.iter().all(|id| keywords_of(&h, *id).iter().any(|k| k == "Places|Italy|Venice")));
}

// Given sixteen keywords and the grouped box,
// when the panel is drawn,
// then eight lines show with "Show N More" for the rest, which shows them all; "Show Fewer" brings the
// short list back. All Keywords is nearer the top for it.
#[test]
fn a_long_grouped_list_is_shortened_until_asked_for() {
    let (mut h, ids) = two_selected();
    h.app.ui.settings.keyword_chips = crate::state::KeywordChips::Grouped;
    give(&mut h, &ids, &sixteen());
    assert_eq!(count(&h, "keywordChip:"), 7, "a heading and seven chips");
    assert!(has(&h, "keywordChipsMore") && !has(&h, "keywordChipsFewer"));
    assert!(on_screen(&h).contains("Show 9 More"));
    let list_short = rect(&h, "field:keywordFilter").top();

    ask(&mut h, "ui.clickWidget", json!({"id": "keywordChipsMore"}));
    assert_eq!(count(&h, "keywordChip:"), 16);
    assert!(has(&h, "keywordChipsFewer") && !has(&h, "keywordChipsMore"));
    assert!(rect(&h, "field:keywordFilter").top() > list_short + 80.0, "{} from {list_short}", rect(&h, "field:keywordFilter").top());
    ask(&mut h, "ui.clickWidget", json!({"id": "keywordChipsFewer"}));
    assert_eq!(count(&h, "keywordChip:"), 7);
}

// Given a selection with hundreds of keywords and the whole-name box (the default),
// when the panel is drawn,
// then only the chips of its first lines are laid out, with "Show N More" for the rest, which shows
// them all; "Show Fewer" brings the short list back (issue #4352).
#[test]
fn a_long_whole_name_list_is_shortened_until_asked_for() {
    let (mut h, ids) = two_selected();
    let many: Vec<String> = (0..300).map(|i| format!("Subjects|keyword {i:03}")).collect();
    give(&mut h, &ids, &many);
    let short = count(&h, "keywordChip:");
    assert!(short > 0 && short < many.len() / 4, "a few lines of {}: {short}", many.len());
    assert!(has(&h, "keywordChipsMore") && !has(&h, "keywordChipsFewer"));
    assert_eq!(count(&h, "keywordGroup:"), 0, "whole names have no headings");

    ask(&mut h, "ui.clickWidget", json!({"id": "keywordChipsMore"}));
    assert_eq!(count(&h, "keywordChip:"), many.len());
    assert!(has(&h, "keywordChipsFewer") && !has(&h, "keywordChipsMore"));
    // (the whole list reaches past the window: the panel is scrolled down to its end)
    ask(&mut h, "ui.hoverWidget", json!({"id": "keywordChip:Subjects|keyword 000"}));
    let below = rect(&h, "keywordChipsFewer").top() - 400.0;
    ask(&mut h, "ui.scroll", json!({"dx": 0, "dy": -below}));
    // (the scroll eases in over a few frames)
    h.settle(SETTLE);
    ask(&mut h, "ui.clickWidget", json!({"id": "keywordChipsFewer"}));
    assert_eq!(count(&h, "keywordChip:"), short);
}

// Given the grouped box, chips stay inside the panel and never overlap, whatever their length.
#[test]
fn grouped_chips_stay_inside_the_panel() {
    let (mut h, ids) = two_selected();
    h.app.ui.settings.keyword_chips = crate::state::KeywordChips::Grouped;
    let long = "Places|Portugal|Lisbon|Belém tower and the old town square on the river by the bridge";
    let keywords: Vec<String> =
        ["Events|Weddings", "Events|Birthdays", "sunset", "Places|Portugal|Porto", long].iter().map(|s| s.to_string()).collect();
    give(&mut h, &ids, &keywords);
    let panel = rect(&h, "panel:right_panel");
    let chips: Vec<(String, egui::Rect)> = h.app.widgets.iter().filter(|(w, _)| w.starts_with("keywordChip:")).cloned().collect();
    assert_eq!(chips.len(), 5, "{chips:?}");
    for (i, (id, r)) in chips.iter().enumerate() {
        assert!(r.left() >= panel.left() && r.right() <= panel.right(), "{id} inside the panel: {r:?} in {panel:?}");
        for (other, o) in chips.iter().skip(i + 1) {
            assert!(!r.intersects(o.shrink(0.5)), "{id} overlaps {other}");
        }
    }
}

// Given a selection without keywords, the box says so (as its other two views do).
#[test]
fn a_selection_without_keywords_says_so() {
    let (mut h, ids) = two_selected();
    give(&mut h, &ids, &[]);
    assert!(has(&h, "keywordChipsEmpty"));
    h.app.ui.settings.keyword_chips = crate::state::KeywordChips::Grouped;
    h.settle(SETTLE);
    assert!(has(&h, "keywordChipsEmpty"));
}

// The box's title says how many photos its keywords are of, and is above them.
#[test]
fn the_box_says_how_many_photos_it_is_for() {
    let (mut h, ids) = two_selected();
    assert!(on_screen(&h).contains("On 2 Selected Photos"));
    assert!(rect(&h, "keywordScope").bottom() <= rect(&h, "keywordChip:beach").top(), "above the chips it is about");
    ask(&mut h, "engine.execute", json!({"command": "library.select", "params": {"ids": [ids[0]]}}));
    let said = on_screen(&h);
    assert!(said.contains("On This Photo") && !said.contains("Selected Photos"), "one photo");
}

// The × is a target as tall as its chip and as wide as that, apart from the name next to it.
#[test]
fn the_cross_is_as_tall_as_its_chip() {
    let (h, _) = two_selected();
    let (name, cross) = (rect(&h, "keywordChip:beach"), rect(&h, "keywordChipRemove:beach"));
    assert!(cross.height() >= 24.0 && cross.width() >= 24.0, "{cross:?}");
    assert_eq!(cross.height(), name.height());
    assert!(cross.left() >= name.right() - 0.5, "beside the name, not over it: {cross:?} {name:?}");
}

// Given two selected photos and a keyword,
// when its × or its menu takes it off them,
// then a message names the keyword and the photos acted on, and one Undo puts it back.
#[test]
fn taking_a_keyword_off_several_photos_says_so_and_undo_puts_it_back() {
    let (mut h, ids) = two_selected();
    ask(&mut h, "ui.clickWidget", json!({"id": "keywordChipRemove:Weddings"}));
    assert_eq!(toast(&h), "Removed Weddings · 2 photos");
    ask(&mut h, "ui.clickWidget", json!({"id": "keywordChipRemove:beach"}));
    assert!(none_has(&h, &ids, "beach"));
    assert_eq!(toast(&h), "Removed beach · 2 photos");
    ask(&mut h, "engine.execute", json!({"command": "edit.undo", "params": {}}));
    assert!(all_have(&h, &ids, "beach"), "one undo step puts it back on both");

    // the menu's Remove from Selected Photos says the same
    h.app.ui.toast = None;
    ask(&mut h, "ui.clickWidget", json!({"id": "keywordChip:beach"}));
    ask(&mut h, "ui.clickWidget", json!({"id": "keywordChipMenu:remove"}));
    assert!(none_has(&h, &ids, "beach"));
    assert_eq!(toast(&h), "Removed beach · 2 photos");
}

// Names of any length and script stay inside the panel in both layouts, and nothing breaks: a
// name of 400 letters, one of emoji and right-to-left text, levels of one letter.
#[test]
fn any_name_fits_the_panel() {
    let (mut h, ids) = two_selected();
    let long = "x".repeat(400);
    let keywords: Vec<String> =
        vec![long.clone(), format!("a|{long}"), "🙂|العربية|שלום".into(), "🙂|العربية|مرحبا".into(), "a|b|c|d|e|f|g|h".into(), "İ|ı".into()];
    give(&mut h, &ids, &keywords);
    for layout in [crate::state::KeywordChips::Paths, crate::state::KeywordChips::Grouped] {
        h.app.ui.settings.keyword_chips = layout;
        h.settle(SETTLE);
        let panel = rect(&h, "panel:right_panel");
        let chips: Vec<(String, egui::Rect)> = h.app.widgets.iter().filter(|(w, _)| w.starts_with("keywordChip:")).cloned().collect();
        assert_eq!(chips.len(), keywords.len(), "{layout:?}");
        for (id, r) in &chips {
            assert!(
                r.left() >= panel.left() && r.right() <= panel.right(),
                "{layout:?}: {} inside the panel: {r:?}",
                id.chars().take(40).collect::<String>()
            );
            assert!(r.width() > 0.0 && r.height() < 30.0);
        }
    }
    // and typing them offers them without trouble: the photos here all have them, so another
    // photo's emoji keyword is what is offered
    let next = others(&mut h);
    ask(&mut h, "engine.execute", json!({"command": "photo.setMeta", "params": {"ids": [next[0]], "keywords": ["🙂|العربية|سلام"]}}));
    typed(&mut h, &"x".repeat(300));
    ask(&mut h, "ui.key", json!({"key": "Escape"}));
    typed(&mut h, "🙂");
    assert!(has(&h, "kwComplete:🙂|العربية|سلام"), "{:?}", h.app.widgets.iter().filter(|(w, _)| w.starts_with("kwComplete")).collect::<Vec<_>>());
}

// Given a long grouped list shown whole after "Show N More",
// when other photos with a long list are selected,
// then theirs is short again: asking for more was for the photos it was asked of.
#[test]
fn asking_for_more_is_for_the_selection_it_was_asked_of() {
    let (mut h, ids) = two_selected();
    h.app.ui.settings.keyword_chips = crate::state::KeywordChips::Grouped;
    give(&mut h, &ids, &sixteen());
    let next = others(&mut h);
    give(&mut h, &next, &sixteen());
    ask(&mut h, "ui.clickWidget", json!({"id": "keywordChipsMore"}));
    assert_eq!(count(&h, "keywordChip:"), 16);
    // taking a keyword off keeps the list whole: it is still theirs
    ask(&mut h, "engine.execute", json!({"command": "photo.setMeta", "params": {"ids": ids, "removeKeywords": [sixteen()[15]]}}));
    assert_eq!(count(&h, "keywordChip:"), 15);
    ask(&mut h, "engine.execute", json!({"command": "library.select", "params": {"ids": next}}));
    assert_eq!(count(&h, "keywordChip:"), 7, "short again");
    assert!(has(&h, "keywordChipsMore") && !has(&h, "keywordChipsFewer"));
}

// Given a long list that is shortened,
// when a keyword is typed, or given with its key of the keyword set, and its place in the list is among the hidden ones,
// then the list opens to show it, and Show Fewer shuts it again. One that is shown anyway leaves the list short.
#[test]
fn a_long_list_opens_for_a_keyword_just_added_that_it_would_hide() {
    for layout in [crate::state::KeywordChips::Paths, crate::state::KeywordChips::Grouped] {
        let (mut h, ids) = two_selected();
        h.app.ui.settings.keyword_chips = layout;
        ask(&mut h, "engine.execute", json!({"command": "keyword.saveSet", "params": {"name": "Travel", "keywords": ["Subjects|zz last"]}}));
        give(&mut h, &ids, &sixteen());
        assert!(has(&h, "keywordChipsMore"), "{layout:?}: a list given whole stays short");
        typed(&mut h, "Subjects|a first");
        ask(&mut h, "ui.key", json!({"key": "Enter"}));
        assert!(all_have(&h, &ids, "Subjects|a first"));
        assert!(has(&h, "keywordChip:Subjects|a first") && has(&h, "keywordChipsMore"), "{layout:?}: it is in sight");

        typed(&mut h, "Subjects|zz typed");
        ask(&mut h, "ui.key", json!({"key": "Enter"}));
        assert!(has(&h, "keywordChip:Subjects|zz typed") && has(&h, "keywordChipsFewer"), "{layout:?}: typed");
        ask(&mut h, "ui.clickWidget", json!({"id": "keywordChipsFewer"}));
        assert!(!has(&h, "keywordChip:Subjects|zz typed") && has(&h, "keywordChipsMore"), "{layout:?}: shut again");

        ask(&mut h, "ui.key", json!({"key": "1", "alt": true}));
        assert!(all_have(&h, &ids, "Subjects|zz last"));
        assert!(has(&h, "keywordChip:Subjects|zz last"), "{layout:?}: with its key");
    }
}

// Given a long list that is shortened,
// when Paste Metadata, a metadata preset or an edit of other fields too gives the photos a keyword it would hide,
// then it opens as for a typed one. The same again adds nothing, and leaves it short.
#[test]
fn a_long_list_opens_for_a_keyword_that_comes_with_other_metadata() {
    let last = "Subjects|zz last";
    for (id, params) in [
        ("photo.pasteMetadata", json!({})),
        ("metadata.applyPreset", json!({"name": "Harbour"})),
        ("photo.setMeta", json!({"title": "Harbour", "addKeywords": [last]})),
    ] {
        let (mut h, ids) = two_selected();
        let run = |h: &mut Headless, id: &str, params: &serde_json::Value| ask(h, "engine.execute", json!({"command": id, "params": params}));
        let with_last: Vec<String> = sixteen().into_iter().chain([last.to_owned()]).collect();
        run(&mut h, "metadata.savePreset", &json!({"name": "Harbour", "fields": {"title": "Harbour", "keywords": [last]}}));
        give(&mut h, &ids, &with_last);
        run(&mut h, "photo.copyMetadata", &json!({}));
        give(&mut h, &ids, &sixteen());
        assert!(has(&h, "keywordChipsMore"), "{id}: short before");

        run(&mut h, id, &params);
        assert!(all_have(&h, &ids, last), "{id}");
        assert!(has(&h, &format!("keywordChip:{last}")) && has(&h, "keywordChipsFewer"), "{id}");
        ask(&mut h, "ui.clickWidget", json!({"id": "keywordChipsFewer"}));
        run(&mut h, id, &params);
        assert!(has(&h, "keywordChipsMore"), "{id}: nothing was added");
    }
}

// A keyword given to a photo that is not selected opens nothing, also when the selected ones have it among the hidden.
#[test]
fn a_keyword_given_to_another_photo_leaves_the_long_list_short() {
    let (mut h, ids) = two_selected();
    give(&mut h, &ids, &sixteen());
    let next = others(&mut h);
    ask(&mut h, "engine.execute", json!({"command": "photo.setMeta", "params": {"ids": next, "addKeywords": [sixteen()[15]]}}));
    assert!(all_have(&h, &next, &sixteen()[15]));
    assert!(has(&h, "keywordChipsMore") && !has(&h, "keywordChipsFewer"));
}
