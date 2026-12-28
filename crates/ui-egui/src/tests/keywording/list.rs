//! What All Keywords shows of the selection's keywords.

use serde_json::json;

use super::keys::{focused, key, tab_to};
use super::{SETTLE, ask, has, on_screen, rect, two_selected};
use crate::headless::Headless;

/// Given a selection with a keyword that is inside others, when All Keywords is shown, then
/// every keyword above it carries a dot in its box (also folded, where the keyword itself is out
/// of sight), and its own box is the one that is ticked. A keyword above it that the selection
/// has itself shows its tick and no dot; a keyword with nothing applied inside shows neither.
#[test]
fn a_keyword_shows_that_one_inside_it_is_applied() {
    let (mut h, ids) = two_selected();
    ask(&mut h, "engine.execute", json!({"command": "photo.setMeta", "params": {"ids": ids, "addKeywords": ["travel|Italy|Rome"]}}));
    h.settle(SETTLE);
    crate::tests::keyword_list::scroll_row_to(&mut h, "keywordRow:travel", 200.0);
    // folded: `travel` is the only row of the three, and says there is something inside
    assert!(has(&h, "keywordRow:travel") && !has(&h, "keywordRow:travel|Italy"), "folded");
    assert!(!crate::tests::keyword_list::listed(&mut h).contains(&"travel|Italy".to_string()), "folded, not out of view");
    assert!(has(&h, "keywordInside:travel"));
    // (the rows are built: no dot means nothing inside, not out of view)
    assert!(has(&h, "keywordRow:beach") && has(&h, "keywordRow:Weddings"));
    assert!(!has(&h, "keywordInside:beach") && !has(&h, "keywordInside:Weddings"), "nothing is inside these");
    // the dot sits in the keyword's own box
    let rect = |h: &Headless, id: &str| h.app.widgets.iter().find(|(w, _)| w == id).map(|(_, r)| *r).unwrap();
    assert!(rect(&h, "keywordCheck:travel").contains_rect(rect(&h, "keywordInside:travel")));
    // opened down to it: each level above has the dot, the keyword itself the tick
    h.app.ui.keyword_list_open.extend(["travel".to_string(), "travel|italy".to_string()]);
    h.settle(SETTLE);
    assert!(has(&h, "keywordInside:travel") && has(&h, "keywordInside:travel|Italy"));
    assert!(has(&h, "keywordRow:travel|Italy|Rome") && !has(&h, "keywordInside:travel|Italy|Rome"));
    // a keyword the selection has itself shows its own state: the tick, or the dash when only some photos have it
    ask(&mut h, "engine.execute", json!({"command": "photo.setMeta", "params": {"ids": ids, "addKeywords": ["travel"]}}));
    ask(&mut h, "engine.execute", json!({"command": "photo.setMeta", "params": {"ids": [ids[0]], "addKeywords": ["travel|Italy"]}}));
    h.settle(SETTLE);
    assert!(!has(&h, "keywordInside:travel") && !has(&h, "keywordInside:travel|Italy"));
    // with nothing selected nothing is applied, inside or not
    ask(&mut h, "engine.execute", json!({"command": "library.select", "params": {"ids": []}}));
    h.settle(SETTLE);
    assert!(has(&h, "keywordRow:travel") && !h.app.widgets.iter().any(|(w, _)| w.starts_with("keywordInside:")));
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
