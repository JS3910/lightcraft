//! The suggestions.

use lightcraft_catalog::{Op, PhotoId};
use serde_json::json;

use super::{SETTLE, ask, has, keywords_of, rect, two_selected};

/// Suggestions follow the selection: a keyword only some selected photos have is suggested, to give
/// it to all of them; one every selected photo has isn't.
#[test]
fn suggestions_follow_the_selection() {
    let (h, _) = two_selected();
    assert!(has(&h, "kwSuggest:Weddings"), "only the active one has it");
    assert!(!has(&h, "kwSuggest:beach"), "both have it");
}

// Given the grouped box, the suggestions say only the keyword's own name (its whole path when two
// of them have the same name) and still give the whole keyword.
#[test]
fn grouped_suggestions_name_the_keyword_alone() {
    let (mut h, ids) = two_selected();
    ask(&mut h, "engine.execute", json!({"command": "photo.setMeta", "params": {"ids": [ids[0]], "addKeywords": ["Places|Portugal|Lisbon"]}}));
    let whole = rect(&h, "kwSuggest:Places|Portugal|Lisbon").width();
    h.app.ui.settings.keyword_chips = crate::state::KeywordChips::Grouped;
    h.settle(SETTLE);
    assert!(rect(&h, "kwSuggest:Places|Portugal|Lisbon").width() < whole);
    ask(&mut h, "ui.clickWidget", json!({"id": "kwSuggest:Places|Portugal|Lisbon"}));
    assert!(ids.iter().all(|id| keywords_of(&h, *id).iter().any(|k| k == "Places|Portugal|Lisbon")));
}

/// Given two photos selected, one of them made with the model "dusk" and also having "Model|noon",
/// then "noon" is suggested and "dusk" is not, but typing offers it;
/// when that photo's recipe comes to say "noon", then "noon" is the one left out.
#[test]
fn suggestions_leave_out_the_names_in_recipes() {
    let (mut h, ids) = two_selected();
    ask(&mut h, "engine.execute", json!({"command": "photo.setMeta", "params": {"ids": [ids[0]], "addKeywords": ["Model|dusk", "Model|noon"]}}));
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
