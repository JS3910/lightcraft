//! The keyboard in the Keywords panel: whether one of its controls has the focus, what Delete does then, and where the
//! focus goes when the keyword it was on is taken off.

use craft::ui::runtime::focus::{FocusTarget, focused_rec, request, stops_in};
use lightcraft_catalog::PhotoId;

use super::model::Chip;
use super::on_photo::{chip_id, cross_id, remove};
use crate::LightcraftApp;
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
/// of the selected photos they take it off them, on any other control they do nothing. They never reach the photo. A
/// held key acts once, and a text field keeps its keys.
pub(crate) fn handle_delete_key(app: &mut LightcraftApp, ctx: &egui::Context) {
    if !panel_has_focus(ctx) || crate::text_field::typing(ctx) {
        return;
    }
    if crate::shortcuts::take_delete(app, ctx) != Some(crate::shortcuts::Press::First) {
        return;
    }
    let Some(stop) = focused_rec(ctx).map(|rec| rec.stop.id) else { return };
    let selection = app.session.selected();
    if let Some(chip) = in_order(app, &selection).into_iter().find(|c| stop == chip_id(&c.path) || stop == cross_id(&c.path)) {
        remove(app, ctx, &chip);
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

/// Where the focus goes once the keyword it is on is gone: the next keyword, else the one before, else the Add keyword
/// field. Without this it would be nowhere, and the next Delete would be the photo's.
#[derive(Clone, Default)]
pub(super) struct Onward {
    removed: String,
    next: Option<String>,
    previous: Option<String>,
    /// On the ×, not the name.
    cross: bool,
    /// When the keyword was taken off.
    pass: u64,
    /// Which of the three this pass drew.
    drawn: [bool; 3],
}

impl Onward {
    fn key() -> egui::Id {
        egui::Id::unique("kw-focus-onward")
    }

    /// For the keyword `path`, about to be taken off the selected photos; `None` when the focus isn't on it.
    pub(super) fn from(app: &mut LightcraftApp, ctx: &egui::Context, path: &str) -> Option<Onward> {
        let stop = focused_rec(ctx)?.stop.id;
        let cross = stop == cross_id(path);
        if !cross && stop != chip_id(path) {
            return None;
        }
        let selection = app.session.selected();
        let chips = in_order(app, &selection);
        let at = chips.iter().position(|c| c.path == path)?;
        let named = |i: Option<usize>| i.and_then(|i| chips.get(i)).map(|c| c.path.clone());
        Some(Onward {
            removed: path.to_owned(),
            next: named(at.checked_add(1)),
            previous: named(at.checked_sub(1)),
            cross,
            pass: ctx.cumulative_pass_nr(),
            drawn: [false; 3],
        })
    }

    /// The keyword is gone: the pass that draws the keywords without it moves the focus ([`Onward::arrive`]).
    pub(super) fn leave(self, ctx: &egui::Context) {
        ctx.data_mut(|d| d.insert_temp(Self::key(), self));
        ctx.request_repaint();
    }

    /// The keyword `path` was drawn in this pass.
    pub(super) fn saw(ctx: &egui::Context, path: &str) {
        ctx.data_mut(|d| {
            if let Some(mut to) = d.get_temp::<Onward>(Self::key()) {
                let [removed, next, previous] = &mut to.drawn;
                *removed |= to.removed == path;
                *next |= to.next.as_deref() == Some(path);
                *previous |= to.previous.as_deref() == Some(path);
                d.insert_temp(Self::key(), to);
            }
        });
    }

    /// The keywords of this pass are drawn: moves the focus on to one that is shown (a long list may leave the next one
    /// out).
    pub(super) fn arrive(ui: &egui::Ui) {
        if measuring(ui) {
            return;
        }
        let ctx = ui.ctx();
        let Some(mut to) = ctx.data_mut(|d| d.remove_temp::<Onward>(Self::key())) else { return };
        let pass = ctx.cumulative_pass_nr();
        let [removed, next, previous] = std::mem::take(&mut to.drawn);
        if removed {
            // (its own × took it off while this pass drew it: the next pass draws the others)
            if to.pass == pass {
                ctx.data_mut(|d| d.insert_temp(Self::key(), to));
            }
            return;
        }
        // (the keywords weren't drawn for a while: the focus is elsewhere by now)
        if pass > to.pass.saturating_add(3) {
            return;
        }
        let path = to.next.filter(|_| next).or(to.previous.filter(|_| previous));
        match path {
            Some(path) => {
                request(ctx, FocusTarget::Id(if to.cross { cross_id(&path) } else { chip_id(&path) }));
                crate::panels::scroll_focus::follow_focus(ctx);
            }
            None => super::add::focus_field(ctx),
        }
    }
}
