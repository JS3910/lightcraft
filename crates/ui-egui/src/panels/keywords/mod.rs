//! The right panel's Keywords: the boxes for the selected photos' keywords, one file per box, with the Keyword List
//! under them (`panels/keyword_list.rs`).

mod add;
mod edit_text;
mod hold;
mod keys;
mod model;
mod offers;
mod on_photo;
mod set;
mod suggestions;
mod tagging;
mod views;

#[cfg(test)]
mod flow_tests;
#[cfg(test)]
mod keyword_suggestions_flow_tests;
#[cfg(test)]
mod tests_library;

pub(crate) use add::field_focused;
pub(crate) use edit_text::forget_stale_enter_keywords;
pub(in crate::panels) use hold::{AREA, ENDED, OFFSET, held_offset};
pub(crate) use keys::handle_delete_key;
pub(crate) use model::{Chip, Group, chips, distinct, grouped};
pub(crate) use offers::{Offers, offers, several};
pub(crate) use set::typed_slots;
pub(crate) use tagging::keyword_to_paint;
pub(crate) use views::{will_export, with_containing};

use craft::ui::contract::Show as _;
use craft::ui::display::{Shade, Text};
use craft::ui::style::TypeRole;
use lightcraft_catalog::PhotoId;

use super::right::{fold_header, padded};
use crate::LightcraftApp;
use crate::theme::Tokens;
use add::add_field;
use edit_text::{EnterEdit, enter_id, enter_keywords, leave_enter_keywords};
use hold::hold_list_in_place;
use keys::noting_focus;
use on_photo::{chip_row, scope};
use set::keyword_set;
use suggestions::suggestions;
use tagging::painter;
use views::{names_row, view_switch};

pub(in crate::panels) fn keywords(app: &mut LightcraftApp, ui: &mut egui::Ui, id: PhotoId) {
    noting_focus(ui, |ui| boxes(app, ui, id));
}

/// The boxes for the selected photos, and the Keyword List.
fn boxes(app: &mut LightcraftApp, ui: &mut egui::Ui, id: PhotoId) {
    // (the box is the selection's: the active photo only says that there is one)
    if app.session.catalog.photo(id).is_none() {
        return;
    }
    let top = ui.cursor().top();
    if fold_header(app, ui, "keywording", "Keywords") {
        keywording(app, ui);
    } else if ui.data(|d| d.get_temp::<EnterEdit>(enter_id())).is_some_and(|e| !e.refused) {
        // a folded box applies the Enter Keywords edit it held, as leaving the box does
        let selection = app.session.selected();
        leave_enter_keywords(app, ui, &selection);
    }
    hold_list_in_place(ui, top);
    crate::panels::keyword_list::show(app, ui);
}

/// The panel without a selected photo: a note in place of the boxes, and the Keyword List, which is the library's.
pub(in crate::panels) fn without_photo(app: &mut LightcraftApp, ui: &mut egui::Ui) {
    noting_focus(ui, |ui| {
        if fold_header(app, ui, "keywording", "Keywords") {
            padded(ui, |ui| {
                ui.label(egui::RichText::new(crate::i18n::tr("Select photos to give them keywords.")).color(Tokens::get(ui.ctx()).text_dim));
            });
        }
        crate::panels::keyword_list::show(app, ui);
    });
}

/// The Keywording box: the field that adds keywords, the selection's keywords, the keyword set,
/// the painter and the suggestions.
fn keywording(app: &mut LightcraftApp, ui: &mut egui::Ui) {
    let gap = craft::ui::runtime::env::Env::of(ui).tokens.space.gap;
    padded(ui, |ui| {
        let selection = app.session.selected();
        let have = on_every_photo(app, &selection);
        add_field(app, ui, &selection, &have);
        ui.add_space(gap.item);
        let view = app.ui.keywording_view;
        view_switch(app, ui);
        if view == crate::state::KeywordingView::Enter && app.ui.keywording_view != view {
            leave_enter_keywords(app, ui, &selection);
        }
        ui.add_space(gap.row);
        scope(app, ui, &selection);
        match app.ui.keywording_view {
            crate::state::KeywordingView::Enter => enter_keywords(app, ui, &selection),
            crate::state::KeywordingView::Keywords => chip_row(app, ui, &selection),
            _ => names_row(app, ui),
        }
        ui.add_space(gap.section);
        keyword_set(app, ui);
        ui.add_space(gap.item);
        painter(app, ui);
        ui.add_space(gap.section);
        suggestions(app, ui, &selection, &have);
    });
}

/// The keywords every photo of `selection` has.
fn on_every_photo(app: &mut LightcraftApp, selection: &[PhotoId]) -> Vec<String> {
    app.caches.keyword_chips(&app.session.catalog, selection).iter().filter(|c| c.on_all()).map(|c| c.path.clone()).collect()
}

/// A caption in the framework's text in `shade`; the response is its box.
fn note(ui: &mut egui::Ui, text: String, role: TypeRole, shade: Shade) -> egui::Response {
    Text::new(text).role(role).shade(shade).show(ui)
}
