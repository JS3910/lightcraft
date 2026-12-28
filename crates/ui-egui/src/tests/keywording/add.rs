//! The Add keyword field and what it offers.

use serde_json::json;

use super::{SETTLE, T, all_have, ask, count, give, has, keywords_of, lit, none_has, others, rect, sixteen, toast, two_selected, typed, with_places};
use crate::headless::Headless;
use crate::{LightcraftApp, Services};

/// The "Add keyword" box is a shared text field: right-click ▸ Paste fills it, Return gives the
/// keywords to every selected photo, and Esc gives up what was typed.
#[test]
fn the_add_keyword_box_pastes_adds_and_gives_up() {
    let (mut h, ids) = two_selected();
    h.view.clipboard = "travel, sunset".into();
    ask(&mut h, "ui.clickWidget", json!({"id": "field:keyword", "button": "right"}));
    ask(&mut h, "ui.clickWidget", json!({"id": "field:keyword:paste"}));
    ask(&mut h, "ui.key", json!({"key": "Enter"}));
    for id in &ids {
        let k = keywords_of(&h, *id);
        assert!(k.contains(&"travel".to_string()) && k.contains(&"sunset".to_string()), "{k:?}");
    }
    ask(&mut h, "ui.clickWidget", json!({"id": "field:keyword"}));
    ask(&mut h, "ui.text", json!({"text": "harbour"}));
    ask(&mut h, "ui.key", json!({"key": "Escape"}));
    ask(&mut h, "ui.clickWidget", json!({"id": "field:keyword"}));
    ask(&mut h, "ui.key", json!({"key": "Enter"}));
    assert!(ids.iter().all(|id| !keywords_of(&h, *id).contains(&"harbour".to_string())), "Esc gave it up");
}

/// ⌘K (Ctrl+K) is Add Keywords: it shows the Keywords panel, opens Keywording when it is folded
/// shut, and puts the cursor in the Add keyword box, so what is typed next goes to the selection.
#[test]
fn cmd_k_puts_the_cursor_in_the_add_keyword_box() {
    let (mut h, ids) = two_selected();
    ask(&mut h, "ui.clickWidget", json!({"id": "section:keywording"}));
    ask(&mut h, "ui.set", json!({"right": "none"}));
    ask(&mut h, "ui.key", json!({"key": "K", "cmd": true}));
    assert_eq!(h.app.ui.right, crate::state::RightPanel::Keywords, "the Keywords panel");
    assert!(!h.app.ui.section_folded("keywording") && has(&h, "field:keyword"), "Keywording is open");
    assert!(crate::panels::keywords::field_focused(&h.view.ctx), "the box has the cursor");
    ask(&mut h, "ui.text", json!({"text": "harbour"}));
    ask(&mut h, "ui.key", json!({"key": "Enter"}));
    assert!(ids.iter().all(|id| keywords_of(&h, *id).contains(&"harbour".to_string())), "typed and given to both");
    assert!(!crate::panels::keywords::field_focused(&h.view.ctx), "Return gave up the cursor");
    ask(&mut h, "ui.key", json!({"key": "K", "cmd": true}));
    assert_eq!(h.app.ui.right, crate::state::RightPanel::Keywords, "pressed again: the panel stays");
    assert!(crate::panels::keywords::field_focused(&h.view.ctx), "and the cursor is back in the box");
}

/// With no photo, ⌘K shows the Keywords panel and its note; selecting photos afterwards doesn't put the
/// cursor in the Add keyword box.
#[test]
fn cmd_k_without_a_photo_leaves_the_cursor_alone() {
    let (mut h, ids) = two_selected();
    ask(&mut h, "engine.execute", json!({"command": "library.select", "params": {"ids": []}}));
    assert!(h.app.session.active().is_none(), "no active photo");
    ask(&mut h, "ui.set", json!({"right": "none"}));
    ask(&mut h, "ui.key", json!({"key": "K", "cmd": true}));
    assert_eq!(h.app.ui.right, crate::state::RightPanel::Keywords, "the Keywords panel");
    assert!(!has(&h, "field:keyword"), "no box without a photo");
    ask(&mut h, "engine.execute", json!({"command": "library.select", "params": {"ids": ids}}));
    assert!(has(&h, "field:keyword"));
    assert!(!crate::panels::keywords::field_focused(&h.view.ctx), "the box waits for a click");
}

/// An Add Keywords request the box wasn't drawn for in time (the panel couldn't show) expires: a
/// later draw of the box leaves the cursor alone.
#[test]
fn a_stale_add_keywords_request_leaves_the_cursor_alone() {
    let (mut h, _) = two_selected();
    ask(&mut h, "ui.set", json!({"right": "keywords"}));
    assert!(has(&h, "field:keyword"));
    h.app.ui.focus_keywords = Some(h.view.ctx.cumulative_pass_nr().saturating_sub(crate::state::FOCUS_KEYWORDS_PASSES + 1));
    h.step();
    assert_eq!(h.app.ui.focus_keywords, None, "the request is used up");
    assert!(!crate::panels::keywords::field_focused(&h.view.ctx), "the box waits for a click");
}

/// Esc in the Add keyword box gives back what it held before this edit, as every text field does:
/// text left there by an earlier edit stays.
#[test]
fn escape_gives_back_the_text_from_before_the_edit() {
    let (mut h, ids) = two_selected();
    ask(&mut h, "ui.clickWidget", json!({"id": "field:keyword"}));
    ask(&mut h, "ui.text", json!({"text": "harbour"}));
    ask(&mut h, "ui.key", json!({"key": "Tab"}));
    ask(&mut h, "ui.clickWidget", json!({"id": "field:keyword"}));
    ask(&mut h, "ui.key", json!({"key": "End"}));
    ask(&mut h, "ui.text", json!({"text": ", sea"}));
    ask(&mut h, "ui.key", json!({"key": "Escape"}));
    ask(&mut h, "ui.clickWidget", json!({"id": "field:keyword"}));
    ask(&mut h, "ui.key", json!({"key": "Enter"}));
    let k = keywords_of(&h, ids[0]);
    assert!(k.contains(&"harbour".to_string()) && !k.contains(&"sea".to_string()), "{k:?}");
}

// Given a library with Places › Portugal › Lisbon,
// when "lis" is typed in the Add keyword box,
// then the keyword is offered right under the box, and the suggestions further down stay what
// they were (they used to turn into the completions, a long way from the box).
#[test]
fn typing_offers_the_librarys_keywords_under_the_box() {
    let (mut h, _) = with_places();
    let rows = |h: &crate::headless::Headless| h.app.widgets.iter().filter(|(w, _)| w.starts_with("kwSuggest:")).cloned().collect::<Vec<_>>();
    let suggested = rows(&h);
    assert!(has(&h, "kwSuggest:Weddings"));
    typed(&mut h, "lis");
    let (field, offer) = (rect(&h, "field:keyword"), rect(&h, "kwComplete:Places|Portugal|Lisbon"));
    assert!(offer.top() >= field.bottom() && offer.top() - field.bottom() < 12.0, "right under the box: {offer:?} {field:?}");
    assert!(offer.left() >= field.left() - 1.0 && offer.right() <= field.right() + 1.0, "as wide as the box: {offer:?} {field:?}");
    assert!(!has(&h, "kwComplete:Places|Portugal|Porto"), "only what matches");
    assert_eq!(rows(&h), suggested, "the suggestions stay");
    // nothing typed, nothing offered
    ask(&mut h, "ui.key", json!({"key": "Escape"}));
    assert_eq!(count(&h, "kwComplete"), 0);
}

// Given the offers under the box,
// when ↓ then Return are pressed,
// then the highlighted keyword goes to every selected photo (not the letters typed), and the box
// is empty and still has the cursor for the next keyword.
#[test]
fn down_and_return_give_the_offered_keyword() {
    let (mut h, ids) = with_places();
    typed(&mut h, "lis");
    ask(&mut h, "ui.key", json!({"key": "ArrowDown"}));
    assert!(has(&h, "kwCompleteAt:Places|Portugal|Lisbon"), "highlighted");
    ask(&mut h, "ui.key", json!({"key": "Enter"}));
    assert!(all_have(&h, &ids, "Places|Portugal|Lisbon"));
    assert!(none_has(&h, &ids, "lis"), "the letters typed are not a keyword");
    assert_eq!(count(&h, "kwComplete"), 0, "the box is empty again");
    // still in the box: the next keyword is typed straight away
    ask(&mut h, "ui.text", json!({"text": "harbour"}));
    ask(&mut h, "ui.key", json!({"key": "Enter"}));
    assert!(all_have(&h, &ids, "harbour"));
}

// Given the offers under the box, Return alone reads what was typed: a keyword's own name is that
// keyword, wherever it is and whatever its case, and the start of one is a new keyword; ↑ from the
// first offer goes back to that.
#[test]
fn return_alone_gives_the_keyword_typed() {
    let (mut h, ids) = with_places();
    typed(&mut h, "lisbon");
    ask(&mut h, "ui.key", json!({"key": "Enter"}));
    assert!(all_have(&h, &ids, "Places|Portugal|Lisbon") && none_has(&h, &ids, "lisbon"), "{:?}", keywords_of(&h, ids[0]));
    ask(&mut h, "engine.execute", json!({"command": "edit.undo", "params": {}}));
    typed(&mut h, "lis");
    ask(&mut h, "ui.key", json!({"key": "Enter"}));
    assert!(all_have(&h, &ids, "lis") && none_has(&h, &ids, "Places|Portugal|Lisbon"));

    typed(&mut h, "por");
    ask(&mut h, "ui.key", json!({"key": "ArrowDown"}));
    ask(&mut h, "ui.key", json!({"key": "ArrowUp"}));
    assert_eq!(count(&h, "kwCompleteAt:"), 0, "none highlighted");
    ask(&mut h, "ui.key", json!({"key": "Enter"}));
    assert!(all_have(&h, &ids, "por") && none_has(&h, &ids, "Places|Portugal|Porto"));
}

// Given a name the library doesn't have,
// when it is typed,
// then the box says Return will create it (and inside which keyword, with a default parent); a
// keyword the library has is not announced as new.
#[test]
fn a_new_name_is_announced_as_new() {
    let (mut h, _) = with_places();
    typed(&mut h, "Lisbn");
    assert!(has(&h, "kwCompleteCreate"), "a misspelling is a new keyword: say so");
    ask(&mut h, "ui.key", json!({"key": "Escape"}));
    typed(&mut h, "weddings");
    assert!(!has(&h, "kwCompleteCreate"), "the library has Weddings");
    assert!(has(&h, "kwComplete:Weddings"), "one of the two lacks it");
    ask(&mut h, "ui.key", json!({"key": "Escape"}));
    typed(&mut h, "Places|Portugal");
    assert!(!has(&h, "kwCompleteCreate"), "a keyword with keywords inside it is there too");
}

// Given two keywords called Ostia,
// when "ostia" is typed and Return pressed,
// then nothing is given: the list stays open on both, and ↓ and Return give the one picked.
#[test]
fn return_on_a_name_two_keywords_have_leaves_the_list_open() {
    let (mut h, ids) = with_places();
    let next = others(&mut h);
    let two = json!(["Food|Ostia", "Trips|Ostia"]);
    ask(&mut h, "engine.execute", json!({"command": "photo.setMeta", "params": {"ids": [next[1]], "keywords": two}}));
    let undo = h.app.session.undo.len();
    typed(&mut h, "sea, ostia");
    ask(&mut h, "ui.key", json!({"key": "Enter"}));
    assert_eq!(h.app.session.undo.len(), undo, "nothing was given, not even sea");
    assert!(has(&h, "kwComplete:Food|Ostia") && has(&h, "kwComplete:Trips|Ostia") && has(&h, "kwCompleteCreate"));
    assert!(crate::panels::keywords::field_focused(&h.view.ctx), "the box keeps the cursor");
    assert!(toast(&h).contains("ostia"), "and says why: {}", toast(&h));
    ask(&mut h, "ui.key", json!({"key": "ArrowDown"}));
    ask(&mut h, "ui.key", json!({"key": "ArrowDown"}));
    ask(&mut h, "ui.key", json!({"key": "Enter"}));
    assert!(all_have(&h, &ids, "Trips|Ostia") && all_have(&h, &ids, "sea"));
    assert!(none_has(&h, &ids, "Food|Ostia") && none_has(&h, &ids, "ostia"));

    // before the last comma there is no list to pick from: the paths are named, and the text stays
    let undo = h.app.session.undo.len();
    typed(&mut h, "ostia, harbour");
    ask(&mut h, "ui.key", json!({"key": "Enter"}));
    assert!(toast(&h).contains("Food|Ostia") && toast(&h).contains("Trips|Ostia"), "{}", toast(&h));
    assert_eq!(h.app.session.undo.len(), undo);
    assert!(has(&h, "kwCompleteCreate"), "harbour is still typed");
}

// Given a keyword called Lisbon inside another,
// when "lisbon" is typed,
// then the last line offers a new keyword of that name, which a click or ↓ and Return make; for a
// path the library has there is no such line.
#[test]
fn a_new_keyword_can_be_made_beside_one_called_the_same() {
    for click in [true, false] {
        let (mut h, ids) = with_places();
        typed(&mut h, "lisbon");
        assert!(rect(&h, "kwCompleteCreate").top() >= rect(&h, "kwComplete:Places|Portugal|Lisbon").bottom());
        if click {
            ask(&mut h, "ui.clickWidget", json!({"id": "kwCompleteCreate"}));
        } else {
            for _ in 0..5 {
                ask(&mut h, "ui.key", json!({"key": "ArrowDown"}));
            }
            assert_eq!(lit(&h), ["lisbon"], "the last line");
            ask(&mut h, "ui.key", json!({"key": "Enter"}));
        }
        assert!(all_have(&h, &ids, "lisbon") && none_has(&h, &ids, "Places|Portugal|Lisbon"), "{:?}", keywords_of(&h, ids[0]));
        ask(&mut h, "engine.execute", json!({"command": "edit.undo", "params": {}}));
        assert!(none_has(&h, &ids, "lisbon"), "one undo step for both photos");
    }
}

// Given a narrow panel and a default parent with a long name,
// when a name two keywords have is typed,
// then what is painted tells the two apart, and says where the new keyword would go.
#[test]
fn a_narrow_list_says_where_each_keyword_is() {
    // the letters painted in a widget (a line cut by its button lacks the ones cut)
    fn letters(h: &Headless, id: &str) -> String {
        let r = rect(h, id);
        let mut out = String::new();
        for shape in h.view.painted_shapes() {
            if let egui::Shape::Text(text) = shape
                && r.contains(text.pos + text.galley.rect.center().to_vec2())
            {
                out.extend(text.galley.rows.iter().flat_map(|row| &row.glyphs).map(|g| g.chr));
                out.push('\n');
            }
        }
        out
    }
    let (mut h, _) = two_selected();
    let next = others(&mut h);
    let two = ["Travel|Europe|2024 Summer|Rome", "Travel|Europe|2024 Winter|Rome"];
    ask(&mut h, "engine.execute", json!({"command": "photo.setMeta", "params": {"ids": [next[1]], "keywords": two}}));
    ask(&mut h, "engine.execute", json!({"command": "keyword.create", "params": {"name": "Everything new|Inbox of new keywords"}}));
    ask(&mut h, "engine.execute", json!({"command": "keyword.setDefaultParent", "params": {"keyword": "Everything new|Inbox of new keywords"}}));
    ask(&mut h, "ui.set", json!({"rightWidth": 250}));
    typed(&mut h, "rome");
    for (k, tell) in two.iter().zip(["Summer", "Winter"]) {
        let line = letters(&h, &format!("kwComplete:{k}"));
        assert!(line.contains("Rome") && line.contains(tell), "{line:?} for {k}");
    }
    let line = letters(&h, "kwCompleteCreate");
    assert!(line.contains("“rome”") && line.contains("inside") && line.contains("new keywords"), "{line:?}");
}

// Given the offers under the box, a click on one gives that keyword to the selected photos; a
// click on the "create" line gives what was typed. Keywords typed before a comma go along.
#[test]
fn a_click_on_an_offer_gives_it() {
    let (mut h, ids) = with_places();
    typed(&mut h, "sea, lis");
    assert!(has(&h, "kwComplete:Places|Portugal|Lisbon"), "the offers are for what follows the comma");
    ask(&mut h, "ui.clickWidget", json!({"id": "kwComplete:Places|Portugal|Lisbon"}));
    assert!(all_have(&h, &ids, "Places|Portugal|Lisbon") && all_have(&h, &ids, "sea") && none_has(&h, &ids, "lis"));

    typed(&mut h, "harbour");
    ask(&mut h, "ui.clickWidget", json!({"id": "kwCompleteCreate"}));
    assert!(all_have(&h, &ids, "harbour"));
}

// Given more offers than there is room for, ↓ stops at the last and never runs off the list.
#[test]
fn the_highlight_stays_on_the_list() {
    let (mut h, ids) = with_places();
    typed(&mut h, "por");
    for _ in 0..40 {
        ask(&mut h, "ui.key", json!({"key": "ArrowDown"}));
    }
    let lit: Vec<String> = h.app.widgets.iter().filter_map(|(w, _)| w.strip_prefix("kwCompleteAt:").map(str::to_string)).collect();
    assert_eq!(lit.len(), 1, "{lit:?}");
    let offered = count(&h, "kwComplete:");
    assert!(offered >= 2, "Portugal and Porto both match");
    ask(&mut h, "ui.key", json!({"key": "Enter"}));
    assert!(all_have(&h, &ids, &lit[0]), "the last offer, {}, was given", lit[0]);
    assert!(none_has(&h, &ids, "por"));
}

// Given a keyword two photos spell differently (Lisbon, lisbon),
// when it is typed,
// then it is offered once, and a click gives it.
#[test]
fn a_keyword_spelled_two_ways_is_offered_once() {
    let (mut h, ids) = two_selected();
    let next = others(&mut h);
    ask(&mut h, "engine.execute", json!({"command": "photo.setMeta", "params": {"ids": [next[0]], "keywords": ["Lisbon"]}}));
    ask(&mut h, "engine.execute", json!({"command": "photo.setMeta", "params": {"ids": [next[1]], "keywords": ["lisbon"]}}));
    typed(&mut h, "lis");
    let offered: Vec<String> = h.app.widgets.iter().filter(|(w, _)| w.starts_with("kwComplete:")).map(|(w, _)| w.clone()).collect();
    assert_eq!(offered.len(), 1, "{offered:?}");
    ask(&mut h, "ui.clickWidget", json!({"id": offered[0]}));
    assert!(ids.iter().all(|id| keywords_of(&h, *id).iter().any(|k| k.eq_ignore_ascii_case("lisbon"))));
}

// Given a highlighted offer,
// when the library changes under it and the offers come in another order,
// then the highlight is still on that keyword (it used to stay on the line, and Return gave
// whatever keyword had moved there).
#[test]
fn the_highlight_stays_with_its_keyword() {
    let (mut h, ids) = with_places();
    typed(&mut h, "por");
    ask(&mut h, "ui.key", json!({"key": "ArrowDown"}));
    let before = lit(&h);
    assert_eq!(before.len(), 1);
    let next = others(&mut h);
    ask(&mut h, "engine.execute", json!({"command": "photo.setMeta", "params": {"ids": next, "addKeywords": ["Portraits"]}}));
    assert!(has(&h, "kwComplete:Portraits"), "the offers changed");
    assert_eq!(lit(&h), before, "the highlight did not move to another keyword");
    ask(&mut h, "ui.key", json!({"key": "Enter"}));
    assert!(all_have(&h, &ids, &before[0]) && none_has(&h, &ids, "Portraits"));
}

// Given an offer taken with ↓ and Return, Esc afterwards does not bring back the keywords that
// were just added: the box stays empty.
#[test]
fn escape_after_an_offer_keeps_the_box_empty() {
    let (mut h, ids) = with_places();
    typed(&mut h, "sea");
    ask(&mut h, "ui.key", json!({"key": "Tab"}));
    ask(&mut h, "ui.clickWidget", json!({"id": "field:keyword"}));
    ask(&mut h, "ui.key", json!({"key": "End"}));
    ask(&mut h, "ui.text", json!({"text": ", lis"}));
    ask(&mut h, "ui.key", json!({"key": "ArrowDown"}));
    ask(&mut h, "ui.key", json!({"key": "Enter"}));
    assert!(all_have(&h, &ids, "sea") && all_have(&h, &ids, "Places|Portugal|Lisbon"));
    ask(&mut h, "ui.key", json!({"key": "Escape"}));
    ask(&mut h, "ui.clickWidget", json!({"id": "field:keyword"}));
    ask(&mut h, "ui.key", json!({"key": "End"}));
    ask(&mut h, "ui.text", json!({"text": "x"}));
    ask(&mut h, "ui.key", json!({"key": "Enter"}));
    assert!(all_have(&h, &ids, "x") && none_has(&h, &ids, "seax"), "{:?}", keywords_of(&h, ids[0]));
}

// ↓ / ↑ / Return with Shift or Alt held are the text box's own (select to the start of the text):
// they leave the offers alone.
#[test]
fn modified_arrows_are_the_text_boxs() {
    let (mut h, ids) = with_places();
    typed(&mut h, "por");
    ask(&mut h, "ui.key", json!({"key": "ArrowDown", "shift": true}));
    assert!(lit(&h).is_empty(), "Shift+↓ highlights nothing: {:?}", lit(&h));
    ask(&mut h, "ui.key", json!({"key": "ArrowDown"}));
    ask(&mut h, "ui.key", json!({"key": "ArrowDown"}));
    let before = lit(&h);
    ask(&mut h, "ui.key", json!({"key": "ArrowUp", "shift": true}));
    assert_eq!(lit(&h), before);
    let _ = ids;
}

// Given the box scrolled out of the panel with the cursor still in it, its offers are not drawn
// (they used to float over the top bar, where Return still took one).
#[test]
fn offers_go_when_the_box_scrolls_out_of_sight() {
    let (mut h, ids) = with_places();
    give(&mut h, &ids, &sixteen());
    typed(&mut h, "lis");
    assert!(has(&h, "kwComplete:Places|Portugal|Lisbon"));
    let panel = rect(&h, "panel:right_panel");
    ask(&mut h, "ui.move", json!({"x": panel.center().x, "y": panel.center().y}));
    for _ in 0..8 {
        ask(&mut h, "ui.scroll", json!({"dy": -400.0}));
    }
    assert!(rect(&h, "field:keyword").bottom() < panel.top(), "scrolled out: {:?}", rect(&h, "field:keyword"));
    assert_eq!(count(&h, "kwComplete"), 0);
}

// Given an offer taken with ↓ and Return,
// when the panel is switched away at once and comes back much later,
// then the box does not take the cursor unasked: keys typed then are not the box's.
#[test]
fn an_offer_taken_does_not_claim_the_cursor_later() {
    let (mut h, ids) = with_places();
    typed(&mut h, "lis");
    ask(&mut h, "ui.key", json!({"key": "ArrowDown"}));
    // (Return and the switch on consecutive frames, as a script does them)
    let r = h.request("ui.key", json!({"key": "Enter"}), T);
    assert_eq!(r["ok"], true, "{r}");
    ask(&mut h, "ui.set", json!({"right": "info"}));
    assert!(all_have(&h, &ids, "Places|Portugal|Lisbon"));
    ask(&mut h, "ui.set", json!({"right": "keywords"}));
    ask(&mut h, "ui.text", json!({"text": "zz"}));
    ask(&mut h, "ui.key", json!({"key": "Enter"}));
    assert!(none_has(&h, &ids, "zz"), "typed with the cursor nowhere: {:?}", keywords_of(&h, ids[0]));
}

// Given a highlighted offer and the box scrolled out of sight, Return gives nothing: what isn't
// drawn can't be taken, not even on the frame the box leaves.
#[test]
fn an_offer_out_of_sight_is_not_taken() {
    let (mut h, ids) = with_places();
    give(&mut h, &ids, &sixteen());
    typed(&mut h, "lis");
    ask(&mut h, "ui.key", json!({"key": "ArrowDown"}));
    let panel = rect(&h, "panel:right_panel");
    ask(&mut h, "ui.move", json!({"x": panel.center().x, "y": panel.center().y}));
    for _ in 0..8 {
        // the wheel and Return together, frame after frame
        let r = h.request("ui.scroll", json!({"dy": -400.0}), T);
        assert_eq!(r["ok"], true, "{r}");
        if rect(&h, "field:keyword").bottom() < panel.top() {
            let r = h.request("ui.key", json!({"key": "Enter"}), T);
            assert_eq!(r["ok"], true, "{r}");
        }
    }
    h.settle(SETTLE);
    ask(&mut h, "ui.key", json!({"key": "Enter"}));
    assert!(none_has(&h, &ids, "Places|Portugal|Lisbon"), "{:?}", keywords_of(&h, ids[0]));
}

// Given a window too short for the offers under the box, they never cover the box being typed
// in: they go where there is more room and show as many lines as fit there.
#[test]
fn offers_never_cover_the_box() {
    for height in [1000.0, 420.0, 300.0, 230.0, 180.0] {
        let app = LightcraftApp::new(lightcraft_engine::Session::with_demo(), Services { png: None, ..Default::default() });
        let mut h = Headless::new(app, [1400.0, height], 1.0);
        let ids: Vec<u64> = h.app.session.visible_cloned().iter().take(12).map(|p| p.0).collect();
        ask(&mut h, "ui.set", json!({"view": "photoGrid", "right": "keywords"}));
        // nine keywords to offer for "pa", on photos that are not selected
        let many: Vec<String> = (1..=9).map(|i| format!("Parks|park {i}")).collect();
        ask(&mut h, "engine.execute", json!({"command": "photo.setMeta", "params": {"ids": &ids[2..], "keywords": many}}));
        ask(&mut h, "engine.execute", json!({"command": "library.select", "params": {"ids": &ids[..2]}}));
        typed(&mut h, "pa");
        let field = rect(&h, "field:keyword");
        let offers: Vec<egui::Rect> = h.app.widgets.iter().filter(|(w, _)| w.starts_with("kwComplete")).map(|(_, r)| *r).collect();
        assert!(!offers.is_empty(), "{height}: something is offered");
        for r in &offers {
            assert!(!r.intersects(field.shrink(0.5)), "{height}: an offer at {r:?} covers the box at {field:?}");
            assert!(r.top() >= -0.5 && r.bottom() <= height + 0.5, "{height}: an offer at {r:?} is off the window");
        }
        // ↓ still reaches every offer drawn, and the highlighted one is among them
        for _ in 0..12 {
            ask(&mut h, "ui.key", json!({"key": "ArrowDown"}));
            assert_eq!(lit(&h).len(), 1, "{height}");
        }
    }
}

/// The Add keyword box reads `>` and `<` as Enter Keywords does: `animal > dog, cat < animal`
/// gives both photos `animal|dog` and `animal|cat`, and so does an offer taken after them.
#[test]
fn the_add_keyword_box_reads_a_hierarchy_typed_with_greater_or_less_than() {
    let (mut h, ids) = with_places();
    typed(&mut h, "animal > dog, cat < animal");
    ask(&mut h, "ui.key", json!({"key": "Enter"}));
    assert!(all_have(&h, &ids, "animal|dog") && all_have(&h, &ids, "animal|cat"), "{:?}", keywords_of(&h, ids[1]));
    assert!(none_has(&h, &ids, "animal > dog") && none_has(&h, &ids, "cat < animal"));
    typed(&mut h, "bird < animal, lis");
    ask(&mut h, "ui.key", json!({"key": "ArrowDown"}));
    ask(&mut h, "ui.key", json!({"key": "Enter"}));
    assert!(all_have(&h, &ids, "animal|bird") && all_have(&h, &ids, "Places|Portugal|Lisbon"), "{:?}", keywords_of(&h, ids[1]));
}
