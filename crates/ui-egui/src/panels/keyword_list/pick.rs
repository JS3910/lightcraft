//! The keyword picked in the list, the highlighted row: what the Delete key asks about while the row is on show. The pick
//! ends when the user turns to a photo.

use lightcraft_catalog::keywords::same;

use super::boxes;
use crate::LightcraftApp;
use crate::state::{LightsOut, RightPanel};

/// The picked row as the list last had it.
#[derive(Clone)]
struct OnShow {
    pass: u64,
    path: String,
    /// All of it is in the part of the panel that is scrolled into view.
    in_view: bool,
}

impl OnShow {
    fn key() -> egui::Id {
        egui::Id::unique("keyword-list-pick-on-show")
    }
}

/// Notes the picked row for [`on_show`], for the keys come before the list is drawn again: its keyword and whether it is
/// scrolled into view. `None` while it is not among the rows, as when a folded level or the filter leaves it out.
pub(super) fn note(ctx: &egui::Context, row: Option<(&str, bool)>) {
    let pass = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| match row {
        Some((path, in_view)) => {
            d.insert_temp(OnShow::key(), OnShow { pass, path: path.to_owned(), in_view });
        }
        None => d.remove::<OnShow>(OnShow::key()),
    });
}

/// The picked keyword while its row is on show: the list was drawn with it in the last pass, scrolled into view or not.
pub(crate) fn on_show(app: &mut LightcraftApp, ctx: &egui::Context) -> Option<String> {
    // (a photo clicked after the list was drawn has ended the pick)
    app.selection_changes();
    let ui = &app.ui;
    if ui.name_edit.is_some() || ui.card_name.is_some() {
        return None;
    }
    if ui.right != RightPanel::Keywords || ui.fullscreen || ui.lights_out == LightsOut::Off || ui.section_folded(boxes::LIST) {
        return None;
    }
    let pass = ctx.cumulative_pass_nr();
    let row = ctx.data(|d| d.get_temp::<OnShow>(OnShow::key())).filter(|row| pass <= row.pass.saturating_add(1))?;
    let still = ui.keyword_list_selected.as_deref().is_some_and(|picked| same(picked, &row.path)) && app.session.catalog.has_keyword(&row.path);
    still.then_some(row.path)
}

/// Whether the keyboard focus is on the row of the keyword `path` itself, not on its triangle, tick box or arrow.
pub(crate) fn row_has_focus(ctx: &egui::Context, path: &str) -> bool {
    craft::ui::runtime::focus::focused_rec(ctx).is_some_and(|rec| rec.stop.id == egui::Id::unique(format!("keywordRow:{path}")))
}

/// Opens the Delete Keyword question for `path`, the keyword [`on_show`], and scrolls its row into view behind it.
pub(crate) fn ask_to_delete(app: &mut LightcraftApp, ctx: &egui::Context, path: String) {
    app.ui.dialog = Some(super::delete_dialog(app, &path));
    if !ctx.data(|d| d.get_temp::<OnShow>(OnShow::key())).is_some_and(|row| row.in_view) {
        app.ui.keyword_list_reveal = Some(path);
    }
}

/// Whether the command `id` turns to a photo, also when that photo is the selected one already and the selection stays
/// as it is.
fn turns_to_a_photo(id: &str) -> bool {
    id.starts_with("library.select") || matches!(id, "library.next" | "library.previous" | "library.up" | "library.down" | "compare.set")
}

impl LightcraftApp {
    /// A photo was clicked, or a face on it, or faces were selected in the People view: no keyword is picked in the list
    /// any more, and Delete is theirs again.
    pub(crate) fn end_keyword_pick(&mut self) {
        self.ui.keyword_list_selected = None;
    }

    /// Ends the pick after the command `id` when it turned to a photo.
    pub(crate) fn end_keyword_pick_after(&mut self, id: &str) {
        if turns_to_a_photo(id) {
            self.end_keyword_pick();
        }
    }

    /// Ends the pick when other photos are selected, or another of them is the active one, than when this last looked.
    pub(crate) fn end_keyword_pick_of_other_photos(&mut self) {
        let now = &self.session.selection;
        if self.keyword_pick_photos.as_ref() == Some(now) {
            return;
        }
        if self.keyword_pick_photos.replace(now.clone()).is_some() {
            self.end_keyword_pick();
        }
    }
}
