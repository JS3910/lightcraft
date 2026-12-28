//! Made with: what the selected photos were made with, under their own keywords.

use lightcraft_catalog::{Op, PhotoId};
use lightcraft_meta::{Lora, Recipe};
use serde_json::json;

use super::boxes::{select, tree};
use super::keys::{focused, key, photos_are_safe, tab_to};
use super::{SETTLE, all_have, ask, count, give, has, keywords_of, on_screen, others, rect, two_selected};
use crate::headless::Headless;
use crate::state::KeywordChips;

const WAVES: &str = "madeWith:LORA|waves";

fn click(h: &mut Headless, id: &str) {
    ask(h, "ui.clickWidget", json!({"id": id}));
}

/// Makes the photo `id` one an image generator made with `recipe`, with the keywords an import gives it for that.
fn generated(h: &mut Headless, id: u64, recipe: Recipe) {
    let id = PhotoId(id);
    let mut meta = h.app.session.catalog.photo(id).unwrap().meta.clone();
    for keyword in lightcraft_catalog::recipe::recipe_keywords(&recipe) {
        if !meta.keywords.contains(&keyword) {
            meta.keywords.push(keyword);
        }
    }
    meta.recipe = Some(Box::new(recipe));
    h.app.session.commit("fixture", Op::SetMeta { id, meta: Box::new(meta) }).unwrap();
    h.settle(SETTLE);
}

fn lora(name: &str, strength: Option<f64>) -> Lora {
    Lora { name: name.into(), strength, ..Lora::default() }
}

/// Two selected photos: the first with beach, Weddings and "Model|Anna" typed by hand, made with the model dusk, the LoRA
/// waves at two strengths, the LoRA harbour without one, and two embeddings; the second with beach, made with waves alone.
fn two_generated() -> (Headless, Vec<u64>) {
    let (mut h, ids) = two_selected();
    ask(&mut h, "engine.execute", json!({"command": "photo.setMeta", "params": {"ids": [ids[0]], "addKeywords": ["Model|Anna"]}}));
    let loras = vec![lora("waves", Some(0.8)), lora("harbour", None), lora("waves", Some(0.5))];
    let embeddings = vec!["grain".into(), "clear".into()];
    generated(&mut h, ids[0], Recipe { model: "dusk".into(), loras, embeddings, ..Recipe::default() });
    generated(&mut h, ids[1], Recipe { loras: vec![lora("waves", Some(0.3))], ..Recipe::default() });
    (h, ids)
}

// The names in a photo's recipe stand in Made with and are no capsules, whichever way the capsules are shown. A name typed
// by hand inside the same keyword stays a capsule. Without a recipe there is no Made with.
#[test]
fn names_from_the_recipe_are_apart_from_the_keywords() {
    for layout in [KeywordChips::Paths, KeywordChips::Grouped] {
        let (mut h, ids) = two_generated();
        h.app.ui.settings.keyword_chips = layout;
        select(&mut h, &ids[..1]);
        for path in ["Model|dusk", "LORA|waves", "LORA|harbour", "Embedding|grain", "Embedding|clear"] {
            assert!(has(&h, &format!("madeWith:{path}")) && !has(&h, &format!("keywordChip:{path}")), "{path}");
        }
        assert_eq!((count(&h, "madeWith:"), count(&h, "keywordChip:")), (5, 3), "beach, Weddings and Model|Anna are its own");
        assert!(has(&h, "keywordChip:Model|Anna"));
        let third = others(&mut h)[0];
        select(&mut h, &[third]);
        assert_eq!(count(&h, "madeWith"), 0);
    }
}

// The strengths stand after a LoRA's name: all of one photo's, the lowest and the highest of photos that differ, none when
// the file has none.
#[test]
fn a_lora_says_its_strengths() {
    let (mut h, ids) = two_generated();
    let said = |h: &Headless| h.painted_text().into_iter().filter(|s| s.trim_start().starts_with('(')).collect::<Vec<_>>();
    assert_eq!(said(&h), [" (0.3 – 0.8)"], "harbour has none");
    select(&mut h, &ids[..1]);
    assert_eq!(said(&h), [" (0.5, 0.8)"]);
    // (one photo's file is read again, and says another strength)
    let mut meta = h.app.session.catalog.photo(PhotoId(ids[0])).unwrap().meta.clone();
    meta.recipe.as_mut().unwrap().loras = vec![lora("waves", Some(0.45))];
    h.app.session.commit("fixture", Op::SetMeta { id: PhotoId(ids[0]), meta: Box::new(meta) }).unwrap();
    h.settle(SETTLE);
    assert_eq!(said(&h), [" (0.45)"]);
}

// "1 of 2" counts the photos that have the keyword. One typed by hand on a photo without a recipe counts, and stands in
// Made with too while a photo whose recipe names it is selected. A name taken off its photo is gone from here.
#[test]
fn a_name_counts_the_photos_that_have_it() {
    let (mut h, ids) = two_generated();
    let counted = |h: &mut Headless, label: &str| {
        let tree = tree(h);
        let node = tree.iter().find(|n| n.label() == Some(label)).unwrap_or_else(|| panic!("no {label}"));
        node.description().unwrap_or_default().to_owned()
    };
    assert!(counted(&mut h, "dusk, Model").contains("1 of 2"));
    assert!(!counted(&mut h, "waves, LoRA").contains(" of "));
    let third = others(&mut h)[0];
    let set = |ids: &[u64], change: &str, keyword: &str| json!({"command": "photo.setMeta", "params": {"ids": ids, change: [keyword]}});
    ask(&mut h, "engine.execute", set(&[third], "keywords", "lora|WAVES"));
    select(&mut h, &[ids[1], third]);
    assert!(has(&h, WAVES) && count(&h, "keywordChip:") == 1, "only beach is a capsule");
    assert!(!counted(&mut h, "waves, LoRA").contains(" of "));
    select(&mut h, &[third]);
    assert!(!has(&h, "madeWith") && count(&h, "keywordChip:") == 1, "without the other photo it is a keyword like any other");
    ask(&mut h, "engine.execute", set(&ids, "removeKeywords", "LORA|waves"));
    select(&mut h, &ids);
    assert!(!has(&h, WAVES) && has(&h, "madeWith:Model|dusk"));
}

// Edit as Text shows the photographer's own keywords, and emptied it takes only those off. Made with stays under it.
#[test]
fn edit_as_text_leaves_the_names_alone() {
    let (mut h, ids) = two_generated();
    click(&mut h, "button:keywordEditText");
    assert!(has(&h, WAVES), "it stays in sight");
    ask(&mut h, "ui.key", json!({"key": "A", "cmd": true}));
    ask(&mut h, "ui.clipboard", json!({"action": "copy"}));
    let r = h.request("ui.inspect", json!({}), super::T);
    assert_eq!(r["result"]["copied"], "beach, Model|Anna*, Weddings*");
    key(&mut h, "Backspace");
    key(&mut h, "Enter");
    assert_eq!(count(&h, "keywordChip:"), 0);
    let mut left = keywords_of(&h, ids[0]);
    left.sort();
    assert_eq!(left, ["Embedding|clear", "Embedding|grain", "LORA|harbour", "LORA|waves", "Model|dusk"]);
    assert_eq!(keywords_of(&h, ids[1]), ["LORA|waves"]);
}

// Given an album with one of two photos made with a LoRA at different strengths, a click on its name, Return, Space and the
// one row of its menu each show both, in All Photos.
#[test]
fn a_name_shows_its_photos() {
    type Act = fn(&mut Headless);
    let acts: [(&str, Act); 4] = [
        ("a click", |h| click(h, WAVES)),
        ("Return", |h| {
            tab_to(h, "madeWith:");
            key(h, "End");
            key(h, "Enter");
        }),
        ("Space", |h| {
            tab_to(h, "madeWith:");
            key(h, "End");
            key(h, "Space");
        }),
        ("the menu", |h| {
            ask(h, "ui.clickWidget", json!({"id": WAVES, "button": "right"}));
            click(h, "madeWithMenu:show");
        }),
    ];
    for (what, act) in acts {
        let (mut h, ids) = two_generated();
        select(&mut h, &ids[1..]);
        ask(&mut h, "engine.execute", json!({"command": "album.create", "params": {"name": "Trips", "addSelected": true}}));
        let album = h.app.session.catalog.albums().find(|a| a.name == "Trips").map(|a| a.id.0).unwrap();
        ask(&mut h, "engine.execute", json!({"command": "library.source", "params": {"kind": "album", "id": album}}));
        select(&mut h, &ids[1..]);
        let before: Vec<_> = ids.iter().map(|id| keywords_of(&h, *id)).collect();
        act(&mut h);
        assert_eq!(h.app.session.source, lightcraft_engine::LibrarySource::All, "{what}");
        assert_eq!(h.app.session.filter.keyword.as_deref(), Some("LORA|waves"), "{what}: without the strength");
        let mut shown: Vec<u64> = h.app.session.visible_cloned().iter().map(|p| p.0).collect();
        shown.sort();
        let mut both = ids.clone();
        both.sort();
        assert_eq!(shown, both, "{what}");
        assert_eq!(ids.iter().map(|id| keywords_of(&h, *id)).collect::<Vec<_>>(), before, "{what}");
        assert!(h.app.ui.view.is_grid(), "{what}: Return and Space are not the photo's");
    }
}

// A right-click offers to show the photos and nothing else.
#[test]
fn a_names_menu_has_one_row() {
    let (mut h, _) = two_generated();
    let rows = |h: &mut Headless| -> Vec<String> {
        let nodes = tree(h).into_iter().filter(|n| n.role() == egui::accesskit::Role::MenuItem);
        nodes.map(|n| n.label().unwrap_or_default().to_owned()).collect()
    };
    let before = rows(&mut h);
    ask(&mut h, "ui.clickWidget", json!({"id": WAVES, "button": "right"}));
    let mut added = rows(&mut h);
    added.retain(|row| !before.contains(row));
    assert_eq!(added, ["Show Photos with Keyword"]);
}

// Delete and Backspace on a name do nothing, to the name or to the photo.
#[test]
fn delete_does_nothing_on_a_name() {
    let (mut h, ids) = two_generated();
    h.app.ui.settings.confirm_delete = false;
    let name = tab_to(&mut h, "madeWith:");
    let undo = h.app.session.undo.len();
    for press in ["Delete", "delete"] {
        key(&mut h, press);
        assert!(photos_are_safe(&h, &ids) && all_have(&h, &ids, "LORA|waves") && all_have(&h, &ids, "beach"), "{press}");
        assert_eq!(h.app.session.undo.len(), undo, "{press}");
        assert_eq!(focused(&h, "madeWith:"), Some(name.clone()), "{press} leaves the focus");
    }
}

// The names are one Tab stop with the arrow keys inside, in the order they are shown.
#[test]
fn the_names_are_one_tab_stop() {
    let (mut h, ids) = two_generated();
    select(&mut h, &ids[..1]);
    let first = h.app.session.active();
    assert_eq!(tab_to(&mut h, "madeWith:"), "madeWith:Model|dusk");
    for (press, on) in [
        ("ArrowDown", "LORA|harbour"),
        ("ArrowDown", "LORA|waves"),
        ("ArrowRight", "Embedding|clear"),
        ("ArrowRight", "Embedding|grain"),
        ("ArrowRight", "Embedding|grain"),
        ("ArrowUp", "Embedding|clear"),
        ("Home", "Model|dusk"),
    ] {
        key(&mut h, press);
        assert_eq!(focused(&h, "madeWith:"), Some(format!("madeWith:{on}")), "{press}");
    }
    assert_eq!(h.app.session.active(), first, "the arrows are not the photos'");
    key(&mut h, "Tab");
    assert_eq!(focused(&h, "madeWith:"), None, "Tab goes on from all of them");
    assert!(focused(&h, "").is_some());
}

// Each name says its kind to a screen reader and is large enough to click; the names are a group called Made with.
#[test]
fn a_name_says_its_kind() {
    let (mut h, _) = two_generated();
    let nodes = tree(&mut h);
    let group = nodes.iter().find(|n| n.role() == egui::accesskit::Role::Group && n.label() == Some("Made with"));
    assert!(group.is_some());
    for (label, path) in [("dusk, Model", "Model|dusk"), ("waves, LoRA", "LORA|waves"), ("grain, Embedding", "Embedding|grain")] {
        let node = nodes.iter().find(|n| n.label() == Some(label)).unwrap_or_else(|| panic!("no {label}"));
        assert_eq!(node.role(), egui::accesskit::Role::Button, "{label}");
        let at = rect(&h, &format!("madeWith:{path}"));
        assert!(at.width() >= 24.0 && at.height() >= 24.0, "{label}: {at:?}");
    }
    let waves = nodes.iter().find(|n| n.label() == Some("waves, LoRA")).unwrap();
    assert!(waves.description().is_some_and(|d| d.contains("0.3 – 0.8")), "{waves:?}");
}

// Given the panel at its least width, a long name is cut and its strength and count are not, names never overlap or leave
// the panel, and the tooltip has the whole. Each LoRA has a line; short names of another kind share one.
#[test]
fn a_long_name_is_cut_and_its_strength_is_not() {
    let long = "a-name-far-too-long-for-the-panel-however-wide-it-is-made";
    let (mut h, ids) = two_selected();
    give(&mut h, &ids, &["beach".to_owned()]);
    let loras = vec![lora(long, Some(0.8)), lora("waves", Some(1.0)), lora("dusk", None)];
    let embeddings = vec!["ink".into(), "fog".into(), "a-longer-name".into(), "another-long-name".into()];
    generated(&mut h, ids[0], Recipe { loras, embeddings, ..Recipe::default() });
    ask(&mut h, "ui.set", json!({"rightWidth": 250}));
    let said = h.painted_text();
    assert!(said.iter().any(|s| s.starts_with("a-na") && s.ends_with('…')) && !said.iter().any(|s| s.contains(long)), "{said:?}");
    assert!(said.iter().any(|s| s == " (0.8)") && said.iter().any(|s| s == "1 of 2"), "{said:?}");
    let panel = rect(&h, "panel:right_panel");
    let names: Vec<_> = h.app.widgets.iter().filter(|(w, _)| w.starts_with("madeWith:")).cloned().collect();
    assert_eq!(names.len(), 7);
    for (i, (id, r)) in names.iter().enumerate() {
        assert!(r.left() >= panel.left() && r.right() <= panel.right(), "{id} is inside the panel");
        for (other, o) in names.iter().skip(i + 1) {
            assert!(!r.intersects(o.shrink(0.5)), "{id} overlaps {other}");
        }
    }
    let top = |h: &Headless, name: &str| rect(h, &format!("madeWith:{name}")).top();
    assert!(top(&h, "LORA|dusk") < top(&h, "LORA|waves"), "a line each");
    ask(&mut h, "ui.hoverWidget", json!({"id": format!("madeWith:LORA|{long}")}));
    for _ in 0..90 {
        h.step();
    }
    let tip = on_screen(&h);
    assert!(tip.contains("Show Photos with Keyword") && tip.contains(&format!("{long} (0.8)")), "{tip}");
    // (without the counts two of them fit a line)
    select(&mut h, &ids[..1]);
    let mut lines = ["a-longer-name", "another-long-name", "fog", "ink"].map(|name| top(&h, &format!("Embedding|{name}")) as i32).to_vec();
    lines.dedup();
    assert!((2..4).contains(&lines.len()), "side by side, on more lines when they don't fit one: {lines:?}");
}

// A name is underlined under the pointer, and only there.
#[test]
fn a_name_is_underlined_under_the_pointer() {
    let (mut h, _) = two_generated();
    let picture = |h: &Headless, id: &str| {
        let r = rect(h, id);
        h.paint().region(&egui::Rect::from_min_max(r.min.ceil(), r.max.floor()), None)
    };
    let (waves, dusk) = (picture(&h, WAVES), picture(&h, "madeWith:Model|dusk"));
    ask(&mut h, "ui.hoverWidget", json!({"id": WAVES}));
    assert_ne!(picture(&h, WAVES).pixels, waves.pixels);
    assert_eq!(picture(&h, "madeWith:Model|dusk").pixels, dusk.pixels);
    ask(&mut h, "ui.hoverWidget", json!({"id": "keywordScope"}));
    assert_eq!(picture(&h, WAVES).pixels, waves.pixels);
}
