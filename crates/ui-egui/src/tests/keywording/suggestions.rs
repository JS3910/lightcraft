//! The suggestions.

use egui::accesskit::{Node, Toggled};
use lightcraft_catalog::{Op, Photo, PhotoId, Source};
use serde_json::json;

use super::boxes::tree;
use super::{SETTLE, all_have, ask, has, keywords_of, on_screen, rect, two_selected};
use crate::headless::Headless;
use crate::{LightcraftApp, Services};

/// The Keywords panel over a library with a photo for each list of keywords, the first `selected` of them selected and
/// nothing added recently. The window is so tall that every row is in sight.
fn library(photos: &[&[&str]], selected: usize) -> (Headless, Vec<u64>) {
    library_in(lightcraft_engine::Session::new(), photos, selected)
}

/// [`library`] in `session`'s library, which has no photos yet.
fn library_in(mut session: lightcraft_engine::Session, photos: &[&[&str]], selected: usize) -> (Headless, Vec<u64>) {
    let ids = add_photos(&mut session, photos);
    let mut h = Headless::new(LightcraftApp::new(session, Services { png: None, ..Default::default() }), [1400.0, 1600.0], 1.0);
    ask(&mut h, "ui.set", json!({"view": "photoGrid", "right": "keywords"}));
    select(&mut h, &ids[..selected]);
    (h, ids)
}

/// Adds a photo for each list of keywords to a library without photos.
fn add_photos(session: &mut lightcraft_engine::Session, photos: &[&[&str]]) -> Vec<u64> {
    let ids: Vec<u64> = (1..).take(photos.len()).collect();
    for (id, keywords) in ids.iter().zip(photos) {
        let mut photo = Photo::new(PhotoId(*id), Source::Demo { scene: 0 }, &format!("p{id}.jpg"), "JPEG", 64, 48, "2026-01-01T00:00:00");
        photo.meta.keywords = keywords.iter().map(|k| k.to_string()).collect();
        session.commit("fixture", Op::AddPhoto { photo: Box::new(photo) }).unwrap();
    }
    ids
}

/// Opens an empty library that keeps its photos in `catalog`.
fn open_library(session: &mut lightcraft_engine::Session, catalog: Box<dyn lightcraft_catalog::Store>) {
    let files = Box::new(lightcraft_catalog::MemStore::new());
    let stores = lightcraft_engine::library::LibraryStores { dir: "suggestions".into(), catalog, files, on_disk: false };
    session.open_library_in(stores, false).unwrap();
}

fn execute(h: &mut Headless, command: &str, params: serde_json::Value) {
    ask(h, "engine.execute", json!({"command": command, "params": params}));
}

fn select(h: &mut Headless, ids: &[u64]) {
    execute(h, "library.select", json!({"ids": ids}));
}

fn click(h: &mut Headless, id: &str) {
    ask(h, "ui.clickWidget", json!({"id": id}));
}

/// Makes `keywords` the ones added last, the newest first.
fn added_last(h: &mut Headless, keywords: &[&str]) {
    h.app.session.recent_keywords = keywords.iter().map(|k| k.to_string()).collect();
    h.settle(SETTLE);
}

/// The keywords of the box's rows from top to bottom, those under Recently added first.
fn rows(h: &Headless) -> Vec<String> {
    let mut rows: Vec<(f32, String)> =
        h.app.widgets.iter().filter_map(|(w, r)| w.strip_prefix("kwSuggest:").map(|k| (r.top(), k.to_owned()))).collect();
    rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    rows.into_iter().map(|(_, k)| k).collect()
}

/// The texts painted on the row of `keyword`, from left to right, and where.
fn painted(h: &Headless, keyword: &str) -> Vec<(String, egui::Rect)> {
    let row = rect(h, &format!("kwSuggest:{keyword}"));
    let mut texts: Vec<(String, egui::Rect)> = h
        .view
        .painted_shapes()
        .iter()
        .filter_map(|s| match s {
            egui::Shape::Text(t) => Some((t.galley.job.text.clone(), t.galley.rect.translate(t.pos.to_vec2()))),
            _ => None,
        })
        .filter(|(text, r)| !text.is_empty() && row.contains(r.center()))
        .collect();
    texts.sort_by(|a, b| a.1.left().total_cmp(&b.1.left()));
    texts
}

/// The row a screen reader calls `name`.
fn heard<'a>(tree: &'a [Node], name: &str) -> &'a Node {
    tree.iter().find(|n| n.label() == Some(name) && n.toggled().is_some()).unwrap_or_else(|| panic!("no row {name}"))
}

/// Suggestions follow the selection: a keyword only some selected photos have is suggested, to give it to all of them; one
/// every selected photo has isn't. A click gives it to every one, as one undo step.
#[test]
fn a_click_gives_the_keyword_to_every_selected_photo() {
    let (mut h, ids) = library(&[&["waves", "Harbour"], &["waves"], &["dusk"]], 2);
    assert_eq!(rows(&h), ["Harbour", "dusk"]);
    click(&mut h, "kwSuggest:Harbour");
    assert!(all_have(&h, &ids[..2], "Harbour") && !all_have(&h, &ids[2..], "Harbour"));
    execute(&mut h, "edit.undo", json!({}));
    assert_eq!((keywords_of(&h, ids[0]), keywords_of(&h, ids[1])), (vec!["waves".to_owned(), "Harbour".to_owned()], vec!["waves".to_owned()]));
}

/// A row says whether the photos have its keyword: all of them, "1 of 2", or none. A screen reader hears the same, the
/// keyword's own name first, and the number key a keyword under Recently added answers to.
#[test]
fn a_row_says_how_many_photos_have_its_keyword() {
    let (mut h, _) = library(&[&["waves", "Places|Italy|Rome"], &["waves"], &["dusk"]], 2);
    added_last(&mut h, &["waves", "Places|Italy|Rome", "Harbour"]);
    let says = |h: &Headless, k: &str, text: &str| painted(h, k).iter().any(|(t, _)| t.contains(text));
    assert!(says(&h, "Places|Italy|Rome", "1 of 2"));
    assert!(!says(&h, "waves", " of ") && !says(&h, "Harbour", " of "));
    let tree = tree(&mut h);
    let state = |name: &str| heard(&tree, name).toggled();
    assert_eq!(state("waves"), Some(Toggled::True));
    assert_eq!(state("Rome, in Places, Italy"), Some(Toggled::Mixed));
    assert_eq!(state("Harbour"), Some(Toggled::False));
    assert_eq!(state("dusk"), Some(Toggled::False), "a suggestion too");
    assert!(heard(&tree, "Harbour").keyboard_shortcut().is_some_and(|k| k.contains('3')));
    assert_eq!(heard(&tree, "dusk").keyboard_shortcut(), None);
}

/// Given more than six suggestions, six show and a button says how many more there are. Pressed, it shows them all, for
/// other photos and in the next session too, until Show Fewer. With six there is no button.
#[test]
fn six_suggestions_show_until_show_more() {
    let ten = ["k01", "k02", "k03", "k04", "k05", "k06", "k07", "k08", "k09", "k10"];
    let (mut h, ids) = library(&[&["waves"], &["dusk"], &ten], 1);
    assert_eq!(rows(&h).len(), 6);
    // (ten and "dusk")
    assert!(on_screen(&h).contains("Show 5 More"));
    click(&mut h, "kwSuggestMore");
    assert_eq!(rows(&h).len(), 11);
    assert!(on_screen(&h).contains("Show Fewer") && !has(&h, "kwSuggestMore"));
    select(&mut h, &ids[1..2]);
    assert_eq!(rows(&h).len(), 11, "it stays open");
    let kept: crate::UiState = serde_json::from_str(&serde_json::to_string(&h.app.ui).unwrap()).unwrap();
    assert!(kept.sanitized().keyword_suggestions_all, "also after a restart");
    click(&mut h, "kwSuggestFewer");
    assert_eq!(rows(&h).len(), 6);
    let (h, _) = library(&[&["waves"], &ten[..6]], 1);
    assert_eq!(rows(&h).len(), 6);
    assert!(!has(&h, "kwSuggestMore") && !has(&h, "kwSuggestFewer"));
}

/// The keywords of the chosen set, or without one those under Recently added, are not suggested again, and the list is as
/// long without them.
#[test]
fn what_the_number_keys_offer_is_not_suggested_and_the_list_fills_up() {
    let many: Vec<String> = (1..=20).map(|i| format!("k{i:02}")).collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    let (mut h, _) = library(&[&["waves"], &many], 1);
    click(&mut h, "kwSuggestMore");
    let before = rows(&h);
    assert!(before.contains(&"k01".to_owned()) && !has(&h, "kwRecent:1"));
    execute(&mut h, "keyword.saveSet", json!({"name": "Coast", "keywords": ["K01", "k02"]}));
    let beside_set = rows(&h);
    assert!(!beside_set.contains(&"k01".to_owned()) && !beside_set.contains(&"k02".to_owned()));
    assert_eq!(beside_set.len(), before.len());
    execute(&mut h, "keyword.useSet", json!({"name": "Recent Keywords"}));
    added_last(&mut h, &["k03"]);
    let with_recent = rows(&h);
    assert_eq!(with_recent.iter().filter(|k| *k == "k03").count(), 1, "once, under Recently added");
    assert_eq!(with_recent.first().map(String::as_str), Some("k03"));
    assert_eq!(with_recent.len(), before.len() + 1);
}

/// While no set is chosen, each row of Recently added names a number key, and that key acts on its keyword, also on one the
/// photo has. Neither the key nor a click on the row moves a row.
#[test]
fn a_number_key_acts_on_the_keyword_its_row_shows() {
    let recent = ["dusk", "Places|Italy|Rome", "waves"];
    let has_it = |h: &Headless, id: u64, k: &str| keywords_of(h, id).iter().any(|x| x == k);
    for by_key in [true, false] {
        let (mut h, ids) = library(&[&["waves"], &["Harbour"]], 1);
        added_last(&mut h, &recent);
        let before = rows(&h);
        for _ in 0..2 {
            for (i, keyword) in recent.iter().enumerate() {
                let n = i + 1;
                assert_eq!(rect(&h, &format!("kwRecent:{n}")), rect(&h, &format!("kwSuggest:{keyword}")));
                let key = crate::shortcuts::keyword_set_key(n, h.view.ctx.os() == egui::os::OperatingSystem::Mac);
                assert!(painted(&h, keyword).iter().any(|(t, _)| t.ends_with(&key)), "{keyword} shows {key}");
                let had = has_it(&h, ids[0], keyword);
                if by_key {
                    ask(&mut h, "ui.key", json!({"key": n.to_string(), "alt": true}));
                } else {
                    click(&mut h, &format!("kwSuggest:{keyword}"));
                }
                assert_eq!(has_it(&h, ids[0], keyword), !had, "{keyword}, by key: {by_key}");
                assert_eq!(rows(&h), before, "after {keyword}, by key: {by_key}");
            }
        }
    }
}

/// Two photos selected, the first with "waves" and Sunset, beside one with six more keywords; "dusk" was added last.
fn sunset_on_one_of_two() -> (Headless, Vec<u64>) {
    let (mut h, ids) = library(&[&["waves", "Sunset"], &["waves"], &["waves", "Harbour", "Rome", "Fog", "Snow"]], 2);
    added_last(&mut h, &["dusk"]);
    (h, ids)
}

/// The rows, and the keyword of each, stay where they are while they are clicked, through Undo and Redo, while the box is
/// folded or another panel is shown, and when the same photos are selected in another order. A clicked row has a check, also
/// for a screen reader, and the number keys keep to their rows.
#[test]
fn the_rows_hold_still_while_they_are_clicked() {
    let (mut h, ids) = sunset_on_one_of_two();
    let before = rows(&h);
    let acts: [(&str, fn(&mut Headless, &[u64])); 9] = [
        ("a suggestion", |h, _| click(h, "kwSuggest:Harbour")),
        ("another", |h, _| click(h, "kwSuggest:Rome")),
        ("a second click", |h, _| click(h, "kwSuggest:Rome")),
        ("a keyword added last", |h, _| click(h, "kwRecent:1")),
        ("Undo", |h, _| execute(h, "edit.undo", json!({}))),
        ("Redo", |h, _| execute(h, "edit.redo", json!({}))),
        ("a fold", |h, _| {
            click(h, "section:keywordSuggestions");
            click(h, "section:keywordSuggestions");
        }),
        ("another panel", |h, _| {
            ask(h, "ui.set", json!({"view": "photoGrid", "right": "info"}));
            assert!(!has(h, "kwSuggest:Harbour"));
            ask(h, "ui.set", json!({"view": "photoGrid", "right": "keywords"}));
        }),
        ("another order", |h, ids| select(h, &[ids[1], ids[0]])),
    ];
    for (what, act) in acts {
        act(&mut h, &ids);
        assert_eq!(rows(&h), before, "after {what}");
        assert_eq!(rect(&h, "kwRecent:1"), rect(&h, "kwSuggest:dusk"), "after {what}");
    }
    let tree = tree(&mut h);
    assert_eq!(heard(&tree, "Harbour").toggled(), Some(Toggled::True));
    assert_eq!(heard(&tree, "Rome").toggled(), Some(Toggled::False));
}

/// After a click on Harbour, its row goes and it stands under Recently added, first unless another keyword was added since, as soon as other photos are
/// selected, a keyword is taken off elsewhere, or a keyword set was chosen and edited.
#[test]
fn the_rows_renew_for_what_happens_outside_the_box() {
    let acts: [(&str, &str, fn(&mut Headless, &[u64])); 5] = [
        ("one photo less", "Harbour", |h, ids| select(h, &ids[..1])),
        ("a typed keyword", "Quay", |h, _| {
            super::typed(h, "Quay");
            ask(h, "ui.key", json!({"key": "Enter"}));
        }),
        ("a × above", "Harbour", |h, _| {
            click(h, "keywordChipRemove:waves");
            assert!(has(h, "kwSuggest:waves"), "no photo has it now, so it is suggested");
        }),
        ("a tick below", "Fog", |h, _| click(h, "keywordCheck:Fog")),
        ("a keyword set", "Harbour", |h, _| {
            execute(h, "keyword.saveSet", json!({"name": "Coast", "keywords": ["Rome"]}));
            assert!(!has(h, "kwSuggest:Rome") && has(h, "kwSuggest:Snow"));
            execute(h, "keyword.saveSet", json!({"name": "Coast", "keywords": ["Snow"], "replace": "Coast"}));
            assert!(has(h, "kwSuggest:Rome") && !has(h, "kwSuggest:Snow"), "the edited set");
            execute(h, "keyword.useSet", json!({"name": "Recent Keywords"}));
        }),
    ];
    for (what, first, act) in acts {
        let (mut h, ids) = sunset_on_one_of_two();
        click(&mut h, "kwSuggest:Harbour");
        assert_eq!(rect(&h, "kwRecent:1"), rect(&h, "kwSuggest:dusk"));
        act(&mut h, &ids);
        assert_eq!(rect(&h, "kwRecent:1"), rect(&h, &format!("kwSuggest:{first}")), "after {what}");
        assert_eq!(rows(&h).iter().filter(|k| *k == "Harbour").count(), 1, "after {what}");
    }
}

/// An empty list is not held: what Undo brings back shows at once.
#[test]
fn an_empty_list_is_not_held() {
    let (mut h, ids) = library(&[&[], &["Harbour"], &["Harbour"]], 1);
    execute(&mut h, "photo.setMeta", json!({"ids": ids[1..], "removeKeywords": ["Harbour"]}));
    assert!(rows(&h).is_empty());
    execute(&mut h, "edit.undo", json!({}));
    assert_eq!(rows(&h), ["Harbour"]);
}

/// Given Sunset on one of two photos, the first click gives it to both and the second takes it off the one that got it
/// alone, also after Undo and Redo between them, for a suggestion and for a keyword added last.
#[test]
fn a_second_click_takes_the_keyword_off_the_photos_that_got_it() {
    for added_before in [false, true] {
        for undone in [false, true] {
            let (mut h, ids) = sunset_on_one_of_two();
            if added_before {
                added_last(&mut h, &["Sunset"]);
            }
            assert_eq!(has(&h, "kwRecent:1") && rect(&h, "kwRecent:1") == rect(&h, "kwSuggest:Sunset"), added_before);
            click(&mut h, "kwSuggest:Sunset");
            assert!(all_have(&h, &ids[..2], "Sunset"));
            if undone {
                execute(&mut h, "edit.undo", json!({}));
                assert!(!all_have(&h, &ids[..2], "Sunset"));
                execute(&mut h, "edit.redo", json!({}));
            }
            click(&mut h, "kwSuggest:Sunset");
            assert!(all_have(&h, &ids[..1], "Sunset"), "it had Sunset before");
            assert!(!all_have(&h, &ids[1..2], "Sunset"), "it got Sunset from the click");
        }
    }
}

/// Given Sunset came onto all the photos another way, also after a click on its row, a click takes it off all of them.
#[test]
fn a_click_takes_off_all_photos_what_they_got_another_way() {
    for clicked_before in [false, true] {
        let (mut h, ids) = sunset_on_one_of_two();
        if clicked_before {
            click(&mut h, "kwSuggest:Sunset");
            execute(&mut h, "photo.setMeta", json!({"removeKeywords": ["Sunset"]}));
        }
        execute(&mut h, "photo.setMeta", json!({"addKeywords": ["Sunset"]}));
        assert!(all_have(&h, &ids[..2], "Sunset"));
        click(&mut h, "kwSuggest:Sunset");
        assert!(super::none_has(&h, &ids[..2], "Sunset"), "clicked before: {clicked_before}");
    }
}

/// Given Sunset on two photos, taken off one of them and given back with a click: when Undo goes back past both, the photos
/// have it from before the click, and a click takes it off both.
#[test]
fn a_click_takes_off_all_photos_what_undo_brought_back_from_before_the_click() {
    let (mut h, ids) = library(&[&["waves", "Sunset"], &["waves", "Sunset"], &["Harbour"]], 2);
    execute(&mut h, "photo.setMeta", json!({"ids": ids[1..2], "removeKeywords": ["Sunset"]}));
    click(&mut h, "kwSuggest:Sunset");
    assert!(all_have(&h, &ids[..2], "Sunset"));
    execute(&mut h, "edit.undo", json!({}));
    assert!(!all_have(&h, &ids[..2], "Sunset"));
    execute(&mut h, "edit.undo", json!({}));
    assert!(all_have(&h, &ids[..2], "Sunset"));
    click(&mut h, "kwSuggest:Sunset");
    assert!(super::none_has(&h, &ids[..2], "Sunset"));
}

/// Given Sunset on one of two photos and its row clicked three times: when Undo goes back to after the first click, the next
/// one still takes it off the photo that got it alone.
#[test]
fn undo_to_an_earlier_click_leaves_that_click_to_be_taken_back() {
    let (mut h, ids) = sunset_on_one_of_two();
    for _ in 0..3 {
        click(&mut h, "kwSuggest:Sunset");
    }
    for _ in 0..2 {
        execute(&mut h, "edit.undo", json!({}));
    }
    assert!(all_have(&h, &ids[..2], "Sunset"));
    click(&mut h, "kwSuggest:Sunset");
    assert!(all_have(&h, &ids[..1], "Sunset") && !all_have(&h, &ids[1..2], "Sunset"));
}

/// A click whose change could not be written to disk has changed the photos all the same: a second click takes the keyword
/// off the photo that got it alone.
#[test]
fn a_second_click_takes_back_a_click_that_could_not_be_saved() {
    let store = crate::tests::unsaved::Flaky::default();
    let mut session = lightcraft_engine::Session::new();
    open_library(&mut session, Box::new(store.clone()));
    let (mut h, ids) = library_in(session, &[&["waves", "Sunset"], &["waves"]], 2);
    store.fail.store(true, std::sync::atomic::Ordering::SeqCst);
    h.request("ui.clickWidget", json!({"id": "kwSuggest:Sunset"}), super::T);
    assert!(h.app.session.unsaved().is_some() && all_have(&h, &ids, "Sunset"));
    store.fail.store(false, std::sync::atomic::Ordering::SeqCst);
    h.settle(SETTLE);
    click(&mut h, "kwSuggest:Sunset");
    assert!(all_have(&h, &ids[..1], "Sunset") && !all_have(&h, &ids[1..], "Sunset"));
}

/// Another library gets rows of its own, also when its rows were renewed as often as those of the one before and its photos
/// have the same ids.
#[test]
fn another_library_does_not_get_the_rows_of_the_one_before() {
    let (mut h, ids) = library(&[&["waves"], &["waves"], &["waves", "Harbour"]], 1);
    for _ in 0..3 {
        select(&mut h, &ids[1..2]);
        select(&mut h, &ids[..1]);
    }
    assert_eq!(rows(&h), ["Harbour"]);
    let session = &mut h.app.session;
    let before = session.keyword_renewals();
    open_library(session, Box::new(lightcraft_catalog::MemStore::new()));
    assert_eq!(add_photos(session, &[&["waves"], &["waves"], &["waves", "Fog"]]), ids);
    while session.keyword_renewals() + 1 < before {
        let other = ids[1 + (session.keyword_renewals() % 2) as usize];
        session.execute("library.select", &json!({"ids": [other]})).unwrap();
    }
    session.execute("library.select", &json!({"ids": ids[..1]})).unwrap();
    assert_eq!(session.keyword_renewals(), before);
    h.settle(SETTLE);
    assert_eq!(rows(&h), ["Fog"]);
}

/// Given a view of the photos with "waves", a click that takes "waves" off shows the next photo with rows of its own. That
/// photo keeps its keywords, also when the button was pressed on a row of the photo before and is let go over one of its own.
#[test]
fn a_press_on_a_row_does_nothing_to_the_next_photo() {
    let (mut h, ids) = library(&[&["waves"], &["waves", "Harbour"], &["waves", "Rome"]], 1);
    added_last(&mut h, &["waves", "dusk"]);
    execute(&mut h, "library.filter", json!({"keyword": "waves"}));
    select(&mut h, &ids[..1]);
    click(&mut h, "kwSuggest:waves");
    assert!(keywords_of(&h, ids[0]).is_empty());
    let selected = |h: &Headless| h.app.session.selected().iter().map(|p| p.0).collect::<Vec<_>>();
    let next = selected(&h);
    assert!(next.len() == 1 && next[0] != ids[0], "{next:?}");
    let had = keywords_of(&h, next[0]);
    assert!(had.contains(&"waves".to_owned()));
    // pressed on "dusk" for this photo, which leaves the view before the button is let go
    let at = rect(&h, "kwSuggest:dusk").center();
    let button = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
    h.events.extend([egui::Event::PointerMoved(at), button(true)]);
    h.step();
    h.app.run("photo.setMeta", json!({"removeKeywords": ["waves"]})).unwrap();
    h.step();
    let last = selected(&h);
    assert!(last.len() == 1 && last != next, "{last:?}");
    let had = keywords_of(&h, last[0]);
    assert!(h.app.widgets.iter().any(|(w, r)| w.starts_with("kwSuggest:") && r.contains(at)), "a row of the next photo is there");
    h.events.push(button(false));
    h.settle(SETTLE);
    assert_eq!(keywords_of(&h, last[0]), had);
    assert!(super::none_has(&h, &ids, "dusk"));
}

/// The caption says what the ranking used.
#[test]
fn the_caption_says_what_the_ranking_used() {
    let (mut h, ids) = library(&[&["waves"], &["waves", "dusk"], &["Harbour"], &[]], 1);
    let says = |h: &Headless| {
        let said = on_screen(h);
        let captions =
            ["Often used with these keywords, then most used", "Often used with their shared keywords, then most used", "Most used in this library"];
        captions.into_iter().filter(|c| said.contains(c)).collect::<Vec<_>>()
    };
    assert_eq!(says(&h), ["Often used with these keywords, then most used"]);
    select(&mut h, &ids[..2]);
    assert_eq!(says(&h), ["Often used with their shared keywords, then most used"]);
    select(&mut h, &ids[2..3]);
    assert_eq!(says(&h), ["Most used in this library"], "nothing is used together with Harbour");
    select(&mut h, &ids[3..]);
    assert_eq!(says(&h), ["Most used in this library"], "a photo without keywords");
}

/// With nothing to suggest one line says so, without a caption. Recently added says what will be there, and with a set
/// chosen it is gone.
#[test]
fn an_empty_list_says_so() {
    let (mut h, _) = library(&[&[]], 1);
    let said = on_screen(&h);
    assert!(said.contains("Nothing to suggest yet.") && !said.contains("Most used in this library"), "{said}");
    assert!(said.contains("Recently added") && said.contains("Keywords you add appear here"), "{said}");
    execute(&mut h, "keyword.saveSet", json!({"name": "Coast", "keywords": ["waves"]}));
    let said = on_screen(&h);
    assert!(said.contains("Nothing to suggest yet.") && !said.contains("Recently added"), "{said}");
}

/// Given the keywords grouped by parent, a row says only the keyword's own name (its whole path when two of them have the
/// same name) and still gives the whole keyword.
#[test]
fn grouped_suggestions_name_the_keyword_alone() {
    let (mut h, ids) = library(&[&["waves"], &["Places|Portugal|Lisbon", "Italy|Market", "Spain|market"]], 1);
    let name = |h: &Headless, k: &str| painted(h, k).first().map(|(t, _)| t.clone()).unwrap_or_default();
    assert_eq!(name(&h, "Places|Portugal|Lisbon"), "Places › Portugal › Lisbon");
    h.app.ui.settings.keyword_chips = crate::state::KeywordChips::Grouped;
    h.settle(SETTLE);
    assert_eq!(name(&h, "Places|Portugal|Lisbon"), "Lisbon");
    assert_eq!((name(&h, "Italy|Market"), name(&h, "Spain|market")), ("Italy › Market".to_owned(), "Spain › market".to_owned()));
    click(&mut h, "kwSuggest:Places|Portugal|Lisbon");
    assert!(all_have(&h, &ids[..1], "Places|Portugal|Lisbon"));
}

/// In the narrowest panel a long path loses its parents, not its own name, and stays clear of what stands at the row's end.
#[test]
fn a_long_path_is_cut_before_its_own_name() {
    let long = "Places|A country with a long name|A town with a long name|Harbour";
    let (mut h, _) = library(&[&["waves", long], &["waves"]], 2);
    added_last(&mut h, &[long]);
    h.app.ui.right_width = 0.0;
    h.app.ui = h.app.ui.clone().sanitized();
    h.settle(SETTLE);
    let texts = painted(&h, long);
    let [(name, name_at), (count, count_at)] = texts.as_slice() else { panic!("{texts:?}") };
    let levels: Vec<&str> = name.split(" › ").collect();
    assert!(levels.len() > 1 && levels[0] == "…" && name.ends_with("Harbour"), "{name}");
    assert!(levels[1..].iter().all(|l| long.split("|").any(|whole| whole == *l)), "no level is cut in the middle: {name}");
    assert!(count.starts_with("1 of 2"), "{count}");
    let row = rect(&h, &format!("kwSuggest:{long}"));
    assert!(name_at.right() < count_at.left() && row.contains_rect(*name_at) && row.contains_rect(*count_at), "{texts:?} in {row:?}");
}

/// Given the focus on the only suggestion, when the keyword shortcut gives its keyword to the photos and nothing is left to
/// suggest, then the focus goes to the Add keyword field, and the next Delete is not the photo's.
#[test]
fn the_focus_goes_to_the_field_when_the_last_suggestion_goes() {
    let (mut h, ids) = library(&[&["waves"], &["waves", "dusk"]], 1);
    // (with a set chosen there is no Recently added)
    super::choose_a_set(&mut h, &["waves"]);
    execute(&mut h, "keyword.setShortcut", json!({"keywords": ["dusk"]}));
    assert_eq!(rows(&h), ["dusk"]);
    super::keys::tab_to(&mut h, "kwSuggest:dusk");
    ask(&mut h, "ui.key", json!({"key": "K", "shift": true}));
    assert!(all_have(&h, &ids[..1], "dusk") && rows(&h).is_empty());
    assert!(crate::panels::keywords::field_focused(&h.view.ctx));
    super::keys::key(&mut h, "Delete");
    assert!(super::keys::photos_are_safe(&h, &ids));
}

/// A keyword's own name that is too long by itself is cut at its end, without its parents, whichever way the capsules are
/// shown.
#[test]
fn a_name_too_long_by_itself_keeps_its_beginning() {
    let long = "Places|harbour lights on the water long after the last boat of the evening has come in";
    let (mut h, _) = library(&[&["waves", long], &["waves"]], 2);
    added_last(&mut h, &[long]);
    h.app.ui.right_width = 0.0;
    h.app.ui = h.app.ui.clone().sanitized();
    for shown in [crate::state::KeywordChips::Paths, crate::state::KeywordChips::Grouped] {
        h.app.ui.settings.keyword_chips = shown;
        h.settle(SETTLE);
        let texts = painted(&h, long);
        let (name, _) = texts.first().expect("the name");
        assert!(name.starts_with("harbour") && name.ends_with('…'), "{shown:?}: {name}");
    }
}

/// Resting on a row shows a tooltip only when it says more than the row: it lies over the rows below, which are there to be
/// clicked one after the other. It says the whole path where the row leaves parents out, and explains "1 of 2".
#[test]
fn a_row_has_a_tooltip_only_when_it_says_more_than_the_row() {
    let long = "Places|A country with a long name|A town with a long name|Quay";
    let (mut h, _) = library(&[&["waves", "Harbour"], &["waves"], &["dusk", "Places|Italy|Rome", long]], 2);
    let tip = |h: &mut Headless, keyword: &str| {
        ask(h, "ui.hoverWidget", json!({"id": format!("kwSuggest:{keyword}")}));
        let rested = h.time() + f64::from(h.view.ctx.global_style().interaction.tooltip_delay) + 1.0;
        while h.time() < rested {
            h.step();
        }
        h.view.ctx.memory(|m| m.areas().visible_layer_ids().into_iter().any(|l| l.order == egui::Order::Tooltip))
    };
    assert!(tip(&mut h, "Harbour") && on_screen(&h).contains("On 1 of 2 selected photos"));
    assert!(!tip(&mut h, "dusk"), "the row says it all");
    assert!(!tip(&mut h, "Places|Italy|Rome"), "also with its parents");
    assert!(tip(&mut h, long) && on_screen(&h).contains(&long.replace('|', " › ")), "parents cut");
    h.app.ui.settings.keyword_chips = crate::state::KeywordChips::Grouped;
    h.settle(SETTLE);
    assert!(tip(&mut h, "Places|Italy|Rome") && on_screen(&h).contains("Places › Italy › Rome"), "parents left out");
    assert!(!tip(&mut h, "dusk"));
}
/// Given two photos selected, one of them made with the model "dusk" and also having "Model|noon",
/// then "noon" is suggested and "dusk" is not, but typing offers it;
/// when that photo's recipe comes to say "noon", then "noon" is the one left out.
#[test]
fn suggestions_leave_out_the_names_in_recipes() {
    let (mut h, ids) = two_selected();
    ask(&mut h, "ui.resize", json!({"width": 1400, "height": 1600}));
    ask(&mut h, "engine.execute", json!({"command": "photo.setMeta", "params": {"ids": [ids[0]], "addKeywords": ["Model|dusk", "Model|noon"]}}));
    added_last(&mut h, &[]);
    let id = PhotoId(ids[0]);
    let made_with = |h: &mut crate::headless::Headless, model: &str| {
        let mut meta = h.app.session.catalog.photo(id).unwrap().meta.clone();
        meta.recipe = Some(Box::new(lightcraft_meta::Recipe { model: model.into(), ..Default::default() }));
        h.app.session.commit("fixture", Op::SetMeta { id, meta: Box::new(meta) }).unwrap();
        h.settle(SETTLE);
    };
    made_with(&mut h, "dusk");
    assert!(has(&h, "kwSuggest:Model|noon") && !has(&h, "kwSuggest:Model|dusk"));
    ask(&mut h, "ui.clickWidget", json!({"id": "field:keyword"}));
    ask(&mut h, "ui.text", json!({"text": "dus"}));
    assert!(has(&h, "kwComplete:Model|dusk"), "typing offers it");
    made_with(&mut h, "noon");
    assert!(has(&h, "kwSuggest:Model|dusk") && !has(&h, "kwSuggest:Model|noon"));
}
