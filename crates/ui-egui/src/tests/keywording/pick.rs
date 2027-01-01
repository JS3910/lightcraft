//! Delete with a keyword picked in All Keywords: it asks about that keyword, until the user turns to a photo.

use serde_json::json;

use super::keys::{deleted, focused, hold, key, photos_are_safe, tab_to};
use super::{SETTLE, ask, has, keywords_of, on_screen, rect, two_selected, typed};
use crate::headless::Headless;
use crate::state::Dialog;
use crate::tests::unnamed_tiles::{people, picture, region, set_regions};

fn run(h: &mut Headless, command: &str, params: serde_json::Value) {
    ask(h, "engine.execute", json!({"command": command, "params": params}));
}

fn click(h: &mut Headless, widget: &str) {
    ask(h, "ui.clickWidget", json!({"id": widget}));
}

/// The keyword the Delete Keyword question is about, while it is open.
fn asked(h: &Headless) -> Option<&str> {
    match &h.app.ui.dialog {
        Some(Dialog::DeleteKeyword { keyword, .. }) => Some(keyword),
        _ => None,
    }
}

fn picked(h: &Headless) -> Option<&str> {
    h.app.ui.keyword_list_selected.as_deref()
}

/// Two photos selected in a window so tall that all of the list is in sight, "Places|Lisbon" in the library with its
/// level open, and no question before a photo is deleted.
fn tall() -> (Headless, Vec<u64>) {
    let (mut h, ids) = two_selected();
    ask(&mut h, "ui.resize", json!({"width": 1400, "height": 2400}));
    run(&mut h, "keyword.create", json!({"name": "Lisbon", "parent": "Places"}));
    click(&mut h, "keywordRowToggle:Places");
    h.app.ui.settings.confirm_delete = false;
    (h, ids)
}

/// [`tall`] with "Places|Lisbon" picked by a click on its name.
fn lisbon_picked() -> (Headless, Vec<u64>) {
    let (mut h, ids) = tall();
    click(&mut h, "keywordRow:Places|Lisbon");
    assert_eq!(picked(&h), Some("Places|Lisbon"));
    (h, ids)
}

/// Delete is the photo's: it deletes the photos `ids` and asks nothing.
fn delete_is_the_photos(h: &mut Headless, ids: &[u64], when: &str) {
    key(h, "Delete");
    assert_eq!(asked(h), None, "{when}");
    assert!(h.step_until(SETTLE, |h| deleted(h, ids)), "{when}: the photos are deleted");
}

// Given a keyword picked by mouse or by keyboard,
// when Delete or Backspace is pressed,
// then the Delete Keyword question opens for it. Cancelled, the keyword stays picked and the next press asks again;
// confirmed, the keyword goes. The photos stay throughout.
#[test]
fn delete_asks_about_the_picked_keyword() {
    for by_keyboard in [false, true] {
        let (mut h, ids) = tall();
        let keyword = if by_keyboard {
            let row = tab_to(&mut h, "keywordRow:");
            key(&mut h, "Enter");
            assert_eq!(focused(&h, "keywordRow:").as_ref(), Some(&row));
            row.trim_start_matches("keywordRow:").to_owned()
        } else {
            click(&mut h, "keywordRow:Places|Lisbon");
            "Places|Lisbon".to_owned()
        };
        for press in ["Delete", "delete"] {
            key(&mut h, press);
            assert_eq!(asked(&h), Some(keyword.as_str()), "{press}, by keyboard: {by_keyboard}");
            ask(&mut h, "ui.dialog.cancel", json!({}));
            assert_eq!(picked(&h), Some(keyword.as_str()));
            assert!(h.app.session.catalog.has_keyword(&keyword) && photos_are_safe(&h, &ids));
        }
        key(&mut h, "Delete");
        ask(&mut h, "ui.dialog.confirm", json!({}));
        assert!(!h.app.session.catalog.has_keyword(&keyword));
        assert!(photos_are_safe(&h, &ids));
    }
}

// Given the focus on a row of the list,
// when its keyword is deleted with Delete and the question's answer, again and again,
// then the focus is on the row that is now in that place, at the end on the last one, and with none left on the filter.
// The next Delete is never the photo's.
#[test]
fn the_focus_goes_on_to_the_next_row_when_its_keyword_is_deleted() {
    let (mut h, ids) = tall();
    let rows = |h: &Headless| {
        let mut rows: Vec<_> = h.app.widgets.iter().filter(|(name, _)| name.starts_with("keywordRow:")).cloned().collect();
        rows.sort_by(|(_, a), (_, b)| a.top().total_cmp(&b.top()));
        rows.into_iter().map(|(name, _)| name).collect::<Vec<_>>()
    };
    tab_to(&mut h, "keywordRow:");
    key(&mut h, "ArrowDown");
    loop {
        let before = rows(&h);
        let row = focused(&h, "keywordRow:").unwrap_or_else(|| panic!("no row has the focus: {:?}", focused(&h, "")));
        let at = before.iter().position(|name| *name == row).unwrap();
        key(&mut h, "Enter");
        key(&mut h, "Delete");
        assert_eq!(asked(&h), row.strip_prefix("keywordRow:"));
        ask(&mut h, "ui.dialog.confirm", json!({}));
        let left = rows(&h);
        assert!(!left.contains(&row));
        key(&mut h, "Delete");
        assert!(photos_are_safe(&h, &ids), "after {row}");
        let Some(last) = left.len().checked_sub(1) else { break };
        assert_eq!(focused(&h, "keywordRow:").as_ref(), Some(&left[at.min(last)]), "after {row}");
    }
    ask(&mut h, "ui.text", json!({"text": "harbour"}));
    assert!(on_screen(&h).contains("harbour") && on_screen(&h).contains("No keywords match"), "{}", on_screen(&h));
}

// Given a row of the list used before and the focus elsewhere since,
// when its keyword is deleted from the sidebar,
// then the focus does not go to the list.
#[test]
fn deleting_from_the_sidebar_leaves_the_focus_out_of_the_list() {
    let (mut h, _) = tall();
    tab_to(&mut h, "keywordRow:");
    let row = focused(&h, "keywordRow:").unwrap();
    click(&mut h, "field:keywordFilter");
    let path = row.trim_start_matches("keywordRow:");
    h.app.ui.dialog = Some(crate::panels::keyword_list::delete_dialog(&h.app, path, false));
    h.settle(SETTLE);
    ask(&mut h, "ui.dialog.confirm", json!({}));
    assert!(!h.app.session.catalog.has_keyword(path));
    assert_eq!(focused(&h, "keywordRow:"), None);
}

// Given a keyword picked by keyboard,
// when Shift+Tab has moved the focus back to another control of the panel,
// then Delete does nothing there: the control with the focus is not the picked row.
#[test]
fn delete_on_another_control_does_not_ask_about_the_picked_keyword() {
    let (mut h, ids) = tall();
    let row = tab_to(&mut h, "keywordRow:");
    key(&mut h, "Enter");
    ask(&mut h, "ui.key", json!({"key": "Tab", "shift": true}));
    assert_eq!(focused(&h, "keywordList:").as_deref(), Some("keywordList:delete"));
    key(&mut h, "Delete");
    assert!(photos_are_safe(&h, &ids));
    assert_eq!(picked(&h), row.strip_prefix("keywordRow:"));
}

// A held Delete asks once and does nothing more, and the key the user gave Delete Photo asks too, be it one that a
// focused control would use itself.
#[test]
fn a_held_key_and_the_users_own_key_ask_about_the_picked_keyword() {
    let (mut h, ids) = lisbon_picked();
    hold(&mut h, egui::Key::Delete, None);
    assert_eq!(asked(&h), Some("Places|Lisbon"));
    ask(&mut h, "ui.dialog.cancel", json!({}));
    for (shortcut, press) in [("Shift+F9", json!({"key": "F9", "shift": true})), ("Shift+Enter", json!({"key": "Enter", "shift": true}))] {
        crate::shortcuts::assign(&mut h.app.ui.settings.keymap, "photo.delete", Some(shortcut)).unwrap();
        ask(&mut h, "ui.key", press);
        assert_eq!(asked(&h), Some("Places|Lisbon"), "{shortcut}");
        ask(&mut h, "ui.dialog.cancel", json!({}));
    }
    assert!(photos_are_safe(&h, &ids));
}

// Given an album, where Delete takes the photo out without asking,
// when a keyword is picked,
// then Delete asks about the keyword and the photo stays in the album; after a click on the photo, which was the
// selected one all along, Delete takes it out again.
#[test]
fn in_an_album_delete_asks_about_the_picked_keyword_too() {
    let (mut h, _) = tall();
    let album = h.app.session.catalog.albums().find(|a| a.name == "Garden").map(|a| a.id).expect("the demo's Garden album");
    run(&mut h, "library.source", json!({"kind": "album", "id": album.0}));
    let photo = h.app.session.visible_cloned()[0];
    run(&mut h, "library.select", json!({"ids": [photo.0]}));
    let in_album = |h: &Headless| h.app.session.catalog.album(album).is_some_and(|a| a.photos.contains(&photo));
    click(&mut h, "keywordRow:Places|Lisbon");
    key(&mut h, "Delete");
    assert_eq!(asked(&h), Some("Places|Lisbon"));
    assert!(in_album(&h));
    ask(&mut h, "ui.dialog.cancel", json!({}));
    click(&mut h, &format!("thumb:{}", photo.0));
    assert_eq!(picked(&h), None);
    key(&mut h, "Delete");
    assert_eq!(asked(&h), None);
    assert!(!in_album(&h) && !deleted(&h, &[photo.0]));
}

// Given a picked keyword,
// when the user steps to a photo, or a command selects photos, also the ones selected already,
// then no keyword is picked any more and Delete is the photo's.
#[test]
fn turning_to_a_photo_ends_the_pick() {
    for by in ["an arrow", "a command", "a command that selects the same", "Select All"] {
        let (mut h, ids) = lisbon_picked();
        let third = h.app.session.visible_cloned()[2].0;
        match by {
            "an arrow" => key(&mut h, "Right"),
            "a command" => run(&mut h, "library.select", json!({"ids": [third]})),
            "Select All" => run(&mut h, "library.selectAll", json!({})),
            _ => run(&mut h, "library.select", json!({"ids": ids})),
        }
        assert_eq!(picked(&h), None, "{by}");
        let selected: Vec<u64> = h.app.session.selected().iter().map(|p| p.0).collect();
        delete_is_the_photos(&mut h, &selected, by);
    }
}

// A click on the photo in the loupe or in Survey ends the pick too, where it selects nothing new.
#[test]
fn a_click_on_a_large_photo_ends_the_pick() {
    for view in ["view.detail", "view.survey"] {
        let (mut h, _) = tall();
        run(&mut h, view, json!({}));
        click(&mut h, "keywordRow:Places|Lisbon");
        assert_eq!(picked(&h), Some("Places|Lisbon"), "{view}");
        let selection = h.app.session.selection.clone();
        let at = h.app.image_rect.expect("the photo is on screen").center();
        ask(&mut h, "ui.click", json!({"x": at.x, "y": at.y}));
        assert_eq!(h.app.session.selection, selection, "{view}");
        assert_eq!(picked(&h), None, "{view}");
    }
}

// Giving the picked keyword to the photos, or taking it off, selects no other photo: it stays picked.
#[test]
fn ticking_keywords_keeps_the_pick() {
    let (mut h, ids) = lisbon_picked();
    click(&mut h, "keywordCheck:Places|Lisbon");
    assert!(ids.iter().all(|id| keywords_of(&h, *id).contains(&"Places|Lisbon".to_owned())));
    key(&mut h, "Delete");
    assert_eq!(asked(&h), Some("Places|Lisbon"));
}

// Given a picked keyword,
// when Backspace and Delete are pressed in a text field,
// then they are the text's.
#[test]
fn a_text_field_keeps_delete_with_a_keyword_picked() {
    let (mut h, ids) = lisbon_picked();
    typed(&mut h, "wavess");
    key(&mut h, "delete"); // (Backspace)
    key(&mut h, "Delete");
    assert!(photos_are_safe(&h, &ids));
    key(&mut h, "Enter");
    assert!(ids.iter().all(|id| keywords_of(&h, *id).contains(&"waves".to_owned())), "{:?}", keywords_of(&h, ids[0]));
    assert!(photos_are_safe(&h, &ids));
}

// Given a picked keyword whose row is not on show,
// when Delete is pressed,
// then it is the photo's: it never acts on a highlight that can't be seen.
#[test]
fn delete_leaves_a_picked_keyword_alone_that_is_not_on_show() {
    for hidden in ["folded list", "folded level", "filtered out", "another panel", "full screen", "Lights Out"] {
        let (mut h, ids) = lisbon_picked();
        match hidden {
            "folded list" => click(&mut h, "section:keywordList"),
            "folded level" => click(&mut h, "keywordRowToggle:Places"),
            "filtered out" => {
                click(&mut h, "field:keywordFilter");
                ask(&mut h, "ui.text", json!({"text": "beach"}));
                key(&mut h, "Enter");
                assert!(has(&h, "keywordRow:beach") && !has(&h, "keywordRow:Places|Lisbon"));
            }
            "another panel" => {
                h.app.ui.right = crate::state::RightPanel::Info;
                h.settle(SETTLE);
            }
            "full screen" => run(&mut h, "view.fullScreenPreview", json!({})),
            _ => run(&mut h, "view.lightsOut", json!({"mode": "off"})),
        }
        assert_eq!(picked(&h), Some("Places|Lisbon"), "{hidden}");
        delete_is_the_photos(&mut h, &ids, hidden);
        assert!(h.app.session.catalog.has_keyword("Places|Lisbon"), "{hidden}");
    }
}

// Given a picked keyword,
// when its row is scrolled out of sight and Delete is pressed,
// then the question opens and the row is scrolled into view behind it. A row in sight stays where it is.
#[test]
fn the_picked_row_is_in_sight_when_delete_asks() {
    let (mut h, ids) = two_selected();
    ask(&mut h, "ui.resize", json!({"width": 1400, "height": 1000}));
    h.app.ui.settings.confirm_delete = false;
    for i in 0..40 {
        run(&mut h, "keyword.create", json!({"name": format!("zz{i:02}")}));
    }
    let row = "keywordRow:zz30";
    crate::tests::keyword_list::scroll_row_to(&mut h, row, 300.0);
    click(&mut h, row);
    let before = rect(&h, row);
    key(&mut h, "Delete");
    assert_eq!((asked(&h), rect(&h, row)), (Some("zz30"), before));
    ask(&mut h, "ui.dialog.cancel", json!({}));
    let panel = rect(&h, "panel:right_panel");
    ask(&mut h, "ui.move", json!({"x": panel.center().x, "y": panel.center().y}));
    ask(&mut h, "ui.scroll", json!({"dx": 0, "dy": 5000}));
    assert!(!has(&h, row), "scrolled out of sight");
    key(&mut h, "Delete");
    assert_eq!(asked(&h), Some("zz30"));
    assert!(has(&h, row) && panel.contains_rect(rect(&h, row)), "{panel:?}");
    assert!(ids.iter().all(|id| !deleted(&h, &[*id])));
}

/// The loupe on the first of two photos, which has one named face in its middle, with "Places|Lisbon" picked, and the
/// place of the face's box.
fn lisbon_picked_beside_a_face() -> (Headless, Vec<u64>, String) {
    let (mut h, ids) = tall();
    let photo = h.app.session.active().unwrap();
    set_regions(&mut h, photo, vec![region(0.4, Some("Ann Lee"))]);
    run(&mut h, "view.detail", json!({}));
    click(&mut h, "keywordRow:Places|Lisbon");
    assert_eq!(picked(&h), Some("Places|Lisbon"));
    (h, ids, format!("face:{}:0", photo.0))
}

fn faces(h: &Headless) -> usize {
    h.app.session.catalog.photo(h.app.session.active().unwrap()).unwrap().meta.regions.len()
}

// A click on a face in the loupe, on its name or on its × is a click on the photo: it ends the pick too, though the
// face's box takes it and the photo itself sees none.
#[test]
fn a_click_on_a_face_in_the_loupe_ends_the_pick() {
    for part in ["box", "regionLabel:0", "regionRemove:0"] {
        let (mut h, _, face) = lisbon_picked_beside_a_face();
        let middle = rect(&h, &format!("canvasHandle:{face}")).center();
        ask(&mut h, "ui.move", json!({"x": middle.x, "y": middle.y}));
        assert_eq!(picked(&h), Some("Places|Lisbon"), "{part}: the pointer alone does nothing");
        let at = if part == "box" { middle } else { rect(&h, part).center() };
        ask(&mut h, "ui.click", json!({"x": at.x, "y": at.y}));
        assert_eq!(picked(&h), None, "{part}");
    }
}

// Given a picked keyword,
// when the keyboard focus goes to a face's box in the loupe,
// then Delete is the box's: it removes the box, and pressed again it does nothing. A keyword picked by mouse after that
// has the key again.
#[test]
fn a_focused_face_box_keeps_its_delete_with_a_keyword_picked() {
    let (mut h, ids, face) = lisbon_picked_beside_a_face();
    h.view.ctx.memory_mut(|m| m.request_focus(crate::canvas_keys::id(&face)));
    h.settle(SETTLE);
    h.step();
    key(&mut h, "Delete");
    assert_eq!((asked(&h), faces(&h)), (None, 0));
    key(&mut h, "Delete");
    assert!(photos_are_safe(&h, &ids));
    click(&mut h, "keywordRow:Places|Lisbon");
    key(&mut h, "Delete");
    assert_eq!(asked(&h), Some("Places|Lisbon"));
}

// Given a picked keyword in the People view,
// when faces are selected there, by a click or with Select All,
// then no keyword is picked any more and Delete is the faces'.
#[test]
fn selecting_faces_in_the_people_view_ends_the_pick() {
    for by in ["a click", "Select All"] {
        let (mut h, photos) = people();
        ask(&mut h, "ui.resize", json!({"width": 1400, "height": 2400}));
        run(&mut h, "keyword.create", json!({"name": "Harbour"}));
        ask(&mut h, "ui.set", json!({"right": "keywords"}));
        click(&mut h, "keywordRow:Harbour");
        assert_eq!(picked(&h), Some("Harbour"), "{by}");
        let faces = if by == "a click" { picture(photos[2], 0) } else { "unnamed:selectAll".to_owned() };
        click(&mut h, &faces);
        assert_eq!(picked(&h), None, "{by}");
        key(&mut h, "Delete");
        assert_eq!(asked(&h), None, "{by}");
        assert!(h.app.session.catalog.photo(photos[2]).unwrap().meta.regions.is_empty(), "{by}: the face is rejected");
    }
}

// In Compare a Ctrl- or Shift-click on a photo of the filmstrip can leave the selection as it was, for the two photos
// shown stay in it. It ends the pick all the same.
#[test]
fn a_filmstrip_click_in_compare_that_changes_no_selection_ends_the_pick() {
    for modifier in ["cmd", "shift"] {
        let (mut h, _) = tall();
        run(&mut h, "view.compare", json!({}));
        click(&mut h, "keywordRow:Places|Lisbon");
        assert_eq!(picked(&h), Some("Places|Lisbon"), "{modifier}");
        let selection = h.app.session.selection.clone();
        let photo = if modifier == "cmd" { *selection.ids.last().unwrap() } else { selection.active.unwrap() };
        ask(&mut h, "ui.clickWidget", json!({"id": format!("film:{}", photo.0), modifier: true}));
        assert_eq!(h.app.session.selection, selection, "{modifier}");
        assert_eq!(picked(&h), None, "{modifier}");
    }
}
