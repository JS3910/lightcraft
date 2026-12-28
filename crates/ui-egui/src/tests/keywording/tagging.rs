//! Tag Photos by Clicking: its box, the bar and the hint in the grid, its key, and what ends it or makes it wait.

use serde_json::json;

use super::boxes::{focused, select, tree};
use super::{SETTLE, ask, count, has, keywords_of, on_screen, rect, toast, two_selected, with_places};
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
    click(&mut h, "keywordView:keywords");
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
    click(&mut h, &photo);
    assert_eq!(keywords_of(&h, ids[1]), ["beach"]);
    assert_eq!(h.app.session.selection.ids.len(), 2);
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
    tab_to(&mut h, "keywordSetCombo");
    key(&mut h, "Escape");
    assert_eq!(h.app.session.tagging(), None);
    assert_eq!(focused(&h).as_deref(), Some("keywordSetCombo"), "the control keeps the focus");
    key(&mut h, "Escape");
    assert_eq!(focused(&h), None);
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
