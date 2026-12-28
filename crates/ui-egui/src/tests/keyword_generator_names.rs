//! The Keywords panel in a library of generated pictures: the names their recipes give are not suggested.

use std::time::Duration;

use lightcraft_catalog::{Op, PhotoId};
use serde_json::json;

use crate::headless::Headless;
use crate::{LightcraftApp, Services};

const T: Duration = Duration::from_secs(20);
const SETTLE: Duration = Duration::from_secs(120);

fn has(h: &Headless, id: &str) -> bool {
    h.app.widgets.iter().any(|(w, _)| w == id)
}

fn ask(h: &mut Headless, method: &str, params: serde_json::Value) {
    let r = h.request(method, params.clone(), T);
    assert_eq!(r["ok"], true, "{method} {params}: {r}");
    h.settle(SETTLE);
}

/// Given a photo selected, and another made with the model "dusk" that also has "Model|noon" and "harbour",
/// then "dusk" is not suggested and the others are, and typing offers it;
/// when the other photo's recipe comes to say "noon", then "noon" is the one left out.
#[test]
fn suggestions_leave_out_the_names_in_recipes() {
    let app = LightcraftApp::new(lightcraft_engine::Session::with_demo(), Services { png: None, ..Default::default() });
    let mut h = Headless::new(app, [1400.0, 1000.0], 1.0);
    let ids: Vec<u64> = h.app.session.visible_cloned().iter().take(2).map(|p| p.0).collect();
    let made_with = |h: &mut Headless, model: &str| {
        let id = PhotoId(ids[1]);
        let mut meta = h.app.session.catalog.photo(id).unwrap().meta.clone();
        meta.recipe = Some(Box::new(lightcraft_meta::Recipe { model: model.into(), ..Default::default() }));
        h.app.session.commit("fixture", Op::SetMeta { id, meta: Box::new(meta) }).unwrap();
        h.settle(SETTLE);
    };
    ask(&mut h, "ui.set", json!({"view": "photoGrid", "right": "keywords"}));
    for (id, keywords) in [(ids[0], json!(["beach"])), (ids[1], json!(["beach", "Model|dusk", "Model|noon", "harbour"]))] {
        ask(&mut h, "engine.execute", json!({"command": "photo.setMeta", "params": {"ids": [id], "keywords": keywords}}));
    }
    ask(&mut h, "engine.execute", json!({"command": "library.select", "params": {"ids": [ids[0]]}}));
    made_with(&mut h, "dusk");
    assert!(!has(&h, "kwSuggest:Model|dusk"));
    assert!(has(&h, "kwSuggest:Model|noon") && has(&h, "kwSuggest:harbour"));
    ask(&mut h, "ui.clickWidget", json!({"id": "field:keyword"}));
    ask(&mut h, "ui.text", json!({"text": "dus"}));
    assert!(has(&h, "kwComplete:Model|dusk"), "typing offers it");
    made_with(&mut h, "noon");
    assert!(has(&h, "kwSuggest:Model|dusk") && !has(&h, "kwSuggest:Model|noon"));
}
