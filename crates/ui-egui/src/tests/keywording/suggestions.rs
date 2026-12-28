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
    let mut session = lightcraft_engine::Session::new();
    let ids: Vec<u64> = (1..).take(photos.len()).collect();
    for (id, keywords) in ids.iter().zip(photos) {
        let mut photo = Photo::new(PhotoId(*id), Source::Demo { scene: 0 }, &format!("p{id}.jpg"), "JPEG", 64, 48, "2026-01-01T00:00:00");
        photo.meta.keywords = keywords.iter().map(|k| k.to_string()).collect();
        session.commit("fixture", Op::AddPhoto { photo: Box::new(photo) }).unwrap();
    }
    let mut h = Headless::new(LightcraftApp::new(session, Services { png: None, ..Default::default() }), [1400.0, 1600.0], 1.0);
    ask(&mut h, "ui.set", json!({"view": "photoGrid", "right": "keywords"}));
    select(&mut h, &ids[..selected]);
    (h, ids)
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
