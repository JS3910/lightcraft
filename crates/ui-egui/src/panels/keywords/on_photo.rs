//! The selection's keywords as chips, and what a chip does.

use craft::ui::buttons::{Button, IconButton};
use craft::ui::contract::{Props as _, Show as _, ShowContainer as _};
use craft::ui::display::{Badge, Divider, Elide, Shade, Text};
use craft::ui::menu::{Menu, MenuItem};
use craft::ui::primitives::{HAlign, IconSpec};
use craft::ui::style::TypeRole;
use lightcraft_catalog::PhotoId;
use serde_json::json;

use super::keys::Onward;
use super::model::{Chip, Group, Line, chip_label, lines, measured, path_lines};
use super::note;
use crate::LightcraftApp;
use crate::theme::Tokens;
use crate::widgets::measuring;

/// Chips on a line of the grouped box are this far apart.
pub(super) const GAP: f32 = 6.0;
/// The × at a chip's end is a target this wide, and as tall as the chip.
const CROSS_W: f32 = 22.0;

/// The room a chip needs besides its name: the space before it and, with a ×, the ×'s target (the
/// × sits in the middle of it, which leaves the name its space), else the space after it.
pub(super) fn chip_edges(cross: bool) -> f32 {
    8.0 + if cross { CROSS_W } else { 8.0 }
}

/// What a chip shows of `name` in a row `row_w` wide (cut short to fit it), and the chip's width.
fn chip_size(ui: &mut egui::Ui, name: &str, partial: bool, cross: bool, row_w: f32) -> (String, f32) {
    let font = Tokens::role(ui, TypeRole::Body);
    let room = (row_w - chip_edges(cross)).max(24.0);
    let measure = |s: &str| ui.painter().layout_no_wrap(s.to_string(), font.clone(), egui::Color32::WHITE).size().x;
    let shown = chip_label(name, partial, room, measure);
    let w = if cross {
        // (the name's button measures itself: its padding is the framework's, so the text is never cut to dots)
        chip_button_width(ui, name, &shown) + CROSS_W
    } else {
        measure(&shown) + chip_edges(cross)
    };
    (shown, w)
}

/// The width of the push button that shows `shown` for the keyword `name`.
fn chip_button_width(ui: &mut egui::Ui, name: &str, shown: &str) -> f32 {
    let child = ui.new_child(egui::UiBuilder::new().max_rect(ui.max_rect()).sizing_pass().invisible());
    Button::new(name.to_owned()).painted(shown.to_owned()).size(craft::theme::ControlSize::Sm).measure_in(&child, craft::behavior::Proposal::Ideal).x
}

/// The id of the keyword `path`'s name on a chip with a ×.
pub(super) fn chip_id(path: &str) -> egui::Id {
    egui::Id::unique(("keyword-chip", path.to_lowercase(), true))
}

/// The id of the × of the keyword `path`.
pub(super) fn cross_id(path: &str) -> egui::Id {
    chip_id(path).with("remove")
}

/// What [`chip`] drew: the name's response, and for a chip with a × the ×'s response and whether
/// this pass pressed it.
pub(super) struct Drawn {
    pub(super) body: egui::Response,
    cross: Option<egui::Response>,
    removed: bool,
}

/// One chip of the keyword `path`, measured before it is placed so that a wrapping row moves it
/// whole to the next line: `name` (the path, or what the grouped box shows of it; cut short to fit
/// a row `row_w` wide) and, with `cross`, a × at its end. A `partial` one (only some of the
/// selected photos) is marked with an asterisk. `tip` is the name's tooltip. A chip with a ×
/// is the framework's push button for the name beside its close button; one without is a badge.
pub(super) fn chip(ui: &mut egui::Ui, path: &str, name: &str, partial: bool, cross: bool, row_w: f32, tip: String) -> Drawn {
    use egui::{Rect, Sense, pos2, vec2};
    let (shown, w) = chip_size(ui, name, partial, cross, row_w);
    // the row places it; its name and × answer under ids of their own keyword, so an open menu
    // stays with its keyword when the chips change
    let (rect, _) = ui.allocate_exact_size(vec2(w, 22.0), Sense::hover());
    let full = path.replace('|', " › ");
    if !cross {
        let id = egui::Id::unique(("keyword-chip", path.to_lowercase(), false));
        let body = Badge::new(shown).id(id).variant(craft::theme::Variant::SECONDARY).tooltip(tip).show_at(ui, rect);
        return Drawn { body, cross: None, removed: false };
    }
    // the ×: the whole end of the chip, so that it is hard to miss and easy to tell from the name. The name's button
    // spans the whole chip so that its outline holds the ×, which sits over its end (the later widget takes the press).
    let body = Rect::from_min_max(rect.min, pos2(rect.right() - CROSS_W, rect.bottom()));
    let end = Rect::from_min_max(pos2(rect.right() - CROSS_W, rect.top()), rect.max);
    let mut name = Button::new(full.clone())
        .painted(shown)
        .id(chip_id(path))
        .size(craft::theme::ControlSize::Sm)
        .align(HAlign::Start)
        .tooltip(tip)
        .show_at(ui, rect);
    // (the name answers as the part of the chip that is not the ×)
    name.response.rect = body;
    name.response.interact_rect = name.response.interact_rect.intersect(body);
    let said = crate::i18n::tr_format!("Remove “{name}”", name = full);
    let x = IconButton::new(IconSpec::svg(craft::behavior::IconId::new("close")))
        .id(cross_id(path))
        .label(said)
        .tooltip(crate::i18n::tr("Remove from Selected Photos").to_owned())
        .show_at(ui, end);
    let removed = !measuring(ui) && ui.is_enabled() && x.clicked();
    Drawn { body: name.response, cross: Some(x.response), removed }
}

/// Take the chip's keyword off the selected photos. Several photos losing it at once is said, with
/// the way back (one photo's chip going is enough); a refusal is said too. The focus on the chip goes on to the next.
pub(super) fn remove(app: &mut LightcraftApp, ctx: &egui::Context, chip: &Chip) {
    let onward = Onward::from(app, ctx, &chip.path);
    let removed = app.run("photo.setMeta", json!({"removeKeywords": [chip.path]}));
    if removed.is_ok()
        && let Some(onward) = onward
    {
        onward.leave(ctx);
    }
    match removed {
        Ok(_) if chip.have > 1 => {
            let name = chip.path.replace('|', " › ");
            app.toast_for(
                ctx,
                crate::i18n::tr_format!("Removed “{name}” from {n} photos. Edit → Undo puts it back.", name = name, n = chip.have),
                6.0,
            );
        }
        Ok(_) => {}
        Err(e) => app.toast_error(ctx, e),
    }
}

/// A chip's menu: it acts on the selected photos (deleting a keyword from the whole library is the
/// Keyword List's).
fn menu(app: &mut LightcraftApp, ui: &mut egui::Ui, chip: &Chip) {
    let item = |ui: &mut egui::Ui, id: &str, label: &str| {
        let row = MenuItem::new(label.replace('&', "&&")).id_salt(id).show(ui);
        if measuring(ui) {
            return false;
        }
        crate::widgets::register_response(format!("keywordChipMenu:{id}"), row.response.rect, &row.response);
        row.ran
    };
    if !chip.on_all() && item(ui, "add", crate::i18n::tr("Add to All Selected Photos")) {
        let _ = app.run("photo.setMeta", json!({"addKeywords": [chip.path]}));
    }
    if item(ui, "remove", crate::i18n::tr("Remove from Selected Photos")) {
        remove(app, ui.ctx(), chip);
    }
    if item(ui, "show", crate::i18n::tr("Show Photos with Keyword")) {
        crate::panels::left::browse_all_photos(app, true);
        let _ = app.run("library.filter", json!({"keyword": chip.path}));
    }
    Divider::horizontal().show(ui);
    if item(ui, "edit", crate::i18n::tr("Edit Keyword Tag…")) {
        app.ui.dialog = Some(crate::panels::keyword_list::edit_dialog(app, &chip.path));
    }
}

/// With several photos selected, how many the box's keywords are of (`keywordScope`): what a ×
/// or a keyword typed here acts on.
pub(super) fn scope(app: &mut LightcraftApp, ui: &mut egui::Ui, selection: &[PhotoId]) {
    let photos = app.caches.selected_photos(&app.session.catalog, selection);
    if photos < 2 {
        return;
    }
    let said = crate::i18n::tr_format!("Keywords of {n} selected photos", n = photos);
    let r = note(ui, said, TypeRole::Caption, Shade::Normal);
    if !measuring(ui) {
        crate::widgets::register_response("keywordScope", r.rect, &r);
    }
    ui.add_space(craft::ui::runtime::env::Env::of(ui).tokens.space.gap.row);
}

/// The selection's keywords as chips: the name (right-click for its menu), and × to take it off
/// every selected photo. One only some of them have is marked with an asterisk. Whole names, or
/// grouped by the keyword they are inside (Settings ▸ Interface). Either way a long list stops
/// after eight lines with "+N more".
pub(super) fn chip_row(app: &mut LightcraftApp, ui: &mut egui::Ui, selection: &[PhotoId]) {
    selection_chips(app, ui, selection);
    Onward::arrive(ui);
}

fn selection_chips(app: &mut LightcraftApp, ui: &mut egui::Ui, selection: &[PhotoId]) {
    let chips = app.caches.keyword_chips(&app.session.catalog, selection);
    if chips.is_empty() {
        let r = note(ui, crate::i18n::tr("No keywords yet").to_owned(), TypeRole::Body, Shade::Muted);
        if !measuring(ui) {
            crate::widgets::register_response("keywordChipsEmpty", r.rect, &r);
        }
        return;
    }
    if app.ui.settings.keyword_chips == crate::state::KeywordChips::Grouped {
        let groups = app.caches.keyword_groups(&app.session.catalog, selection);
        chip_groups(app, ui, &groups, crate::key_of(selection));
        return;
    }
    chip_paths(app, ui, &chips, crate::key_of(selection));
}

/// The whole-name box: a chip per keyword, side by side, and "+N more" where a long list stops.
/// A shortened list measures and plans only the chips that can reach its lines.
fn chip_paths(app: &mut LightcraftApp, ui: &mut egui::Ui, chips: &[Chip], selection: u64) {
    let gap = craft::ui::runtime::env::Env::of(ui).tokens.space.gap;
    let avail = ui.available_width();
    let all = app.ui.keyword_chips_all == Some(selection);
    let planned = if all { chips.len() } else { chips.len().min(measured(avail)) };
    let widths: Vec<f32> = chips.iter().take(planned).map(|c| chip_size(ui, &c.path, !c.on_all(), true, avail).1).collect();
    for (i, line) in path_lines(widths, chips.len(), avail, GAP, all).into_iter().enumerate() {
        match line {
            Line::Chips(_, row) => {
                ui.add_space(if i == 0 { 0.0 } else { gap.row });
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = GAP;
                    for c in chips.get(row).into_iter().flatten() {
                        let drawn = chip(ui, &c.path, &c.path, !c.on_all(), true, avail, chip_tip(c));
                        chip_acts(app, ui, c, drawn);
                    }
                });
            }
            Line::Heading(_) => {}
            other => more_or_fewer(app, ui, &other, selection),
        }
    }
}

/// "+N more" under a shortened list (it shows the whole list, for this selection), or "Show fewer"
/// under a list shown whole.
fn more_or_fewer(app: &mut LightcraftApp, ui: &mut egui::Ui, line: &Line, selection: u64) {
    let gap = craft::ui::runtime::env::Env::of(ui).tokens.space.gap;
    match line {
        Line::More(n) => {
            ui.add_space(gap.stack);
            let label = crate::i18n::tr_format!("+{n} more", n = n);
            let shown = Button::new(label)
                .id(egui::Id::unique(("keyword-chips-more", selection)))
                .size(craft::theme::ControlSize::Sm)
                .tooltip(crate::i18n::tr("Show every keyword of the selected photos").to_owned())
                .show(ui);
            if !measuring(ui) {
                crate::widgets::register_response("keywordChipsMore", shown.response.rect, &shown.response);
                if ui.is_enabled() && shown.clicked() {
                    app.ui.keyword_chips_all = Some(selection);
                }
            }
        }
        Line::Fewer => {
            ui.add_space(gap.stack);
            let shown = Button::new(crate::i18n::tr("Show fewer"))
                .id(egui::Id::unique(("keyword-chips-fewer", selection)))
                .size(craft::theme::ControlSize::Sm)
                .show(ui);
            if !measuring(ui) {
                crate::widgets::register_response("keywordChipsFewer", shown.response.rect, &shown.response);
                if ui.is_enabled() && shown.clicked() {
                    app.ui.keyword_chips_all = None;
                }
            }
        }
        Line::Heading(_) | Line::Chips(..) => {}
    }
}

/// One tooltip for a chip: the whole name (it may be cut short), and how many photos have it.
fn chip_tip(c: &Chip) -> String {
    let full = c.path.replace('|', " › ");
    if c.on_all() {
        full
    } else {
        let n = crate::i18n::tr_format!("On {have} of {of} selected photos", have = c.have, of = c.of);
        format!("{full}\n{n}")
    }
}

/// A drawn chip does its work: its × takes the keyword off the selected photos, its name has the
/// menu.
fn chip_acts(app: &mut LightcraftApp, ui: &mut egui::Ui, c: &Chip, drawn: Drawn) {
    if !measuring(ui) {
        Onward::saw(ui.ctx(), &c.path);
        crate::widgets::register_response(format!("keywordChip:{}", c.path), drawn.body.rect, &drawn.body);
        if !c.on_all() {
            crate::widgets::register_response(format!("keywordChipPartial:{}", c.path), drawn.body.rect, &drawn.body);
        }
        if let Some(x) = &drawn.cross {
            crate::widgets::register_response(format!("keywordChipRemove:{}", c.path), x.rect, x);
        }
    }
    if drawn.removed {
        remove(app, ui.ctx(), c);
    }
    // While photos are carried (dragged from the grid) a right-click opens nothing here.
    if measuring(ui) || (drawn.body.secondary_clicked() && crate::widgets::carrying(ui.ctx())) {
        return;
    }
    let c = c.clone();
    Menu::context(crate::i18n::tr("Keyword"), &drawn.body).id_salt(("keyword-chip-menu", c.path.to_lowercase())).show(ui, |ui, _| menu(app, ui, &c));
}

/// The grouped box: each group's parent on a line of its own, its chips under it side by side,
/// and "+N more" where a long list stops.
fn chip_groups(app: &mut LightcraftApp, ui: &mut egui::Ui, groups: &[Group], selection: u64) {
    let gap = craft::ui::runtime::env::Env::of(ui).tokens.space.gap;
    use egui::{Sense, vec2};
    let avail = ui.available_width();
    // the whole list only for the selection it was asked of
    let all = app.ui.keyword_chips_all == Some(selection);
    let limit = measured(avail);
    // the widths the lines are planned with (past what a shortened list can show: a line each)
    let mut measured = 0_usize;
    let sizes: Vec<(bool, Vec<f32>)> = groups
        .iter()
        .map(|g| {
            let widths = g
                .chips
                .iter()
                .map(|(name, c)| {
                    measured = measured.saturating_add(1);
                    if all || measured <= limit { chip_size(ui, name, !c.on_all(), true, avail).1 } else { avail }
                })
                .collect();
            (!g.parent.is_empty(), widths)
        })
        .collect();
    for (i, line) in lines(&sizes, avail, GAP, all).into_iter().enumerate() {
        match line {
            Line::Heading(g) => {
                let Some(group) = groups.get(g) else { continue };
                ui.add_space(if i == 0 { 0.0 } else { gap.item });
                let (r, _) = ui.allocate_exact_size(vec2(avail, 18.0), Sense::hover());
                // (cut short at its start, it says its whole name on hover, as a chip does)
                let full = group.parent.replace('|', " › ");
                Text::new(full).role(TypeRole::Caption).shade(Shade::Muted).elide(Elide::Start).show_at(ui, r);
                if !measuring(ui) {
                    crate::widgets::register(ui, format!("keywordGroup:{}", group.parent), r);
                }
            }
            Line::Chips(g, row) => {
                let Some(group) = groups.get(g) else { continue };
                ui.add_space(if i == 0 { 0.0 } else { gap.row });
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = GAP;
                    for (name, c) in group.chips.get(row).into_iter().flatten() {
                        let drawn = chip(ui, &c.path, name, !c.on_all(), true, avail, chip_tip(c));
                        chip_acts(app, ui, c, drawn);
                    }
                });
            }
            other => more_or_fewer(app, ui, &other, selection),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Screen readers hear a chip by its whole keyword (even when cut short on screen) and its ×
    /// as removing that keyword.
    #[test]
    fn chips_describe_themselves() {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        ctx.enable_accesskit();
        let mut found = Vec::new();
        for _ in 0..3 {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                ui.set_max_width(120.0);
                let path = "Places|Portugal|Lisbon|Belém tower";
                let _ = chip(ui, path, "Belém tower", true, true, 120.0, path.to_owned());
            });
            out.textures_delta.clear();
            if let Some(update) = out.platform_output.accesskit_update.take() {
                found = update.nodes.iter().map(|(_, n)| (format!("{:?}", n.role()), n.label().unwrap_or_default().to_string())).collect();
            }
        }
        let has = |role: &str, label: &str| found.iter().any(|(r, l)| r == role && l == label);
        assert!(has("Button", "Places › Portugal › Lisbon › Belém tower"), "{found:?}");
        assert!(has("Button", "Remove “Places › Portugal › Lisbon › Belém tower”"), "{found:?}");
    }
}
