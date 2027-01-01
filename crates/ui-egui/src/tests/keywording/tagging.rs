//! Tag Photos by Clicking: its box, the bar and the hint in the grid, its key, and what ends it or makes it wait.

use serde_json::json;

use super::boxes::{focused, select, tree};
use super::{SETTLE, ask, count, has, keywords_of, on_screen, others, rect, toast, two_selected, with_places};
use crate::headless::Headless;
use crate::state::{LightsOut, RightPanel, ViewMode};

fn click(h: &mut Headless, id: &str) {
    ask(h, "ui.clickWidget", json!({"id": id}));
}

fn key(h: &mut Headless, key: &str) {
    ask(h, "ui.key", json!({"key": key}));
}

/// Ctrl+Alt+K (⌘⌥K).
fn tagging_key(h: &mut Headless) {
    ask(h, "ui.key", json!({"key": "K", "cmd": true, "alt": true}));
}

fn start(h: &mut Headless, keyword: &str) {
    ask(h, "engine.execute", json!({"command": "tool.keywordPainter", "params": {"keyword": keyword}}));
    assert_eq!(h.app.session.tagging(), Some(keyword));
}

/// Puts `text` in the box's field, in place of what is there.
fn type_in_field(h: &mut Headless, text: &str) {
    click(h, "field:keywordPainter");
    ask(h, "ui.key", json!({"key": "A", "cmd": true}));
    ask(h, "ui.text", json!({"text": text}));
}

/// Presses Esc and keeps it down past the key's repeat delay, for `frames` frames, then lets go.
fn hold_escape(h: &mut Headless, frames: usize) {
    let esc = |pressed| egui::Event::Key { key: egui::Key::Escape, physical_key: None, pressed, repeat: false, modifiers: egui::Modifiers::NONE };
    for _ in 0..frames {
        // (egui marks every press after the first as a repeat)
        h.events.push(esc(true));
        h.step();
    }
    h.events.push(esc(false));
    h.settle(SETTLE);
}

/// Presses Tab until the control `id` has the focus.
fn tab_to(h: &mut Headless, id: &str) {
    for _ in 0..200 {
        key(h, "Tab");
        if focused(h).as_deref() == Some(id) {
            return;
        }
    }
    panic!("Tab does not reach {id}");
}

/// Waits so long that the next click is no second press of a double-click.
fn pause(h: &mut Headless) {
    for _ in 0..30 {
        h.step();
    }
}

fn run(h: &mut Headless, command: &str, params: serde_json::Value) {
    ask(h, "engine.execute", json!({"command": command, "params": params}));
}

fn thumb(id: u64) -> String {
    format!("thumb:{id}")
}

/// Whether the photo `id` has `keyword`.
fn has_keyword(h: &Headless, id: u64, keyword: &str) -> bool {
    keywords_of(h, id).iter().any(|k| k == keyword)
}

/// What a screen reader is told about tagging, in the order it comes.
fn read_out(h: &mut Headless) -> Vec<String> {
    let live = |n: &&egui::accesskit::Node| n.live() == Some(egui::accesskit::Live::Polite);
    tree(h).iter().filter(live).filter_map(|n| n.value()).filter(|said| said.starts_with("Tagging")).map(str::to_owned).collect()
}

/// The painter's keyword field is a shared text field: right-click ▸ Paste fills it, and Return
/// starts tagging as Start does.
#[test]
fn the_field_pastes_and_return_starts() {
    let (mut h, _) = two_selected();
    h.view.clipboard = "Weddings".into();
    ask(&mut h, "ui.clickWidget", json!({"id": "field:keywordPainter", "button": "right"}));
    click(&mut h, "field:keywordPainter:paste");
    key(&mut h, "Enter");
    assert_eq!(h.app.session.tagging(), Some("Weddings"));
}

/// Ctrl+Alt+K with no keyword opens the Keywords panel and the box, folded shut or not, with the cursor in its field, and
/// leaves another box as it was. With a keyword it starts, and pressed again it stops; the field keeps the keyword.
#[test]
fn the_key_starts_and_stops() {
    let (mut h, _) = two_selected();
    ask(&mut h, "ui.set", json!({"right": "none"}));
    for fold in ["keywording", "keywordTagging", "keywordSet"] {
        h.app.ui.toggle_folded(fold);
    }
    tagging_key(&mut h);
    assert_eq!(h.app.ui.right, RightPanel::Keywords);
    assert!(h.app.ui.section_folded("keywordSet"), "another box stays as it was");
    assert_eq!(h.app.session.tagging(), None);
    assert_eq!(focused(&h).as_deref(), Some("field:keywordPainter"));
    ask(&mut h, "ui.text", json!({"text": "Weddings"}));
    click(&mut h, "keywordScope");
    tagging_key(&mut h);
    assert_eq!(h.app.session.tagging(), Some("Weddings"));
    tagging_key(&mut h);
    assert_eq!(h.app.session.tagging(), None);
    assert_eq!(h.app.ui.keyword_painter_text, "Weddings", "the field keeps the keyword");
}

/// The field takes a keyword by its own name, whatever its case, from the field and with the key, and shows its whole
/// path from then on. The command names whole paths.
#[test]
fn the_field_finds_a_keyword_by_its_name() {
    let (mut h, _) = with_places();
    type_in_field(&mut h, "lisbon");
    key(&mut h, "Enter");
    assert_eq!(h.app.session.tagging(), Some("Places|Portugal|Lisbon"));
    assert!(on_screen(&h).contains("“Places › Portugal › Lisbon”"));
    click(&mut h, "button:keywordPaint");
    assert_eq!(h.app.ui.keyword_painter_text, "Places|Portugal|Lisbon");
    h.app.ui.keyword_painter_text = "PORTO".into();
    tagging_key(&mut h);
    assert_eq!(h.app.session.tagging(), Some("Places|Portugal|Porto"));
    start(&mut h, "lisbon");
}

/// The field offers the library's keywords for what is typed. An offer starts tagging with it, also the New keyword row
/// for a name another keyword has, and Start after Stop goes on with that very keyword.
#[test]
fn the_field_offers_the_librarys_keywords() {
    let (mut h, _) = with_places();
    type_in_field(&mut h, "por");
    click(&mut h, "kwComplete:Places|Portugal|Porto");
    assert_eq!(h.app.session.tagging(), Some("Places|Portugal|Porto"));
    click(&mut h, "button:keywordPaint");
    type_in_field(&mut h, "porto");
    click(&mut h, "kwCompleteCreate");
    assert_eq!(h.app.session.tagging(), Some("porto"));
    click(&mut h, "button:keywordPaint");
    click(&mut h, "button:keywordPaint");
    assert_eq!(h.app.session.tagging(), Some("porto"));
}

/// What names no one keyword starts nothing and leaves the cursor in the field: nothing typed, two keywords, and a name
/// several keywords have, which are listed to choose from. A keyword spelled with a comma is one keyword.
#[test]
fn the_field_takes_one_keyword() {
    let (mut h, ids) = with_places();
    ask(&mut h, "engine.execute", json!({"command": "photo.setMeta", "params": {"ids": [ids[0]], "addKeywords": ["Food|Porto", "salt, pepper"]}}));
    for (typed, said) in [("", ""), ("beach, dusk", "One keyword at a time"), ("porto", "Several keywords are called “porto”")] {
        h.app.ui.keyword_painter_text = typed.into();
        h.app.ui.toast = None;
        click(&mut h, "button:keywordPaint");
        assert_eq!(h.app.session.tagging(), None, "{typed:?}");
        assert_eq!(focused(&h).as_deref(), Some("field:keywordPainter"), "{typed:?}");
        assert!(if said.is_empty() { h.app.ui.toast.is_none() } else { toast(&h).contains(said) }, "{typed:?}: {}", toast(&h));
        assert_eq!(count(&h, "kwComplete:") >= 2, typed == "porto", "{typed:?}: the list");
        assert!(!has(&h, "kwCompleteCreate") || typed == "porto", "{typed:?}: no new keyword is offered");
        key(&mut h, "Escape");
    }
    h.app.ui.keyword_painter_text = "Salt, Pepper".into();
    click(&mut h, "button:keywordPaint");
    assert_eq!(h.app.session.tagging(), Some("salt, pepper"));
}

/// The comma of a keyword the new one goes inside doesn't count as a second keyword: the default parent's, or one typed
/// before the new name. A comma in the new name does.
#[test]
fn a_new_keyword_goes_inside_one_with_a_comma() {
    let (mut h, _) = two_selected();
    ask(&mut h, "engine.execute", json!({"command": "keyword.create", "params": {"name": "salt, pepper"}}));
    ask(&mut h, "engine.execute", json!({"command": "keyword.setDefaultParent", "params": {"keyword": "salt, pepper"}}));
    for typed in ["dusk", "Salt, Pepper|dusk"] {
        type_in_field(&mut h, typed);
        assert!(has(&h, "kwCompleteCreate"), "{typed}: offered");
        key(&mut h, "Enter");
        assert_eq!(h.app.session.tagging(), Some("salt, pepper|dusk"), "{typed}: {}", toast(&h));
        click(&mut h, "button:keywordPaint");
    }
    for typed in ["beach, dusk", "salt, pepper|beach, dusk"] {
        type_in_field(&mut h, typed);
        assert!(!has(&h, "kwCompleteCreate"), "{typed}: not offered");
        key(&mut h, "Enter");
        assert_eq!((h.app.session.tagging(), toast(&h).as_str()), (None, "One keyword at a time"), "{typed}");
    }
}

/// A new name that no keyword can have is refused in words for people, without the command's id.
#[test]
fn a_name_that_cannot_be_is_refused_in_plain_words() {
    let (mut h, _) = two_selected();
    type_in_field(&mut h, "dusk*");
    key(&mut h, "Enter");
    assert_eq!(h.app.session.tagging(), None);
    assert!(toast(&h).starts_with("keyword names can't end in “*”"), "{}", toast(&h));
}

/// Spaces around the levels of a path make no other keyword, in the command and on a photo that was given it elsewhere: a
/// click takes off what the photo has.
#[test]
fn spaces_around_levels_make_no_other_keyword() {
    let (mut h, ids) = with_places();
    ask(&mut h, "engine.execute", json!({"command": "tool.keywordPainter", "params": {"keyword": "Places | dusk"}}));
    assert_eq!(h.app.session.tagging(), Some("Places|dusk"));
    let id = lightcraft_catalog::PhotoId(ids[1]);
    let mut meta = h.app.session.catalog.photo(id).unwrap().meta.clone();
    meta.keywords.push("Places | dusk".into());
    h.app.session.commit("setup", lightcraft_catalog::Op::SetMeta { id, meta: Box::new(meta) }).unwrap();
    h.settle(SETTLE);
    let photo = format!("thumb:{}", ids[1]);
    ask(&mut h, "ui.hoverWidget", json!({"id": photo}));
    assert!(on_screen(&h).contains("Remove “dusk”") && !on_screen(&h).contains("(new keyword)"));
    click(&mut h, &photo);
    assert_eq!(keywords_of(&h, ids[1]), ["beach"]);
}

/// A keyword the library lacks is called new, and the first photo clicked makes it. The hint at the pointer says what a
/// click does; a click never changes the selection.
#[test]
fn the_first_photo_makes_a_new_keyword() {
    let (mut h, ids) = two_selected();
    let photo = format!("thumb:{}", ids[1]);
    start(&mut h, "dusk");
    assert!(on_screen(&h).contains("Tagging with “dusk” (new keyword). Click photos to add or remove it."), "{}", on_screen(&h));
    assert!(!h.app.session.catalog.has_keyword("dusk"));
    ask(&mut h, "ui.hoverWidget", json!({"id": photo}));
    assert!(has(&h, "taggingHint") && on_screen(&h).contains("Add “dusk”"));
    click(&mut h, &photo);
    assert!(keywords_of(&h, ids[1]).contains(&"dusk".to_owned()));
    assert!(on_screen(&h).contains("Remove “dusk”") && !on_screen(&h).contains("(new keyword)"));
    pause(&mut h);
    click(&mut h, &photo);
    assert_eq!(keywords_of(&h, ids[1]), ["beach"]);
    assert_eq!(h.app.session.selection.ids.len(), 2);
}

/// While tagging, and only then, the photos with the keyword have a check in the grid, and a screen reader hears of each
/// photo whether it has it.
#[test]
fn photos_with_the_keyword_have_a_check_while_tagging() {
    let (mut h, ids) = with_places();
    let third = others(&mut h)[0];
    let spoken = |h: &mut Headless, said: &str| tree(h).iter().filter(|n| n.label().is_some_and(|l| l.ends_with(said))).count();
    assert_eq!(count(&h, "badge:tagged"), 0);
    start(&mut h, "Weddings");
    let check = |id: u64| format!("badge:tagged:{id}");
    assert!(has(&h, &check(ids[0])) && !has(&h, &check(ids[1])) && !has(&h, &check(third)));
    assert_eq!(spoken(&mut h, ", has “Weddings”"), 1);
    assert!(spoken(&mut h, ", doesn't have “Weddings”") > 1);
    click(&mut h, &thumb(third));
    assert!(has(&h, &check(third)));
    ask(&mut h, "ui.set", json!({"view": "detail"}));
    assert_eq!(count(&h, "badge:tagged") + count(&h, "film:badge:tagged"), 0, "it waits with a photo large");
    ask(&mut h, "ui.set", json!({"view": "squareGrid"}));
    assert!(has(&h, &check(third)));
    click(&mut h, "button:taggingStop");
    assert_eq!(count(&h, "badge:tagged") + spoken(&mut h, "have “Weddings”") + spoken(&mut h, "has “Weddings”"), 0);
}

/// A closed stack only some of whose photos have the keyword has a dash. A click gives the keyword to those that lack it,
/// as one undo step, and takes it off only when all have it. The hint and the message say how many photos that is.
#[test]
fn a_click_on_a_closed_stack_fills_it_up_first() {
    let (mut h, ids) = with_places();
    let third = others(&mut h)[0];
    let stack = [ids[0], ids[1], third];
    run(&mut h, "stack.group", json!({"ids": stack, "top": ids[0]}));
    start(&mut h, "Weddings");
    let having = |h: &Headless| stack.iter().filter(|id| has_keyword(h, **id, "Weddings")).count();
    let (check, dash) = (format!("badge:tagged:{}", ids[0]), format!("badge:taggedSome:{}", ids[0]));
    assert!(has(&h, &dash) && !has(&h, &check));
    assert!(tree(&mut h).iter().any(|n| n.label().is_some_and(|l| l.ends_with(", 1 of 3 have “Weddings”"))));
    ask(&mut h, "ui.hoverWidget", json!({"id": thumb(ids[0])}));
    assert!(on_screen(&h).contains("Add “Weddings” · 2 photos"), "{}", on_screen(&h));
    click(&mut h, &thumb(ids[0]));
    assert_eq!((having(&h), toast(&h).as_str()), (3, "Added Weddings · 2 photos"));
    assert!(has(&h, &check) && !has(&h, &dash));
    assert!(on_screen(&h).contains("Remove “Weddings” · 3 photos"));
    run(&mut h, "edit.undo", json!({}));
    assert_eq!(having(&h), 1, "one undo step");
    run(&mut h, "edit.redo", json!({}));
    pause(&mut h);
    click(&mut h, &thumb(ids[0]));
    assert_eq!((having(&h), toast(&h).as_str()), (0, "Removed Weddings · 3 photos"));
    assert!(!has(&h, &check) && !has(&h, &dash));
}

/// The number of photos stays in the hint whatever the length of the keyword.
#[test]
fn a_long_keyword_leaves_the_number_in_the_hint() {
    let (mut h, ids) = two_selected();
    run(&mut h, "stack.group", json!({"ids": ids, "top": ids[0]}));
    start(&mut h, "harbour ".repeat(40).trim_end());
    ask(&mut h, "ui.hoverWidget", json!({"id": thumb(ids[0])}));
    let hint = h.painted_text().into_iter().find(|l| l.starts_with("Add “harbour")).expect("the hint");
    assert!(hint.ends_with("…” · 2 photos"), "{hint}");
}

/// A double-click tags once and opens nothing, also when its first press takes the photo out of the view and another photo
/// comes in its place. Two clicks apart both count.
#[test]
fn a_double_click_counts_as_one_click() {
    let (mut h, ids) = two_selected();
    let selection = h.app.session.selection.clone();
    start(&mut h, "dusk");
    ask(&mut h, "ui.clickWidget", json!({"id": thumb(ids[1]), "count": 2}));
    assert!(has_keyword(&h, ids[1], "dusk"));
    assert_eq!((h.app.ui.view, &h.app.session.selection), (ViewMode::PhotoGrid, &selection));
    pause(&mut h);
    click(&mut h, &thumb(ids[0]));
    run(&mut h, "library.filter", json!({"keyword": "dusk"}));
    let shown: Vec<u64> = h.app.session.visible_cloned().iter().map(|p| p.0).collect();
    assert_eq!(shown.len(), 2);
    pause(&mut h);
    let at = rect(&h, &thumb(shown[0])).center();
    ask(&mut h, "ui.click", json!({"x": at.x, "y": at.y, "count": 2}));
    assert!(!has_keyword(&h, shown[0], "dusk") && has_keyword(&h, shown[1], "dusk"), "the photo that came in its place keeps it");
    pause(&mut h);
    ask(&mut h, "ui.click", json!({"x": at.x, "y": at.y}));
    assert!(!has_keyword(&h, shown[1], "dusk"), "it was under the pointer");
}

/// Undo and Redo of a click leave tagging and the selection as they are.
#[test]
fn undo_and_redo_of_a_click_keep_tagging_and_the_selection() {
    let (mut h, _) = two_selected();
    let third = others(&mut h)[0];
    let selection = h.app.session.selection.clone();
    start(&mut h, "dusk");
    click(&mut h, &thumb(third));
    for (key, done) in [(json!({"key": "Z", "cmd": true}), false), (json!({"key": "Z", "cmd": true, "shift": true}), true)] {
        ask(&mut h, "ui.key", key);
        assert_eq!(has_keyword(&h, third, "dusk"), done);
        assert_eq!((h.app.session.tagging(), &h.app.session.selection), (Some("dusk"), &selection), "{done}");
    }
}

/// Enter and Space on the photo with the focus tag it, once however long they are held, and the focus stays there.
#[test]
fn enter_and_space_tag_the_focused_photo() {
    let (mut h, ids) = two_selected();
    start(&mut h, "dusk");
    tab_to(&mut h, &thumb(ids[1]));
    for (key, given) in [(egui::Key::Enter, true), (egui::Key::Space, false)] {
        let event = |pressed| egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: egui::Modifiers::NONE };
        for frame in 0..40 {
            h.events.push(event(true));
            h.step();
            assert!(frame < 2 || has_keyword(&h, ids[1], "dusk") == given, "{key:?}, frame {frame}");
        }
        h.events.push(event(false));
        h.settle(SETTLE);
        assert_eq!((h.app.ui.view, focused(&h)), (ViewMode::PhotoGrid, Some(thumb(ids[1]))), "{key:?}");
        let said = tree(&mut h).iter().filter(|n| n.label().is_some_and(|l| l.ends_with(", has “dusk”"))).count();
        assert_eq!(said, usize::from(given), "a screen reader hears it, {key:?}");
    }
}

/// Ctrl- and Shift-clicks select, a drag carries the photos, a right-click opens the photo's menu and the rating keys rate
/// the selection, as without tagging. None of them tags.
#[test]
fn the_other_clicks_and_the_rating_keys_work_as_without_tagging() {
    let (mut h, ids) = two_selected();
    let [third, fourth] = others(&mut h)[..2] else { panic!("four photos") };
    let selected = |h: &Headless| h.app.session.selection.ids.iter().map(|p| p.0).collect::<Vec<_>>();
    start(&mut h, "dusk");
    ask(&mut h, "ui.clickWidget", json!({"id": thumb(third), "cmd": true}));
    assert_eq!(selected(&h).len(), 3);
    select(&mut h, &[ids[0]]);
    ask(&mut h, "ui.clickWidget", json!({"id": thumb(third), "shift": true}));
    assert_eq!(selected(&h).len(), 3, "from the first to the third");
    key(&mut h, "3");
    let rating = |h: &Headless, id: u64| h.app.session.catalog.photo(lightcraft_catalog::PhotoId(id)).unwrap().rating;
    assert_eq!((rating(&h, ids[0]), rating(&h, ids[1]), rating(&h, third)), (3, 3, 3));
    let to = rect(&h, "taggingBar").center();
    ask(&mut h, "ui.dragWidget", json!({"id": thumb(fourth), "toX": to.x, "toY": to.y}));
    assert_eq!(selected(&h), [fourth], "a photo dragged from outside the selection is selected");
    ask(&mut h, "ui.clickWidget", json!({"id": thumb(third), "button": "right"}));
    assert_eq!(selected(&h), [third]);
    let menu = |h: &Headless| craft::ui::runtime::overlay::any_open(&h.view.ctx, craft::ui::runtime::overlay::OpenFilter::Keys);
    assert!(menu(&h) && !has(&h, "taggingHint"));
    key(&mut h, "Escape");
    assert!(!menu(&h) && h.app.session.tagging().is_some());
    assert!(!h.app.session.catalog.has_keyword("dusk"), "no photo was tagged");
}

/// The bar takes the room of the grid's title, in a library view and in a Local folder, whose own controls are gone
/// meanwhile, for Tab and screen readers too.
#[test]
fn the_bar_takes_the_place_of_the_title() {
    for folder in [false, true] {
        for width in [1400, 1000] {
            let (mut h, ids) = two_selected();
            ask(&mut h, "ui.resize", json!({"width": width, "height": 1000}));
            if folder {
                h.app.session.source = lightcraft_engine::LibrarySource::Folder;
                h.app.session.browse = Some(lightcraft_engine::Browse { path: "/pictures/harbour".into(), subfolders: false });
                h.app.ui.filter_bar = true;
                h.settle(SETTLE);
            }
            let title = if folder { "grid:folderHeader" } else { "grid:title" };
            let photo = format!("thumb:{}", ids[0]);
            assert!(has(&h, title));
            // (the demo photos are in no folder: the filter bar under the title says where the grid begins)
            let below = |h: &Headless| rect(h, if folder { "filterbar" } else { &photo });
            let before = below(&h);
            start(&mut h, "Weddings");
            assert_eq!(below(&h), before, "folder {folder}, {width}: the photos stay where they are");
            let bar = rect(&h, "taggingBar");
            assert!(bar.contains_rect(rect(&h, "button:taggingStop")) && bar.bottom() <= before.top(), "{bar:?}");
            assert!(!has(&h, title) && !has(&h, "grid:count") && !has(&h, "check:includeSubfolders"));
            let hidden =
                |n: &egui::accesskit::Node| [n.label(), n.value()].into_iter().flatten().any(|s| s == "Include subfolders" || s == "harbour");
            assert!(!tree(&mut h).iter().any(hidden), "nothing of the title is left for a screen reader");
            click(&mut h, "button:taggingStop");
            assert_eq!(h.app.session.tagging(), None);
            assert!(has(&h, title) && !has(&h, "taggingBar"));
            assert_eq!(below(&h), before);
        }
    }
}

/// With a photo large, in People, on the Map and in full screen tagging waits: no bar, and Esc does what it does there.
/// Back in the grid it is on again. Start and the key go to the grid.
#[test]
fn tagging_waits_outside_the_grid() {
    let (mut h, _) = two_selected();
    start(&mut h, "Weddings");
    for view in ["detail", "people", "map"] {
        ask(&mut h, "ui.set", json!({"view": view}));
        assert!(!has(&h, "taggingBar"), "{view}");
        assert_eq!(h.app.session.tagging(), Some("Weddings"), "{view}: it waits");
        key(&mut h, "Escape");
        assert_eq!(h.app.session.tagging(), Some("Weddings"), "{view}: Esc doesn't end it");
        assert_eq!(h.app.ui.view == ViewMode::PhotoGrid, view == "detail", "{view}: Esc does its usual job");
        ask(&mut h, "ui.set", json!({"view": view}));
        tagging_key(&mut h);
        assert!(h.app.ui.view == ViewMode::PhotoGrid && has(&h, "taggingBar"), "{view}: the key goes on in the grid");
    }
    h.app.run("view.fullScreenPreview", json!({})).unwrap();
    h.settle(SETTLE);
    key(&mut h, "Escape");
    assert!(!h.app.ui.fullscreen && h.app.session.tagging().is_some(), "Esc ends full screen");
    h.app.run("view.fullScreenPreview", json!({})).unwrap();
    h.settle(SETTLE);
    tagging_key(&mut h);
    assert!(!h.app.ui.fullscreen && has(&h, "taggingBar"));
    tagging_key(&mut h);
    ask(&mut h, "ui.set", json!({"view": "detail"}));
    click(&mut h, "button:keywordPaint");
    assert!(h.app.ui.view == ViewMode::PhotoGrid && has(&h, "taggingBar"), "Start goes to the grid");
}

/// A slideshow is outside the grid too: a click gives nothing, and Esc ends the slideshow and leaves tagging on.
#[test]
fn tagging_waits_in_a_slideshow() {
    let (mut h, ids) = two_selected();
    start(&mut h, "dusk");
    let at = rect(&h, &format!("thumb:{}", ids[1])).center();
    let play = json!({"command": "view.slideshow", "params": {"interval": 60, "fadeDuration": 0, "preparePreviews": false}});
    ask(&mut h, "engine.execute", play);
    assert!(h.app.ui.slideshow.is_some() && !has(&h, "taggingBar"));
    ask(&mut h, "ui.click", json!({"x": at.x, "y": at.y}));
    assert!(!h.app.session.catalog.has_keyword("dusk"), "no photo got it");
    assert_eq!(h.app.session.tagging(), Some("dusk"));
    assert!(h.app.ui.slideshow.is_some());
    key(&mut h, "Escape");
    assert!(h.app.ui.slideshow.is_none() && !h.app.ui.fullscreen, "Esc ends the slideshow");
    assert!(h.app.session.tagging().is_some() && has(&h, "taggingBar"), "and tagging goes on");
}

/// In the full-screen preview, the key leaves the preview first: with an empty field the Keywords panel shows, and with
/// a keyword in it the grid.
#[test]
fn the_key_leaves_the_full_screen_preview() {
    let (mut h, _) = two_selected();
    h.app.run("view.fullScreenPreview", json!({})).unwrap();
    tagging_key(&mut h);
    assert!(!h.app.ui.fullscreen && has(&h, "field:keywordPainter"));
    key(&mut h, "Escape");
    h.app.ui.keyword_painter_text = "Weddings".into();
    h.app.run("view.fullScreenPreview", json!({})).unwrap();
    tagging_key(&mut h);
    assert!(!h.app.ui.fullscreen);
    assert_eq!(h.app.session.tagging(), Some("Weddings"));
}

/// The key with an empty field turns off a targeted-adjustment tool as it opens the Keywords panel, as opening the
/// panel any other way does.
#[test]
fn the_key_turns_off_a_targeted_adjustment_tool() {
    let (mut h, _) = two_selected();
    ask(&mut h, "ui.set", json!({"view": "detail", "right": "edit"}));
    h.app.ui.tool = "tat:curve".into();
    tagging_key(&mut h);
    assert_eq!(h.app.ui.right, RightPanel::Keywords);
    assert!(h.app.ui.tool.is_empty(), "the tool is off: {:?}", h.app.ui.tool);
}

/// One Esc ends one thing: an open menu, a text edit and Lights Out go before tagging, tagging goes before the focus on a
/// control.
#[test]
fn one_escape_ends_one_thing() {
    let (mut h, _) = two_selected();
    start(&mut h, "Weddings");
    ask(&mut h, "ui.clickWidget", json!({"id": "keywordChip:beach", "button": "right"}));
    assert!(has(&h, "keywordChipMenu:show"));
    key(&mut h, "Escape");
    for _ in 0..30 {
        h.step();
    }
    assert!(!has(&h, "keywordChipMenu:show") && h.app.session.tagging().is_some(), "the menu");
    click(&mut h, "field:keyword");
    ask(&mut h, "ui.text", json!({"text": "x"}));
    key(&mut h, "Escape");
    assert_eq!((focused(&h), h.app.session.tagging()), (None, Some("Weddings")), "the text edit");
    h.app.ui.lights_out = LightsOut::Dim;
    h.settle(SETTLE);
    assert!(has(&h, "taggingBar"), "Lights Out is still the grid");
    key(&mut h, "Escape");
    assert_eq!((h.app.ui.lights_out, h.app.session.tagging()), (LightsOut::On, Some("Weddings")));
    tab_to(&mut h, "button:keywordSetNew");
    key(&mut h, "Escape");
    assert_eq!(h.app.session.tagging(), None);
    assert_eq!(focused(&h).as_deref(), Some("button:keywordSetNew"), "the control keeps the focus");
    key(&mut h, "Escape");
    assert_eq!(focused(&h), None);
}

/// A drag goes before tagging: Esc gives up the drag alone.
#[test]
fn escape_gives_up_a_drag_before_tagging() {
    let (mut h, _) = two_selected();
    ask(&mut h, "ui.resize", json!({"width": 1400, "height": 2400}));
    start(&mut h, "Weddings");
    let from = rect(&h, "keywordRow:mountains").center();
    let button = |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
    h.events.extend([egui::Event::PointerMoved(from), button(from, true)]);
    h.step();
    let mut at = from;
    for _ in 0..8 {
        at.y += 6.0;
        h.events.push(egui::Event::PointerMoved(at));
        h.step();
    }
    assert_eq!(h.app.ui.dragging_keyword.as_deref(), Some("mountains"));
    hold_escape(&mut h, 40);
    assert_eq!((h.app.ui.dragging_keyword.as_deref(), h.app.session.tagging()), (None, Some("Weddings")));
    h.events.push(button(at, false));
    h.settle(SETTLE);
    key(&mut h, "Escape");
    assert_eq!(h.app.session.tagging(), None);
}

/// However long Esc is held it ends one thing: a menu and not tagging, full screen and not tagging, tagging and not the
/// focus Start then has.
#[test]
fn a_held_escape_ends_one_thing() {
    let (mut h, _) = two_selected();
    start(&mut h, "Weddings");
    ask(&mut h, "ui.clickWidget", json!({"id": "keywordChip:beach", "button": "right"}));
    assert!(has(&h, "keywordChipMenu:show"));
    hold_escape(&mut h, 60);
    assert!(!has(&h, "keywordChipMenu:show") && h.app.session.tagging().is_some(), "the menu");
    h.app.run("view.fullScreenPreview", json!({})).unwrap();
    h.settle(SETTLE);
    hold_escape(&mut h, 60);
    assert!(!h.app.ui.fullscreen && h.app.session.tagging().is_some(), "full screen");
    tab_to(&mut h, "button:keywordPaint");
    hold_escape(&mut h, 60);
    assert_eq!((h.app.session.tagging(), focused(&h).as_deref()), (None, Some("button:keywordPaint")), "tagging");
}

/// With the cursor in a field where nothing was typed, the first Esc leaves the field and does nothing else. The next ends
/// tagging.
#[test]
fn escape_leaves_an_unchanged_field_and_then_ends_tagging() {
    for field in ["field:keyword", "field:keywordFilter"] {
        let (mut h, _) = two_selected();
        click(&mut h, field);
        key(&mut h, "Escape");
        assert_eq!((focused(&h), h.app.session.selection.ids.len()), (None, 2), "{field}, not tagging");
        start(&mut h, "Weddings");
        click(&mut h, field);
        assert_eq!(focused(&h).as_deref(), Some(field));
        key(&mut h, "Escape");
        assert_eq!((focused(&h), h.app.session.tagging()), (None, Some("Weddings")), "{field}");
        key(&mut h, "Escape");
        assert_eq!(h.app.session.tagging(), None, "{field}");
    }
}

/// Another folder, filter, sort order or selection, closing the panel, folding the box and other settings leave tagging
/// on, and it follows a renamed keyword. Deleting the keyword ends it, and so does another library.
#[test]
fn what_ends_tagging_and_what_does_not() {
    let (mut h, ids) = two_selected();
    start(&mut h, "Weddings");
    for (method, params) in [
        ("engine.execute", json!({"command": "library.sort", "params": {"key": "fileName"}})),
        ("engine.execute", json!({"command": "library.filter", "params": {"keyword": "beach"}})),
        ("engine.execute", json!({"command": "library.select", "params": {"ids": [ids[0]]}})),
        ("ui.set", json!({"right": "none"})),
        ("ui.set", json!({"foldedSections": ["keywordTagging"], "right": "keywords"})),
    ] {
        ask(&mut h, method, params.clone());
        assert!(h.app.session.tagging().is_some() && has(&h, "taggingBar"), "{method} {params}");
    }
    ask(&mut h, "engine.execute", json!({"command": "keyword.rename", "params": {"from": "Weddings", "to": "Events|Harbour"}}));
    assert_eq!(h.app.session.tagging(), Some("Events|Harbour"));
    assert!(on_screen(&h).contains("Tagging with “Events › Harbour”"));
    ask(&mut h, "engine.execute", json!({"command": "keyword.delete", "params": {"keyword": "Events|Harbour"}}));
    assert_eq!(h.app.session.tagging(), None);
    assert_eq!(h.app.ui.keyword_painter_text, "Events|Harbour", "the field keeps the text, and followed the rename");

    start(&mut h, "beach");
    let stores = lightcraft_engine::library::LibraryStores {
        dir: "keywords-other-library".into(),
        catalog: Box::new(lightcraft_catalog::MemStore::new()),
        files: Box::new(lightcraft_catalog::MemStore::new()),
        on_disk: false,
    };
    h.app.session.open_library_in(stores, false).unwrap();
    h.settle(SETTLE);
    assert!(h.app.session.tagging().is_none() && !has(&h, "taggingBar"));
}

/// Tagging needs no selected photo. Folded, the box says in its title that tagging is on.
#[test]
fn it_works_without_a_selected_photo_and_shows_in_the_folded_title() {
    let (mut h, ids) = two_selected();
    select(&mut h, &[]);
    type_in_field(&mut h, "dusk");
    click(&mut h, "button:keywordPaint");
    click(&mut h, "section:keywordTagging");
    // (at the panel's least width; a keyword the library lacks is in no other place)
    ask(&mut h, "ui.set", json!({"rightWidth": 250}));
    assert!(on_screen(&h).lines().any(|l| l == "dusk"), "the keyword is in the title");
    let title = |h: &mut Headless| tree(h).iter().find_map(|n| n.label().filter(|l| l.starts_with("Tag Photos by Clicking")).map(str::to_owned));
    assert_eq!(title(&mut h).as_deref(), Some("Tag Photos by Clicking, Tagging with “dusk”"));
    click(&mut h, &format!("thumb:{}", ids[1]));
    assert!(keywords_of(&h, ids[1]).contains(&"dusk".to_owned()));
    assert!(h.app.session.selection.ids.is_empty());
    click(&mut h, "button:taggingStop");
    assert_eq!(title(&mut h).as_deref(), Some("Tag Photos by Clicking"));
}

/// Tagging that ends while the keyboard is in the box or on the bar gives the focus to Start, however it ends. A mouse
/// click on Stop leaves the keys with the photos.
#[test]
fn stop_gives_the_focus_to_start_only_from_the_keyboard() {
    for (at, ends_with) in [("button:keywordPaint", "Enter"), ("button:taggingStop", "Enter"), ("button:keywordPaint", "Escape")] {
        let (mut h, _) = two_selected();
        start(&mut h, "Weddings");
        tab_to(&mut h, at);
        key(&mut h, ends_with);
        assert_eq!(h.app.session.tagging(), None);
        assert_eq!(focused(&h).as_deref(), Some("button:keywordPaint"), "{at}, {ends_with}");
        key(&mut h, "Enter");
        assert_eq!(h.app.session.tagging(), Some("Weddings"), "it is Start");
    }
    for at in ["button:keywordPaint", "button:taggingStop"] {
        let (mut h, _) = two_selected();
        start(&mut h, "Weddings");
        click(&mut h, at);
        for _ in 0..10 {
            h.step();
        }
        assert_eq!((h.app.session.tagging(), focused(&h)), (None, None), "{at}");
    }
}

/// Return held on Stop ends tagging and does not start it again, though the focus goes to Start; held on Start it begins
/// tagging, and opens no photo once the keys are the photos'.
#[test]
fn a_held_return_stops_or_starts_once() {
    let (mut h, _) = two_selected();
    start(&mut h, "Weddings");
    tab_to(&mut h, "button:keywordPaint");
    super::keys::hold(&mut h, egui::Key::Enter, None);
    assert_eq!(h.app.session.tagging(), None);
    assert_eq!(focused(&h).as_deref(), Some("button:keywordPaint"), "Start has the focus");
    super::keys::hold(&mut h, egui::Key::Enter, None);
    assert_eq!(h.app.session.tagging(), Some("Weddings"));
    assert!(h.app.ui.view.is_grid() && has(&h, "taggingBar"));
}

/// A screen reader finds the field and Start by name while tagging is off. While it is on it finds the bar's whole
/// sentence and both Stops, which start with the word they show and say what they stop.
#[test]
fn a_screen_reader_finds_the_box_and_the_bar() {
    use egui::accesskit::Role;
    let (mut h, _) = two_selected();
    let named = |h: &mut Headless, role: Role, name: &str| tree(h).iter().filter(|n| n.role() == role && n.label() == Some(name)).count();
    assert_eq!(named(&mut h, Role::Button, "Start"), 1);
    assert_eq!(named(&mut h, Role::TextInput, "Keyword"), 1);
    start(&mut h, "dusk");
    let bar = "Tagging with “dusk” (new keyword). Click photos to add or remove it.";
    let said = |n: &egui::accesskit::Node| n.live().is_none() && [n.label(), n.value()].contains(&Some(bar));
    assert_eq!(tree(&mut h).iter().filter(|n| said(n)).count(), 1);
    assert_eq!(named(&mut h, Role::Button, "Stop tagging photos"), 2);
    assert_eq!(named(&mut h, Role::Button, "Start") + named(&mut h, Role::TextInput, "Keyword"), 0);
}

/// Starting and stopping are read out, each time, and no message shows.
#[test]
fn starting_and_stopping_are_read_out() {
    let (mut h, _) = two_selected();
    h.app.ui.toast = None;
    assert!(read_out(&mut h).is_empty());
    for _ in 0..2 {
        start(&mut h, "Weddings");
        assert_eq!(read_out(&mut h), ["Tagging with “Weddings”. Click photos to add or remove it."]);
        key(&mut h, "Escape");
        assert_eq!(read_out(&mut h), ["Tagging stopped"]);
        assert!(h.app.ui.toast.is_none(), "{}", toast(&h));
    }
}
