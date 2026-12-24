//! Suspected Face Mistakes on screen: the line above the grid that says what the filter finds and what is still missing, and the
//! marks on the suspect boxes of a photo. All of it shows only while the view asks for them
//! ([`lightcraft_engine::Session::view_asks_for_suspects`]): nowhere else is anything counted or hinted at.

use std::collections::HashMap;

use craft::theme::TypeRole;
use egui::{Sense, vec2};
use lightcraft_catalog::{Photo, SuspectsGap};

use crate::LightcraftApp;
use crate::i18n::tr;
use crate::theme::Tokens;

/// A suspect box: the reasons as its label shows them, and in full for a screen reader and the tooltip.
#[derive(Clone, Debug, Default)]
pub(crate) struct Mark {
    pub short: String,
    pub text: String,
}

/// Why the view shown is not the whole answer, when it asks for suspect faces.
pub(crate) fn gap(app: &LightcraftApp) -> Option<SuspectsGap> {
    app.session.catalog.suspects().gap().filter(|_| app.session.view_asks_for_suspects())
}

/// The suspect boxes of `photo` by region index; none unless the view asks for them.
pub(crate) fn marks(app: &LightcraftApp, photo: &Photo) -> HashMap<usize, Mark> {
    if !app.session.view_asks_for_suspects() {
        return HashMap::new();
    }
    let faces = app.session.catalog.suspect_faces(photo).into_iter();
    faces
        .map(|(index, reasons)| {
            let of = |text: fn(&lightcraft_catalog::SuspectReason) -> &'static str, between: &str| {
                reasons.iter().map(|r| r.with_name(tr(text(r)), &app.session.catalog)).collect::<Vec<_>>().join(between)
            };
            (index, Mark { short: of(|r| r.short(), "\n"), text: of(|r| r.text(), " ") })
        })
        .collect()
}

/// The line above the grid while it shows suspected mistakes. One live region through all its states, so a screen reader hears
/// that the faces are being compared, and that they have been.
pub(crate) fn strip(app: &mut LightcraftApp, ui: &mut egui::Ui) {
    if !app.session.view_asks_for_suspects() {
        return;
    }
    let gap = app.session.catalog.suspects().gap();
    if gap == Some(SuspectsGap::Comparing) {
        // (the next pump looks for the result soon, not in a second)
        app.caches.faces_ordering = true;
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
    }
    let text = gap.map_or("Suspected face mistakes: this finds some mistakes, not all, and a face it shows can be right", SuspectsGap::text);
    let t = Tokens::get(ui.ctx());
    let row = ui.horizontal_wrapped(|ui| {
        ui.allocate_exact_size(vec2(20.0, 1.0), Sense::hover());
        let color = if gap.is_some() { t.text } else { t.text_dim };
        ui.label(egui::RichText::new(tr(text)).font(Tokens::role(ui, TypeRole::Label)).color(color))
    });
    note(ui, &row.inner);
}

/// The same under a count in a smart album dialog, when `filter` asks for suspect faces and the count is not final.
pub(crate) fn under_count(app: &mut LightcraftApp, ui: &mut egui::Ui, filter: &lightcraft_catalog::Filter) {
    let (_, Some(gap)) = app.session.look_for_suspects(filter) else { return };
    if gap == SuspectsGap::Comparing {
        app.caches.faces_ordering = true;
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
    }
    let color = Tokens::get(ui.ctx()).caution;
    let line = ui.push_id("suspectsGap", |ui| ui.label(egui::RichText::new(tr(gap.text())).color(color))).inner;
    note(ui, &line);
}

fn note(ui: &egui::Ui, line: &egui::Response) {
    if !ui.is_sizing_pass() && !craft::ui::runtime::measure::active(ui.ctx()) {
        crate::widgets::announce_live(line);
        crate::widgets::register(ui, "label:suspects", line.rect);
    }
}
