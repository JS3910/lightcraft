//! The right panel's Keywords, driven through the control channel: a file for each box, and here what they share.

mod add;
mod boxes;
mod clicks;
mod dialogs;
mod edit_text;
mod groups;
mod keys;
mod list;
mod made_with;
mod on_photo;
mod pick;
mod set;
mod suggestions;
mod tagging;

use std::time::Duration;

use serde_json::json;

use crate::headless::Headless;
use crate::{LightcraftApp, Services};

const T: Duration = Duration::from_secs(20);
const SETTLE: Duration = Duration::from_secs(120);

/// The Library grid with the Keywords panel open and two photos selected: the first with beach and
/// Weddings, the second with beach. The window is so tall that every box is in sight.
fn two_selected() -> (Headless, Vec<u64>) {
    two_selected_in(lightcraft_engine::Session::with_demo())
}

/// [`two_selected`] in `session`'s library.
fn two_selected_in(session: lightcraft_engine::Session) -> (Headless, Vec<u64>) {
    let app = LightcraftApp::new(session, Services { png: None, ..Default::default() });
    let mut h = Headless::new(app, [1400.0, 1600.0], 1.0);
    let ids: Vec<u64> = h.app.session.visible_cloned().iter().take(2).map(|p| p.0).collect();
    for (method, params) in [
        ("ui.set", json!({"view": "photoGrid", "right": "keywords"})),
        ("engine.execute", json!({"command": "photo.setMeta", "params": {"ids": [ids[0]], "keywords": ["beach", "Weddings"]}})),
        ("engine.execute", json!({"command": "photo.setMeta", "params": {"ids": [ids[1]], "keywords": ["beach"]}})),
        ("engine.execute", json!({"command": "library.select", "params": {"ids": ids}})),
    ] {
        let r = h.request(method, params, T);
        assert_eq!(r["ok"], true, "{r}");
    }
    h.settle(SETTLE);
    (h, ids)
}

fn ask(h: &mut Headless, method: &str, params: serde_json::Value) {
    h.apart_from_the_last_click(method);
    let r = h.request(method, params.clone(), T);
    assert_eq!(r["ok"], true, "{method} {params}: {r}");
    h.settle(SETTLE);
}

/// Makes the keyword set Coast of `keywords` and chooses it.
fn choose_a_set(h: &mut Headless, keywords: &[&str]) {
    ask(h, "engine.execute", json!({"command": "keyword.saveSet", "params": {"name": "Coast", "keywords": keywords}}));
}

fn has(h: &Headless, id: &str) -> bool {
    h.app.widgets.iter().any(|(w, _)| w == id)
}

fn keywords_of(h: &Headless, id: u64) -> Vec<String> {
    h.app.session.catalog.photo(lightcraft_catalog::PhotoId(id)).unwrap().meta.keywords.clone()
}

fn rect(h: &Headless, id: &str) -> egui::Rect {
    h.app.widgets.iter().find(|(w, _)| w == id).map(|(_, r)| *r).unwrap_or_else(|| panic!("no widget {id}"))
}

fn count(h: &Headless, prefix: &str) -> usize {
    h.app.widgets.iter().filter(|(w, _)| w.starts_with(prefix)).count()
}

/// Give both selected photos `keywords`, replacing what they had.
fn give(h: &mut Headless, ids: &[u64], keywords: &[String]) {
    ask(h, "engine.execute", json!({"command": "photo.setMeta", "params": {"ids": ids, "keywords": keywords}}));
}

/// Sixteen keywords inside "Subjects", each long enough to take a line of the panel.
fn sixteen() -> Vec<String> {
    (1..=16).map(|i| format!("Subjects|a keyword with quite a long name {i:02}")).collect()
}

/// Two photos selected (beach + Weddings, beach), and a third photo of the library, not selected,
/// with Places|Portugal|Lisbon and Places|Portugal|Porto.
fn with_places() -> (Headless, Vec<u64>) {
    let (mut h, ids) = two_selected();
    let third = h.app.session.visible_cloned().get(2).map(|p| p.0).expect("a third photo");
    ask(
        &mut h,
        "engine.execute",
        json!({"command": "photo.setMeta", "params": {"ids": [third], "keywords": ["Places|Portugal|Lisbon", "Places|Portugal|Porto"]}}),
    );
    (h, ids)
}

fn typed(h: &mut Headless, text: &str) {
    ask(h, "ui.clickWidget", json!({"id": "field:keyword"}));
    ask(h, "ui.text", json!({"text": text}));
}

fn all_have(h: &Headless, ids: &[u64], keyword: &str) -> bool {
    ids.iter().all(|id| keywords_of(h, *id).iter().any(|k| k == keyword))
}

fn none_has(h: &Headless, ids: &[u64], keyword: &str) -> bool {
    ids.iter().all(|id| !keywords_of(h, *id).iter().any(|k| k == keyword))
}

/// All the text on screen.
fn on_screen(h: &Headless) -> String {
    h.painted_text().join("\n")
}

fn toast(h: &Headless) -> String {
    h.app.ui.toast.as_ref().map(|t| t.0.clone()).unwrap_or_default()
}

fn lit(h: &Headless) -> Vec<String> {
    h.app.widgets.iter().filter_map(|(w, _)| w.strip_prefix("kwCompleteAt:").map(str::to_string)).collect()
}

/// Ids of the library's photos after the two selected ones.
fn others(h: &mut Headless) -> Vec<u64> {
    h.app.session.visible_cloned().iter().skip(2).take(4).map(|p| p.0).collect()
}
