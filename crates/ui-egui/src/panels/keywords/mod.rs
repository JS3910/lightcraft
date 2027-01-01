//! The right panel's Keywords: the boxes for the selected photos' keywords, one file per box, with All
//! Keywords under them (`panels/keyword_list.rs`). `boxes.rs` has the frame and the title they share, `hold.rs` keeps what
//! was clicked, or All Keywords, in place as they change height, `keys.rs` has Delete and where the focus goes when its
//! keyword is taken off, `group.rs` makes the controls of a box one Tab stop with the arrow keys inside, and `mouse.rs`
//! gives the keys back to the photos after a click in any of them and counts a double-click as one.

mod add;
pub(crate) mod boxes;
mod capsule;
mod edit_text;
pub(in crate::panels) mod group;
pub(in crate::panels) mod hold;
mod keys;
mod made_with;
mod model;
pub(in crate::panels) mod mouse;
mod offers;
mod on_photo;
mod set;
mod slots;
mod suggestions;
pub(crate) mod tagging;

#[cfg(test)]
mod flow_tests;
#[cfg(test)]
mod keyword_suggestions_flow_tests;
#[cfg(test)]
mod tests_library;

pub(crate) use add::field_focused;
pub(crate) use edit_text::{apply_text_before_leaving, give_up_refused_text, settle_text_edit};
pub(in crate::panels) use hold::{AREA, ENDED, OFFSET, held_offset};
pub(crate) use keys::handle_delete_key;
pub(crate) use made_with::MadeWith;
pub(in crate::panels) use model::spoken_name;
pub(crate) use model::{Chip, Group, chips, distinct, grouped};
pub(crate) use offers::{Offers, offers, several};
pub use on_photo::JustAdded;
pub(crate) use on_photo::{before_adding, note_added};
pub(crate) use slots::{Fills, Slots, fills, offering, typed_slots};
pub(crate) use suggestions::HeldSuggestions;

use craft::ui::contract::Show as _;
use craft::ui::display::{Shade, Text};
use craft::ui::style::TypeRole;
use lightcraft_catalog::PhotoId;

use super::right::fold_header;
use crate::LightcraftApp;
use crate::widgets::measuring;
use hold::{Tops, hold_in_place};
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
    mouse::note_press(ui);
    let top = ui.cursor().top();
    let mut tops = Tops::default();
    if fold_header(app, ui, boxes::PANEL, "Keywords") {
        let have = on_every_photo(app, &selection);
        on_photo::show(app, ui, &selection, &have);
        tops.set = Some(ui.cursor().top() - top);
        set::show(app, ui, &selection);
        if photo {
            tops.suggestions = Some(ui.cursor().top() - top);
            suggestions::show(app, ui, &selection);
        }
        tagging::show(app, ui);
    }
    tops.list = ui.cursor().top() - top;
    let of = hold::Of { library: app.session.library_generation(), selection: app.caches.selection_key(&selection), photo };
    hold_in_place(ui, top, tops, of);
    crate::panels::keyword_list::show(app, ui);
    hold::room_below(ui, top);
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
