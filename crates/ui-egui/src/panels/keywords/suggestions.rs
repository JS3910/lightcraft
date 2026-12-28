//! Suggestions: keywords to give with a click.

use craft::ui::contract::{Props as _, Show as _};
use craft::ui::display::Shade;
use craft::ui::style::TypeRole;
use egui::vec2;
use lightcraft_catalog::PhotoId;
use serde_json::json;

use super::on_photo::GAP;
use super::{boxes, note};
use crate::LightcraftApp;
use crate::widgets::measuring;

/// Suggestions for the photos of `selection`, which all have the keywords `have`.
pub(super) fn show(app: &mut LightcraftApp, ui: &mut egui::Ui, selection: &[PhotoId], have: &[String]) {
    boxes::fold_box(app, ui, boxes::SUGGESTIONS, "Suggestions", |app, ui| suggestions(app, ui, selection, have));
}

fn suggestions(app: &mut LightcraftApp, ui: &mut egui::Ui, selection: &[PhotoId], have: &[String]) {
    let gap = craft::ui::runtime::env::Env::of(ui).tokens.space.gap;
    // suggestions: keywords used together with the selection's keywords, else the most used
    // ones (what matches the text being typed is offered under the box itself)
    let suggestions = (*app.caches.suggestions(&app.session.catalog, have, "", 12)).clone();
    if suggestions.is_empty() {
        note(ui, crate::i18n::tr("Nothing to suggest yet.").to_owned(), TypeRole::Body, Shade::Muted);
        return;
    }
    // grouped: the keyword's own name, its whole path in the tooltip
    let grouped = app.ui.settings.keyword_chips == crate::state::KeywordChips::Grouped;
    let names = if grouped { suggestion_names(&suggestions) } else { Vec::new() };
    let generation = app.session.library_generation();
    let active = app.session.active();
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(if grouped { GAP } else { gap.inline }, gap.row);
        for (i, k) in suggestions.into_iter().enumerate() {
            let whole = k.replace('|', " › ");
            let name = names.get(i).unwrap_or(&whole);
            // A different library, selection or active photo is a different input owner.
            let owner = egui::Id::unique(("lc-keyword-suggestion", generation, active, selection, &k));
            if suggestion_button(ui, owner, &k, name, &whole, grouped)
                && app.session.library_generation() == generation
                && app.session.active() == active
                && app.session.selected() == selection
            {
                let _ = app.run("photo.setMeta", json!({"addKeywords": [k]}));
            }
        }
    });
}

/// Only the suggestion leaf changes: the caller keeps its full-path command and selection.
fn suggestion_button(ui: &mut egui::Ui, owner: egui::Id, keyword: &str, name: &str, whole: &str, grouped: bool) -> bool {
    let real = !measuring(ui);
    let enabled = ui.is_enabled();
    // The SDK owns the press lifecycle, keyboard activation and focus. Do not bridge keys or
    // interpret egui's cached click snapshot, including a press from a disabled/measurement pass.
    // Cancel this leaf's press lifecycle during measurement too, not merely its returned
    // action: a measuring press must never arm the same owner for a later real release.
    let shown = craft::ui::buttons::Button::new(format!("+ {name}")).id(owner).size(craft::theme::ControlSize::Sm).enabled(real && enabled).show(ui);
    if real {
        crate::widgets::register_response(format!("kwSuggest:{keyword}"), shown.response.rect, &shown.response);
    }
    let eligible = real && enabled && ui.is_visible() && ui.clip_rect().intersects(shown.response.rect);
    let clicked = eligible && shown.clicked();
    if grouped {
        let _ = shown.response.on_hover_text(whole);
    }
    clicked
}

/// What the grouped box's suggestions say of the keywords `paths`: each one's own name, or its
/// whole path (" › " between its levels) when another of them has the same name.
fn suggestion_names(paths: &[String]) -> Vec<String> {
    use lightcraft_catalog::keywords::SEP;
    let leaf = |p: &str| p.rsplit(SEP).next().unwrap_or(p).to_lowercase();
    let mut named: std::collections::HashMap<String, usize> = Default::default();
    for p in paths {
        *named.entry(leaf(p)).or_default() += 1;
    }
    paths
        .iter()
        .map(|p| if named.get(&leaf(p)).is_some_and(|n| *n > 1) { p.replace(SEP, " › ") } else { p.rsplit(SEP).next().unwrap_or(p).to_string() })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The grouped box's suggestions say a keyword's own name; two with the same name say their
    /// whole paths, so they can be told apart.
    #[test]
    fn suggestions_are_named_apart() {
        let paths: Vec<String> = ["Italy|Rome|Market", "Spain|Madrid|market", "Places|Lisbon", "sea"].iter().map(|s| s.to_string()).collect();
        assert_eq!(suggestion_names(&paths), ["Italy › Rome › Market", "Spain › Madrid › market", "Lisbon", "sea"]);
        assert!(suggestion_names(&[]).is_empty());
    }
}
