//! The right panel's Keywords: the boxes for the selected photos' keywords, one file per box, with All
//! Keywords under them (`panels/keyword_list.rs`). `boxes.rs` has the frame and the title they share, `hold.rs` keeps All
//! Keywords in place as they change height, `keys.rs` has Delete and where the focus goes when its keyword is taken off, and `mouse.rs`
//! gives the keys back to the photos after a click in any of them.

mod add;
pub(crate) mod boxes;
mod capsule;
mod edit_text;
mod hold;
mod keys;
mod model;
mod mouse;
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
pub use on_photo::JustAdded;
pub(crate) use on_photo::{before_adding, note_added};
pub(crate) use set::typed_slots;
pub(crate) use suggestions::HeldSuggestions;
pub(crate) use tagging::keyword_to_paint;
pub(crate) use views::{will_export, with_containing};

use craft::ui::contract::Show as _;
use craft::ui::display::{Shade, Text};
use craft::ui::style::TypeRole;
use lightcraft_catalog::PhotoId;

use super::right::fold_header;
use crate::LightcraftApp;
use crate::widgets::measuring;
use edit_text::{EnterEdit, enter_id, leave_enter_keywords};
use hold::hold_list_in_place;
use keys::noting_focus;

/// The panel, with or without a selected photo: the boxes under the title Keywords, which folds them all, then All
/// Keywords.
pub(in crate::panels) fn keywords(app: &mut LightcraftApp, ui: &mut egui::Ui) {
    noting_focus(ui, |ui| boxes_and_list(app, ui));
}

fn boxes_and_list(app: &mut LightcraftApp, ui: &mut egui::Ui) {
    let selection = app.session.selected();
    let photo = !selection.is_empty();
    if !photo && !measuring(ui) {
        // (without a photo there is no Add keyword field for Add Keywords to put the cursor in)
        app.ui.focus_keywords = None;
    }
    let top = ui.cursor().top();
    if fold_header(app, ui, boxes::PANEL, "Keywords") {
        let have = on_every_photo(app, &selection);
        on_photo::show(app, ui, &selection, &have);
        set::show(app, ui, &selection);
        if photo {
            suggestions::show(app, ui, &selection);
        }
        tagging::show(app, ui);
    } else if ui.data(|d| d.get_temp::<EnterEdit>(enter_id())).is_some_and(|e| !e.refused) {
        // folded, the panel applies the Enter Keywords edit it held, as leaving the box does
        leave_enter_keywords(app, ui, &selection);
    }
    hold_list_in_place(ui, top, photo, app.session.library_generation());
    crate::panels::keyword_list::show(app, ui);
    mouse::leaves_the_keys_with_the_photos(app, ui);
}

/// The keywords every photo of `selection` has.
fn on_every_photo(app: &mut LightcraftApp, selection: &[PhotoId]) -> Vec<String> {
    app.caches.keyword_chips(&app.session.catalog, selection).iter().filter(|c| c.on_all()).map(|c| c.path.clone()).collect()
}

/// A caption in the framework's text in `shade`; the response is its box.
pub(in crate::panels) fn note(ui: &mut egui::Ui, text: String, role: TypeRole, shade: Shade) -> egui::Response {
    Text::new(text).role(role).shade(shade).show(ui)
}
