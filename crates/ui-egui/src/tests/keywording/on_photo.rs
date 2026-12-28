//! The selection's keywords as chips.

use serde_json::json;

use super::{SETTLE, T, all_have, ask, count, give, has, keywords_of, none_has, on_screen, others, rect, sixteen, toast, two_selected, typed};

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

/// Only the × removes a keyword, from every selected photo; a click on the chip itself doesn't.
#[test]
fn only_the_cross_removes_a_keyword() {
    let (mut h, ids) = two_selected();
    ask(&mut h, "ui.clickWidget", json!({"id": "keywordChip:beach"}));
    assert!(ids.iter().all(|id| keywords_of(&h, *id).contains(&"beach".to_string())), "a click on the chip keeps it");
    ask(&mut h, "ui.clickWidget", json!({"id": "keywordChipRemove:beach"}));
    assert!(ids.iter().all(|id| !keywords_of(&h, *id).contains(&"beach".to_string())), "× took it off both");
}

/// A chip's menu acts on the selection, never on the whole library: give a keyword only some have
/// to all of them, take it off them, show its photos, or edit it (Edit Keyword Tag). Deleting a
/// keyword from every photo of the library is the Keyword List's.
#[test]
fn a_chips_menu_acts_on_the_selection() {
    let (mut h, ids) = two_selected();
    ask(&mut h, "ui.clickWidget", json!({"id": "keywordChip:Weddings", "button": "right"}));
    for item in ["add", "remove", "show", "edit"] {
        assert!(has(&h, &format!("keywordChipMenu:{item}")), "{item}");
    }
    assert!(!has(&h, "keywordChipMenu:delete"), "no library-wide delete");
    ask(&mut h, "ui.clickWidget", json!({"id": "keywordChipMenu:add"}));
    assert!(ids.iter().all(|id| keywords_of(&h, *id).contains(&"Weddings".to_string())), "given to both");
    ask(&mut h, "ui.clickWidget", json!({"id": "keywordChip:Weddings", "button": "right"}));
    assert!(!has(&h, "keywordChipMenu:add"), "both have it now");
    ask(&mut h, "ui.clickWidget", json!({"id": "keywordChipMenu:edit"}));
    assert!(matches!(&h.app.ui.dialog, Some(crate::state::Dialog::KeywordTag { editing: Some(k), .. }) if k == "Weddings"), "{:?}", h.app.ui.dialog);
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
/// its chips show (keywords typed go to it), and the Keyword List ticks what it has.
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
// then eight lines show with "+N more" for the rest, which shows them all; "Show fewer" brings the
// short list back. The Keyword List is nearer the top for it.
#[test]
fn a_long_grouped_list_is_shortened_until_asked_for() {
    let (mut h, ids) = two_selected();
    h.app.ui.settings.keyword_chips = crate::state::KeywordChips::Grouped;
    give(&mut h, &ids, &sixteen());
    assert_eq!(count(&h, "keywordChip:"), 7, "a heading and seven chips");
    assert!(has(&h, "keywordChipsMore") && !has(&h, "keywordChipsFewer"));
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
// then only the chips of its first lines are laid out, with "+N more" for the rest, which shows
// them all; "Show fewer" brings the short list back (issue #4352).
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
    assert!(cross.height() >= 22.0 && cross.width() >= 22.0, "{cross:?}");
    assert_eq!(cross.height(), name.height());
    assert!(cross.left() >= name.right() - 0.5, "beside the name, not over it: {cross:?} {name:?}");
}

// Given a keyword on several selected photos,
// when its × takes it off them,
// then a message names the keyword and how many photos lost it and says how to get it back, and
// Undo does. Taking a keyword off one photo says nothing: the chip going is enough.
#[test]
fn taking_a_keyword_off_several_photos_says_so_and_undo_puts_it_back() {
    let (mut h, ids) = two_selected();
    ask(&mut h, "ui.clickWidget", json!({"id": "keywordChipRemove:Weddings"}));
    assert_eq!(toast(&h), "", "only one of the two had Weddings");
    ask(&mut h, "ui.clickWidget", json!({"id": "keywordChipRemove:beach"}));
    assert!(none_has(&h, &ids, "beach"));
    let said = toast(&h);
    assert!(said.contains("beach") && said.contains('2') && said.contains("Undo"), "{said}");
    ask(&mut h, "engine.execute", json!({"command": "edit.undo", "params": {}}));
    assert!(all_have(&h, &ids, "beach"), "one undo step puts it back on both");

    // the menu's Remove from Selected Photos says the same
    h.app.ui.toast = None;
    ask(&mut h, "ui.clickWidget", json!({"id": "keywordChip:beach", "button": "right"}));
    ask(&mut h, "ui.clickWidget", json!({"id": "keywordChipMenu:remove"}));
    assert!(none_has(&h, &ids, "beach") && toast(&h).contains("beach"), "{}", toast(&h));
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

// Given a long grouped list shown whole after "+N more",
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
