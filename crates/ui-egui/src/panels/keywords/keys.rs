//! The keyboard in the Keywords panel: whether one of its controls has the focus, what Delete does then, and where the
//! focus goes when the keyword it was on is taken off.

use craft::ui::runtime::focus::{FocusTarget, focused_rec, request, stops_in};
use lightcraft_catalog::PhotoId;

use super::model::Chip;
use super::on_photo::{chip_id, cross_id, remove};
use crate::LightcraftApp;
use crate::panels::keyword_list::pick;
use crate::widgets::measuring;

/// The pass that last drew the panel with the focus on one of its controls.
fn focused_key() -> egui::Id {
    egui::Id::unique("kw-panel-focused")
}

/// Draws the panel (`draw`) and notes whether the focus is on one of its controls, for [`handle_delete_key`]: the keys
/// come before the panel is drawn again.
pub(super) fn noting_focus(ui: &mut egui::Ui, draw: impl FnOnce(&mut egui::Ui)) {
    let ctx = ui.ctx().clone();
    let ((), stops) = stops_in(&ctx, || draw(ui));
    if measuring(ui) {
        return;
    }
    let pass = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| {
        if stops.focused {
            d.insert_temp(focused_key(), pass);
        } else {
            d.remove::<u64>(focused_key());
        }
    });
}

/// Whether the focus was on a control of the panel when the last pass ended, and is somewhere still (a Tab of this pass
/// may have moved it on).
fn panel_has_focus(ctx: &egui::Context) -> bool {
    let pass = ctx.cumulative_pass_nr();
    ctx.data(|d| d.get_temp::<u64>(focused_key())).is_some_and(|drawn| pass <= drawn.saturating_add(1)) && focused_rec(ctx).is_some()
}

/// Delete and Backspace, and the key the user gave Delete Photo, while a control of the panel has the focus: on a keyword
/// of the selected photos they take it off them, on the row picked in All Keywords they ask to delete that keyword, on
/// any other control they do nothing. With the focus nowhere in the panel they ask about the picked keyword too, while its
/// row is on show ([`pick::on_show`]). They never reach the photo in any of these. A
/// held key acts once, and a text field keeps its keys. `clips` are the clipboard events of the pass and `held` the keys
/// that were down before it. Called before any other key of the pass acts, so it also notes the keyword the focus is on
/// ([`Place`]).
pub(crate) fn handle_delete_key(app: &mut LightcraftApp, ctx: &egui::Context, clips: &mut Vec<egui::Event>, held: &crate::shortcuts::HeldKeys) {
    if crate::text_field::typing(ctx) {
        return;
    }
    // a face box with the focus has Delete itself (it reads the key as it is drawn): the user has turned to the photo
    if crate::canvas_keys::box_focus(ctx).is_some() {
        app.end_keyword_pick();
        return;
    }
    let in_panel = panel_has_focus(ctx);
    let focused = if in_panel { Place::note(app, ctx) } else { None };
    let picked = pick::on_show(app, ctx).filter(|path| !in_panel || pick::row_has_focus(ctx, path));
    if !in_panel && picked.is_none() {
        return;
    }
    if crate::shortcuts::take_delete(app, ctx, clips, held) != Some(crate::shortcuts::Press::First) {
        return;
    }
    if let Some(chip) = focused {
        remove(app, ctx, &chip);
    } else if let Some(path) = picked {
        pick::ask_to_delete(app, ctx, path);
    }
}

/// The keywords of `selection` in the order the panel shows them.
fn in_order(app: &mut LightcraftApp, selection: &[PhotoId]) -> Vec<Chip> {
    if app.ui.settings.keyword_chips == crate::state::KeywordChips::Grouped {
        let groups = app.caches.keyword_groups(&app.session.catalog, selection);
        return groups.iter().flat_map(|g| g.chips.iter().map(|(_, c)| c.clone())).collect();
    }
    app.caches.keyword_chips(&app.session.catalog, selection).iter().cloned().collect()
}

/// The keyword the focus was last on, and those around it. When that keyword goes, whatever took it off (its ×, Delete,
/// Undo, a keyword set's key), the focus goes to the next one, else to the one before, else to the Add keyword field
/// ([`keep_focus`]). Without this it would be nowhere, and the next Delete would be the photo's.
#[derive(Clone)]
struct Place {
    /// The control: the keyword's name, or its ×.
    stop: egui::Id,
    cross: bool,
    photos: Vec<PhotoId>,
    /// The keywords of the photos in the order shown, and which of them it is.
    order: Vec<String>,
    at: usize,
}

impl Place {
    fn key() -> egui::Id {
        egui::Id::unique("kw-focus-place")
    }

    /// Notes the keyword the focus is on, and answers with it. With the focus anywhere else, also on a keyword that has
    /// just gone, the last note stays.
    fn note(app: &mut LightcraftApp, ctx: &egui::Context) -> Option<Chip> {
        let stop = focused_rec(ctx)?.stop.id;
        let photos = app.session.selected();
        let chips = in_order(app, &photos);
        let at = chips.iter().position(|c| stop == chip_id(&c.path) || stop == cross_id(&c.path))?;
        let chip = chips.get(at)?.clone();
        let place = Place { stop, cross: stop == cross_id(&chip.path), photos, order: chips.into_iter().map(|c| c.path).collect(), at };
        ctx.data_mut(|d| d.insert_temp(Self::key(), place));
        Some(chip)
    }
}

/// The keywords drawn in this pass, by the ids of their names.
fn drawn_key() -> egui::Id {
    egui::Id::unique("kw-chips-drawn")
}

/// The keyword `path` was drawn in this pass.
pub(super) fn saw(ctx: &egui::Context, path: &str) {
    ctx.data_mut(|d| d.get_temp_mut_or_default::<Vec<egui::Id>>(drawn_key()).push(chip_id(path)));
}

/// The keywords of `selection` are drawn: when the one with the focus is no longer among them, moves the focus on to one
/// that is shown (see [`Place`]; a long list may leave the next one out). For another selection the focus goes, as it
/// does from any control that is gone, and after a mouse click in the panel, which leaves the keys with the photos.
pub(super) fn keep_focus(app: &mut LightcraftApp, ui: &egui::Ui, selection: &[PhotoId]) {
    if measuring(ui) {
        return;
    }
    let ctx = ui.ctx();
    let drawn = ctx.data_mut(|d| d.remove_temp::<Vec<egui::Id>>(drawn_key())).unwrap_or_default();
    let Some(place) = ctx.data(|d| d.get_temp::<Place>(Place::key())) else { return };
    let shown = |path: &&String| drawn.contains(&chip_id(path));
    if super::mouse::clicked(ctx)
        || place.photos != selection
        || focused_rec(ctx).is_none_or(|rec| rec.stop.id != place.stop)
        || place.order.get(place.at).as_ref().is_some_and(shown)
    {
        return;
    }
    let next = place.order.iter().skip(place.at.saturating_add(1)).find(shown);
    let pass = ctx.cumulative_pass_nr();
    match next.or_else(|| place.order.iter().take(place.at).rev().find(shown)) {
        Some(path) => {
            request(ctx, FocusTarget::Id(if place.cross { cross_id(path) } else { chip_id(path) }));
            crate::panels::scroll_focus::follow_focus(ctx);
        }
        None => {
            super::add::focus_field(ctx);
            // (the field scrolls itself into sight in the next pass, as for Add Keywords)
            app.ui.focus_keywords = Some(pass);
            ctx.request_repaint();
        }
    }
    ctx.data_mut(|d| d.insert_temp(moved_key(), pass));
}

fn moved_key() -> egui::Id {
    egui::Id::unique("kw-focus-moved")
}

/// Whether [`keep_focus`] moved the focus in this pass.
pub(super) fn focus_moved(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<u64>(moved_key())) == Some(ctx.cumulative_pass_nr())
}
