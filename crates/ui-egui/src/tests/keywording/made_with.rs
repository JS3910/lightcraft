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

// A LoRA's keyword that is renamed stays in Made with under its new name, with its strength, and is no capsule.
#[test]
fn a_renamed_name_stays_in_made_with() {
    let (mut h, ids) = two_generated();
    select(&mut h, &ids[..1]);
    let own = count(&h, "keywordChip:");
    ask(&mut h, "engine.execute", json!({"command": "keyword.edit", "params": {"keyword": "LORA|waves", "name": "Sea"}}));
    assert!(has(&h, "madeWith:LORA|Sea") && !has(&h, WAVES));
    assert_eq!(count(&h, "keywordChip:"), own);
    assert!(on_screen(&h).contains("(0.5, 0.8)"), "{}", on_screen(&h));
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

// The names are one Tab stop with the arrow keys inside, as the panel's other groups: Left and Right stay on the line, Up
// and Down go from line to line, Home and End to the first and the last.
#[test]
fn the_names_are_one_tab_stop() {
    let (mut h, ids) = two_generated();
    select(&mut h, &ids[..1]);
    let first = h.app.session.active();
    assert_eq!(tab_to(&mut h, "madeWith:"), "madeWith:Model|dusk");
    for (press, on) in [
        ("ArrowDown", "LORA|harbour"),
        ("ArrowDown", "LORA|waves"),
        ("ArrowRight", "LORA|waves"),
        ("End", "Embedding|grain"),
        ("ArrowRight", "Embedding|grain"),
        ("ArrowLeft", "Embedding|clear"),
        ("ArrowLeft", "Embedding|clear"),
        ("ArrowUp", "LORA|waves"),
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

// Given names that stand side by side and go on to a second line, Down leads to the line below and Up to the one above,
// never to the name beside, and at the last line Down stays.
#[test]
fn up_and_down_go_from_line_to_line() {
    let (mut h, ids) = two_selected();
    let embeddings = vec!["clear".into(), "grain".into(), "soft-evening-light".into()];
    generated(&mut h, ids[0], Recipe { model: "dusk".into(), embeddings, ..Recipe::default() });
    ask(&mut h, "ui.set", json!({"rightWidth": 320}));
    select(&mut h, &ids[..1]);
    let top = |h: &Headless, name: &str| rect(h, &format!("madeWith:Embedding|{name}")).top();
    assert!(top(&h, "clear") == top(&h, "grain") && top(&h, "grain") < top(&h, "soft-evening-light"), "two lines");
    tab_to(&mut h, "madeWith:");
    let press = |h: &mut Headless, name: &str| {
        key(h, name);
        focused(h, "madeWith:").unwrap_or_default()
    };
    press(&mut h, "ArrowDown");
    for beside in ["clear", "grain"] {
        assert_eq!(focused(&h, "madeWith:"), Some(format!("madeWith:Embedding|{beside}")));
        assert_eq!(press(&mut h, "ArrowDown"), "madeWith:Embedding|soft-evening-light", "from {beside}");
        assert_eq!(press(&mut h, "ArrowDown"), "madeWith:Embedding|soft-evening-light", "the last line");
        let above = press(&mut h, "ArrowUp");
        assert_eq!(rect(&h, &above).top(), top(&h, "clear"), "{above}");
        assert_eq!(press(&mut h, "ArrowUp"), "madeWith:Model|dusk");
        press(&mut h, "ArrowDown");
        press(&mut h, "ArrowRight");
    }
}

// Given the focus on a name in Made with,
// when another key takes that keyword off (Undo of adding it, its place in the keyword set, the keyword shortcut),
// then the focus goes to the next name, with none left to the Add keyword field, and the next Delete is not the photo's.
#[test]
fn the_focus_goes_on_when_a_name_goes() {
    for (press, params) in [
        ("Undo", json!({"key": "Z", "cmd": true})),
        ("the set's key", json!({"key": "1", "alt": true})),
        ("the keyword shortcut", json!({"key": "K", "shift": true})),
    ] {
        for alone in [false, true] {
            let (mut h, ids) = two_generated();
            h.app.ui.settings.confirm_delete = false;
            let photos = if alone { &ids[1..] } else { &ids[..] };
            select(&mut h, photos);
            for (command, params) in [
                ("keyword.saveSet", json!({"name": "Travel", "keywords": ["LORA|waves"]})),
                ("keyword.setShortcut", json!({"keywords": ["LORA|waves"]})),
                ("photo.setMeta", json!({"ids": photos, "removeKeywords": ["LORA|waves"]})),
                ("photo.setMeta", json!({"ids": photos, "addKeywords": ["LORA|waves"]})),
            ] {
                ask(&mut h, "engine.execute", json!({"command": command, "params": params}));
            }
            tab_to(&mut h, "madeWith:");
            while focused(&h, "madeWith:").as_deref() != Some(WAVES) {
                let before = focused(&h, "madeWith:");
                key(&mut h, "ArrowDown");
                assert_ne!(focused(&h, "madeWith:"), before, "{press}: waves is not reached");
            }
            ask(&mut h, "ui.key", params.clone());
            assert!(!has(&h, WAVES), "{press}");
            if alone {
                assert!(crate::panels::keywords::field_focused(&h.view.ctx), "{press}: {:?}", focused(&h, ""));
            } else {
                assert_eq!(focused(&h, "madeWith:").as_deref(), Some("madeWith:Embedding|clear"), "{press}");
            }
            let before: Vec<_> = ids.iter().map(|id| keywords_of(&h, *id)).collect();
            key(&mut h, "Delete");
            assert!(photos_are_safe(&h, &ids), "{press}");
            assert_eq!(ids.iter().map(|id| keywords_of(&h, *id)).collect::<Vec<_>>(), before, "{press}: Delete takes no name off");
        }
    }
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

// Given the panel at its least width and strengths that leave the name no room beside them, or are wider than the line by
// themselves, all of them and the count are inside the part, under the name, and the next name is below them.
#[test]
fn strengths_wider_than_the_line_go_under_the_name() {
    let (mut h, ids) = two_selected();
    let mut loras: Vec<_> = [0.35, 0.65, 0.85].map(|strength| lora("harbour", Some(strength))).into();
    loras.extend([lora("rome", Some(0.700_000_000_000_000_1)), lora("waves", Some(1.0))]);
    generated(&mut h, ids[0], Recipe { loras, ..Recipe::default() });
    ask(&mut h, "ui.set", json!({"rightWidth": 250}));
    let said = h.painted_text();
    for text in ["harbour", "(0.35, 0.65, 0.85)", "rome", "(0.7000000000000001)", "waves", " (1)"] {
        assert!(said.iter().any(|s| s == text), "{text}: {said:?}");
    }
    let part = rect(&h, "madeWith");
    let [harbour, rome, waves] = ["harbour", "rome", "waves"].map(|name| rect(&h, &format!("madeWith:LORA|{name}")));
    for r in [harbour, rome, waves] {
        assert!(part.expand(0.5).contains_rect(r), "{r:?} is inside {part:?}");
    }
    assert!(harbour.height() > waves.height() && harbour.bottom() <= rome.top() + 0.5 && rome.bottom() <= waves.top() + 0.5);
}

// Given a photo made with many LoRAs, Made with stops after some lines and says how many names it leaves out; that shows
// them all for this selection, by keyboard too, and Show Fewer leaves them out again. Another selection's list is short.
// A few names are all shown.
#[test]
fn a_long_list_of_names_stops_after_some_lines() {
    const MANY: usize = 40;
    const FEW: usize = 3;
    let (mut h, ids) = two_selected();
    let loras = |n: usize| (0..n).map(|i| lora(&format!("style{i:02}"), Some(0.5))).collect::<Vec<_>>();
    generated(&mut h, ids[0], Recipe { model: "dusk".into(), loras: loras(MANY), ..Recipe::default() });
    generated(&mut h, ids[1], Recipe { loras: loras(FEW), ..Recipe::default() });
    select(&mut h, &ids[..1]);
    let names = |h: &Headless| count(h, "madeWith:");
    let list = |h: &Headless| rect(h, "field:keywordFilter").top();
    let (short, at) = (names(&h), list(&h));
    assert!(short > 1 && short < MANY / 2, "{short} names");
    assert!(on_screen(&h).contains(&format!("Show {} More", MANY + 1 - short)), "{}", on_screen(&h));
    click(&mut h, "madeWithMore");
    assert_eq!(names(&h), MANY + 1);
    assert!(list(&h) > at && has(&h, "madeWithFewer"));
    select(&mut h, &ids);
    assert!(has(&h, "madeWithMore"), "another selection");
    select(&mut h, &ids[..1]);
    click(&mut h, "madeWithFewer");
    assert_eq!((names(&h), list(&h)), (short, at));
    tab_to(&mut h, "madeWithMore");
    key(&mut h, "Enter");
    assert_eq!(names(&h), MANY + 1);
    assert!(focused(&h, "madeWithFewer").is_some(), "the focus stays on the button");
    select(&mut h, &ids[1..]);
    assert_eq!(names(&h), FEW);
    assert!(!has(&h, "madeWithMore") && !has(&h, "madeWithFewer"));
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
