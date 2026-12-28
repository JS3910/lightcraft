//! Tag Photos by Clicking (the painter): click photos in the grid to give them a keyword or take it away.

use craft::ui::contract::{Bind, Props as _, Show as _};
use craft::ui::text::TextField;
use serde_json::json;

use super::boxes;
use crate::LightcraftApp;
use crate::widgets::text_button;

/// Tag Photos by Clicking, which needs no selected photo.
pub(super) fn show(app: &mut LightcraftApp, ui: &mut egui::Ui) {
    boxes::fold_box(app, ui, boxes::TAGGING, "Tag Photos by Clicking", painter);
}

/// The painter's field and its Paint / Stop button.
fn painter(app: &mut LightcraftApp, ui: &mut egui::Ui) {
    // the painter: click photos in the grid to give them (or take away) a keyword
    ui.horizontal(|ui| {
        let painting = app.ui.keyword_painter.clone();
        let mut k = app.ui.keyword_painter_text.clone();
        // (fixed while painting: Stop first)
        let field = ui.add_enabled_ui(painting.is_none(), |ui| painter_field(ui, &mut k)).inner;
        app.ui.keyword_painter_text = k.clone();
        let label = if painting.is_some() { "Stop" } else { "Paint" };
        let returned = field && painting.is_none() && !k.trim().is_empty();
        if text_button(ui, "keywordPaint", label, painting.is_some())
            .on_hover_text(crate::i18n::tr("Click photos in the grid to toggle the keyword; Esc stops"))
            .clicked()
            || returned
        {
            if painting.is_some() {
                let _ = app.run("tool.keywordPainter", json!({"keyword": null}));
            } else if let Ok(k) = keyword_to_paint(app, ui.ctx()) {
                let _ = app.run("tool.keywordPainter", json!({"keyword": k}));
            }
        }
    });
}

/// The keyword the painter's field names ([`lightcraft_catalog::Catalog::resolve_typed`]); a name several keywords
/// have is refused, saying which.
pub(crate) fn keyword_to_paint(app: &mut LightcraftApp, ctx: &egui::Context) -> Result<String, String> {
    app.session.catalog.resolve_typed(&app.ui.keyword_painter_text).one().map_err(|e| {
        let e = super::several(&e);
        app.toast_error(ctx, e.clone());
        e
    })
}

/// The painter is a real sibling SDK stop, so Tab can leave the add field's typing run.
/// Its text remains an app preference; only Enter asks the existing Paint command to run.
fn painter_field(ui: &mut egui::Ui, text: &mut String) -> bool {
    let id = crate::text_field::id("field:keywordPainter");
    let (rect, _) = ui.allocate_exact_size(egui::vec2(130.0, 24.0), egui::Sense::hover());
    let (shown, record) = craft::ui::runtime::inspect::record(ui, id.with("inspect"), |ui| {
        TextField::new(crate::i18n::tr("Keyword to paint"), Bind::bound(text))
            .id(id)
            .placeholder(crate::i18n::tr("Keyword to paint"))
            .limit(None)
            .select_on_focus()
            .submits()
            .show_at(ui, rect)
    });
    crate::text_field::register_field(ui, "field:keywordPainter", &shown.response, record.as_deref());
    if (shown.submitted || shown.escaped)
        && let Some(stop) = craft::ui::runtime::focus::focused_rec(ui.ctx()).filter(|rec| rec.stop.id == id)
    {
        ui.memory_mut(|m| m.surrender_focus(stop.stop.root));
    }
    shown.submitted
}
