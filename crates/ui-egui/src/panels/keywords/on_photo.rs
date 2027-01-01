//! On This Photo: the field that adds keywords, the selection's keywords as capsules, and what a capsule does. The
//! button under them opens the keywords as text in their place (`edit_text.rs`). What an image generator made the photos
//! with stands below (`made_with.rs`).

use craft::ui::contract::{Props as _, Show as _, ShowContainer as _};
use craft::ui::display::{Divider, Elide, Shade, Text};
use craft::ui::menu::{Menu, MenuItem};
use craft::ui::style::TypeRole;
use lightcraft_catalog::PhotoId;
use lightcraft_catalog::keywords::same;
use serde_json::json;

use super::add::add_field;
use super::capsule::{Capsule, Drawn, HEIGHT};
use super::edit_text::{edit_box, is_open, open_button};
use super::hold::kept_room;
use super::keys::{Part, keep_focus, saw};
use super::model::{Chip, Group, Line, is_shown, lines, measured, path_lines};
use super::{boxes, group, made_with, mouse, note};
use crate::LightcraftApp;
use crate::widgets::{measuring, text_button};

/// On This Photo: the field that adds keywords and the keywords of `selection`, which all have the keywords `have`.
/// Without a photo it says what to do.
pub(super) fn show(app: &mut LightcraftApp, ui: &mut egui::Ui, selection: &[PhotoId], have: &[String]) {
    boxes::framed(ui, |ui| {
        title(app, ui, selection);
        boxes::contents(ui, |ui| {
            let room = kept_room(ui.ctx(), app.session.library_generation(), !selection.is_empty());
            if selection.is_empty() {
                note(ui, crate::i18n::tr("Select photos to give them keywords.").to_owned(), TypeRole::Body, Shade::Muted);
                ui.add_space(room);
                return;
            }
            let gap = craft::ui::runtime::env::Env::of(ui).tokens.space.gap;
            add_field(app, ui, selection, have);
            ui.add_space(gap.item);
            if is_open(ui.ctx()) {
                edit_box(app, ui, selection);
            } else {
                chip_row(app, ui, selection);
                ui.add_space(gap.item);
                open_button(app, ui, selection);
            }
            made_with::show(app, ui, selection);
            ui.add_space(room);
        });
    });
}

/// The box's title (`keywordScope`): how many photos a click in the panel changes, those in a closed stack too, which
/// its tooltip then says.
fn title(app: &mut LightcraftApp, ui: &mut egui::Ui, selection: &[PhotoId]) {
    let said = match app.caches.selected_photos(&app.session.catalog, selection) {
        0 => crate::i18n::tr("On the Selected Photos").to_owned(),
        1 => crate::i18n::tr("On This Photo").to_owned(),
        n => crate::i18n::tr_format!("On {n} Selected Photos", n = n),
    };
    let stacked = selection.len() > app.session.selected_shown().len();
    let tip = stacked.then(|| crate::i18n::tr("The photos in a closed stack count too: a click changes them all."));
    let r = boxes::plain_title(ui, &said, tip);
    if !measuring(ui) {
        crate::widgets::register_response("keywordScope", r.rect, &r);
    }
}

/// Capsules on a line are this far apart.
pub(super) const GAP: f32 = 6.0;

/// The capsule of `c`, which shows `name` of it (its path, or what the grouped box shows of it) in a row `row_w` wide.
fn capsule(ui: &egui::Ui, c: &Chip, name: &str, row_w: f32) -> Capsule {
    let count = (!c.on_all()).then(|| crate::i18n::tr_format!("{have} of {of}", have = c.have, of = c.of));
    Capsule::new(ui, name, count.as_deref(), row_w)
}

/// The id of the name of the keyword `path`.
pub(super) fn chip_id(path: &str) -> egui::Id {
    egui::Id::unique(("keyword-chip", path.to_lowercase(), true))
}

/// The id of the × of the keyword `path`.
pub(super) fn cross_id(path: &str) -> egui::Id {
    chip_id(path).with("remove")
}

/// Take the chip's keyword off the selected photos; the focus, if it is on the chip, goes on to the next ([`keep_focus`]).
/// A key that did it is used up until it goes up: held, it would do the same to the next one. The command says what it did
/// itself (`app::cull_toast`); a refusal is said here.
pub(super) fn remove(app: &mut LightcraftApp, ctx: &egui::Context, chip: &Chip) {
    crate::shortcuts::use_up_held_keys(ctx);
    if let Err(e) = app.run("photo.setMeta", json!({"removeKeywords": [chip.path]})) {
        app.toast_error(ctx, e);
    }
}

/// All Photos, filtered on the keyword `path`.
pub(super) fn show_photos(app: &mut LightcraftApp, path: &str) {
    crate::panels::left::browse_all_photos(app, true);
    let _ = app.run("library.filter", json!({"keyword": path}));
}

/// A chip's menu: it acts on the selected photos (deleting a keyword from the whole library is
/// All Keywords').
fn menu(app: &mut LightcraftApp, ui: &mut egui::Ui, chip: &Chip) {
    let item = |ui: &mut egui::Ui, id: &str, label: &str| {
        let row = MenuItem::new(label.replace('&', "&&")).id_salt(id).show(ui);
        if measuring(ui) {
            return false;
        }
        crate::widgets::register_response(format!("keywordChipMenu:{id}"), row.response.rect, &row.response);
        if row.ran {
            // (the menu gives the focus back to the name, which a held key would press again)
            crate::shortcuts::use_up_held_keys(ui.ctx());
        }
        row.ran
    };
    if !chip.on_all() && item(ui, "add", crate::i18n::tr("Add to All Selected Photos")) {
        let _ = app.run("photo.setMeta", json!({"addKeywords": [chip.path]}));
    }
    if item(ui, "remove", crate::i18n::tr("Remove from Selected Photos")) {
        remove(app, ui.ctx(), chip);
    }
    if item(ui, "show", crate::i18n::tr("Show Photos with Keyword")) {
        show_photos(app, &chip.path);
    }
    Divider::horizontal().show(ui);
    if item(ui, "edit", crate::i18n::tr("Edit Keyword…")) {
        app.ui.dialog = Some(crate::panels::keyword_list::edit_dialog(app, &chip.path));
    }
}

/// The selection's own keywords as capsules (Made with has the others): the name opens the keyword's menu, and × takes it
/// off every selected photo. One only some of them have says how many. Whole names, or grouped by the keyword they are
/// inside (Settings ▸ Interface). Either way a long list stops after eight lines with "Show N More", and opens by itself when a keyword just added
/// would be hidden.
fn chip_row(app: &mut LightcraftApp, ui: &mut egui::Ui, selection: &[PhotoId]) {
    selection_chips(app, ui, selection);
    keep_focus(app, ui, selection, &[Part::Name, Part::Cross]);
}

fn selection_chips(app: &mut LightcraftApp, ui: &mut egui::Ui, selection: &[PhotoId]) {
    let with = app.caches.made_with(&app.session.catalog, selection);
    let chips = &with.own;
    if chips.is_empty() {
        let r = note(ui, crate::i18n::tr("No keywords yet").to_owned(), TypeRole::Body, Shade::Muted);
        if !measuring(ui) {
            crate::widgets::register_response("keywordChipsEmpty", r.rect, &r);
        }
        return;
    }
    if app.ui.settings.keyword_chips == crate::state::KeywordChips::Grouped {
        let groups = app.caches.keyword_groups(&app.session.catalog, selection);
        let selection = app.caches.selection_key(selection);
        chip_groups(app, ui, &groups, selection);
        return;
    }
    let selection = app.caches.selection_key(selection);
    chip_paths(app, ui, chips, selection);
}

/// The keywords the last command added to photos of the selection: its list opens when one would be hidden.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JustAdded {
    /// The selection they were added to, as [`crate::state::UiState::keyword_chips_all`] names it.
    selection: u64,
    keywords: Vec<String>,
}

/// The selection's keywords before a command that may add some: [`note_added`] compares them with those after it.
pub(crate) struct Before {
    selection: u64,
    chips: std::sync::Arc<Vec<Chip>>,
}

/// Reads the selection's keywords before the command `id` runs, when it is one that may add some. What it adds is read from
/// the photos afterwards, because not every such command answers with it (a paste, a metadata preset). A `photo.setMeta`
/// that gives a photo's whole list adds to none.
pub(crate) fn before_adding(app: &mut LightcraftApp, id: &str, params: &serde_json::Value) -> Option<Before> {
    let adds = match id {
        "photo.setMeta" => params.get("addKeywords").is_some() && params.get("keywords").is_none(),
        "photo.pasteMetadata" | "metadata.applyPreset" | "keyword.toggleFromSet" | "keyword.toggleShortcut" | "keyword.create" => true,
        _ => false,
    };
    if !adds {
        return None;
    }
    let selection = app.session.selected();
    Some(Before { selection: app.caches.selection_key(&selection), chips: app.caches.keyword_chips(&app.session.catalog, &selection) })
}

/// Notes the keywords that more photos of the selection have than `before` the command, if it is still the same selection.
pub(crate) fn note_added(app: &mut LightcraftApp, before: &Before) {
    let selection = app.session.selected();
    if app.caches.selection_key(&selection) != before.selection {
        return;
    }
    let had: std::collections::HashMap<String, usize> = before.chips.iter().map(|c| (c.path.to_lowercase(), c.have)).collect();
    let now = app.caches.keyword_chips(&app.session.catalog, &selection);
    let gained = now.iter().filter(|c| had.get(&c.path.to_lowercase()).is_none_or(|had| c.have > *had));
    let keywords: Vec<String> = gained.map(|c| c.path.clone()).collect();
    if !keywords.is_empty() {
        app.ui.keywords_just_added = Some(JustAdded { selection: before.selection, keywords });
    }
}

/// Whether a shortened list, which leaves out the keywords that `hides` answers for, opens by itself because one just
/// added to the `selection` is among them. It stays open for the selection then, as after a click on Show N More.
fn opens_itself(app: &mut LightcraftApp, ui: &egui::Ui, selection: u64, hides: impl Fn(&str) -> bool) -> bool {
    let added = if measuring(ui) { app.ui.keywords_just_added.clone() } else { app.ui.keywords_just_added.take() };
    let opens = added.is_some_and(|added| added.selection == selection && added.keywords.iter().any(|k| hides(k)));
    if opens && !measuring(ui) {
        app.ui.keyword_chips_all = Some(selection);
    }
    opens
}

/// The lines of the whole-name box in rows `avail` wide. A shortened list measures and plans only the capsules that can
/// reach its lines.
fn plan_paths(ui: &egui::Ui, chips: &[Chip], avail: f32, all: bool) -> Vec<Line> {
    let planned = if all { chips.len() } else { chips.len().min(measured(avail)) };
    let widths: Vec<f32> = chips.iter().take(planned).map(|c| capsule(ui, c, &c.path, avail).width).collect();
    path_lines(widths, chips.len(), avail, GAP, all)
}

/// The whole-name box: a capsule per keyword, side by side, and "Show N More" where a long list stops.
fn chip_paths(app: &mut LightcraftApp, ui: &mut egui::Ui, chips: &[Chip], selection: u64) {
    let gap = craft::ui::runtime::env::Env::of(ui).tokens.space.gap;
    let avail = ui.available_width();
    let mut lines = plan_paths(ui, chips, avail, app.ui.keyword_chips_all == Some(selection));
    let hides = |k: &str| chips.iter().position(|c| same(&c.path, k)).is_some_and(|at| !is_shown(&lines, 0, at));
    if opens_itself(app, ui, selection, hides) {
        lines = plan_paths(ui, chips, avail, true);
    }
    let mut placed = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        if let Line::Chips(_, row) = line {
            ui.add_space(if i == 0 { 0.0 } else { gap.row });
            place(ui, chips.get(row.clone()).into_iter().flatten().map(|c| (c.path.as_str(), c)), avail, &mut placed);
        }
    }
    show_placed(app, ui, &placed);
    if let Some(last) = lines.last() {
        more_or_fewer(app, ui, last, selection);
    }
}

/// A capsule with its place in the box.
struct Placed<'a> {
    chip: &'a Chip,
    capsule: Capsule,
    at: egui::Rect,
}

/// Takes the room of a line of capsules, each with what it shows of its keyword, in a row `avail` wide.
fn place<'a>(ui: &mut egui::Ui, line: impl Iterator<Item = (&'a str, &'a Chip)>, avail: f32, placed: &mut Vec<Placed<'a>>) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = GAP;
        for (name, chip) in line {
            let capsule = capsule(ui, chip, name, avail);
            let (_, at) = ui.allocate_space(egui::vec2(capsule.width, HEIGHT));
            placed.push(Placed { chip, capsule, at });
        }
    });
}

/// Shows the capsules where they were placed, all in one group for the keyboard, and does their work.
fn show_placed(app: &mut LightcraftApp, ui: &mut egui::Ui, placed: &[Placed<'_>]) {
    let Some(around) = placed.iter().map(|p| p.at).reduce(|a, b| a.union(b)) else { return };
    let name = ("applied", crate::i18n::tr("Keywords of the selected photos"));
    let drawn = group::show_at(ui, around, name, |ui, members| {
        placed.iter().map(|p| p.capsule.show(ui, p.at, members, &p.chip.path, told(p.chip))).collect::<Vec<_>>()
    });
    if measuring(ui) {
        return;
    }
    for (p, drawn) in placed.iter().zip(drawn.unwrap_or_default()) {
        act(app, ui, p.chip, &drawn);
    }
}

/// "Show N More" under a shortened list (it shows the whole list, for this selection), or "Show Fewer"
/// under a list shown whole. The two are one button, so the keyboard focus stays on it.
fn more_or_fewer(app: &mut LightcraftApp, ui: &mut egui::Ui, line: &Line, selection: u64) {
    let (widget, more, tip) = match line {
        Line::More(n) => ("keywordChipsMore", Some(*n), Some(crate::i18n::tr("Show every keyword of the selected photos"))),
        Line::Fewer => ("keywordChipsFewer", None, None),
        Line::Heading(_) | Line::Chips(..) => return,
    };
    ui.add_space(craft::ui::runtime::env::Env::of(ui).tokens.space.gap.stack);
    if fold_button(ui, "keywordChipsAll", widget, more, tip) {
        app.ui.keyword_chips_all = more.map(|_| selection);
    }
}

/// The button `id` under a list that stops before its end: "Show N More" with so many left `more`, "Show Fewer" under one
/// shown whole. `widget` names it for automation. True when it is clicked.
pub(super) fn fold_button(ui: &mut egui::Ui, id: &str, widget: &str, more: Option<usize>, tip: Option<&str>) -> bool {
    let label = more.map_or_else(|| crate::i18n::tr("Show Fewer").to_owned(), |n| crate::i18n::tr_format!("Show {n} More", n = n));
    let mut shown = text_button(ui, id, &label, false);
    if let Some(tip) = tip {
        shown = shown.on_hover_text(tip);
    }
    if measuring(ui) {
        return false;
    }
    crate::widgets::register_response(widget, shown.response.rect, &shown.response);
    let clicked = ui.is_enabled() && shown.clicked() && mouse::once(&shown.response);
    if clicked {
        // (held down, the key would show and leave them out over and over)
        crate::shortcuts::use_up_held_keys(ui.ctx());
    }
    clicked
}

/// The tooltip of the capsule of `c`, the whole name, which may be cut short, and how many photos have it; and that count
/// for a screen reader.
fn told(c: &Chip) -> (String, Option<String>) {
    let count = (!c.on_all()).then(|| crate::i18n::tr_format!("On {have} of {of} selected photos", have = c.have, of = c.of));
    let full = c.path.replace('|', " › ");
    let tip = count.as_ref().map_or_else(|| full.clone(), |count| format!("{full}\n{count}"));
    (tip, count)
}

/// Does the work of the drawn capsule of `c`: × takes the keyword off the selected photos, and a click on the name opens
/// its menu, as a right-click, Shift+F10 and the Menu key do.
fn act(app: &mut LightcraftApp, ui: &mut egui::Ui, c: &Chip, drawn: &Drawn) {
    register(ui, c, drawn);
    // (the next keyword comes under the pointer: the second press of a double-click leaves it alone)
    if drawn.removed && mouse::once(&drawn.cross) {
        remove(app, ui.ctx(), c);
    }
    if drawn.opened {
        mouse::click(&drawn.body);
        // (a held key would go on to run the menu's first row)
        crate::shortcuts::use_up_held_keys(ui.ctx());
    }
    // While photos are carried (dragged from the grid) a right-click opens nothing here.
    if drawn.body.secondary_clicked() && crate::widgets::carrying(ui.ctx()) {
        return;
    }
    Menu::context(crate::i18n::tr("Keyword"), &drawn.body)
        .opened_by(&drawn.body, mouse::opens_menu(&drawn.body))
        .id_salt(("keyword-chip-menu", c.path.to_lowercase()))
        .show(ui, |ui, _| menu(app, ui, c));
}

/// Gives the parts of a drawn capsule their names for automation.
fn register(ui: &egui::Ui, c: &Chip, drawn: &Drawn) {
    saw(ui.ctx(), Part::Name, &c.path);
    saw(ui.ctx(), Part::Cross, &c.path);
    crate::widgets::register_response(format!("keywordChip:{}", c.path), drawn.body.rect, &drawn.body);
    if !c.on_all() {
        crate::widgets::register_response(format!("keywordChipPartial:{}", c.path), drawn.body.rect, &drawn.body);
    }
    crate::widgets::register_response(format!("keywordChipRemove:{}", c.path), drawn.cross.rect, &drawn.cross);
}

/// The lines of the grouped box in rows `avail` wide. A shortened list measures only the capsules that can reach its lines
/// and plans a line for each of the others.
fn plan_groups(ui: &egui::Ui, groups: &[Group], avail: f32, all: bool) -> Vec<Line> {
    let limit = if all { usize::MAX } else { measured(avail) };
    let mut planned = 0_usize;
    let sizes: Vec<(bool, Vec<f32>)> = groups
        .iter()
        .map(|g| {
            let widths = g.chips.iter().map(|(name, c)| {
                planned = planned.saturating_add(1);
                if planned <= limit { capsule(ui, c, name, avail).width } else { avail }
            });
            (!g.parent.is_empty(), widths.collect())
        })
        .collect();
    lines(&sizes, avail, GAP, all)
}

/// The grouped box: each group's parent on a line of its own, its capsules under it side by side,
/// and "Show N More" where a long list stops.
fn chip_groups(app: &mut LightcraftApp, ui: &mut egui::Ui, groups: &[Group], selection: u64) {
    let gap = craft::ui::runtime::env::Env::of(ui).tokens.space.gap;
    use egui::{Sense, vec2};
    let avail = ui.available_width();
    let mut lines = plan_groups(ui, groups, avail, app.ui.keyword_chips_all == Some(selection));
    let hides = |k: &str| {
        let place = |(g, group): (usize, &Group)| group.chips.iter().position(|(_, c)| same(&c.path, k)).map(|at| (g, at));
        groups.iter().enumerate().find_map(place).is_some_and(|(g, at)| !is_shown(&lines, g, at))
    };
    if opens_itself(app, ui, selection, hides) {
        lines = plan_groups(ui, groups, avail, true);
    }
    let mut placed = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        match line {
            Line::Heading(g) => {
                let Some(group) = groups.get(*g) else { continue };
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
                let Some(group) = groups.get(*g) else { continue };
                ui.add_space(if i == 0 { 0.0 } else { gap.row });
                place(ui, group.chips.get(row.clone()).into_iter().flatten().map(|(name, c)| (name.as_str(), c)), avail, &mut placed);
            }
            Line::More(_) | Line::Fewer => {}
        }
    }
    show_placed(app, ui, &placed);
    if let Some(last) = lines.last() {
        more_or_fewer(app, ui, last, selection);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Screen readers hear a capsule by its keyword's own name first and then where it is (even when cut short on
    /// screen), and its × as removing that keyword.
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
                let (_, at) = ui.allocate_space(egui::vec2(120.0, HEIGHT));
                let mut members = group::Members::default();
                let _ = Capsule::new(ui, "Belém tower", Some("1 of 2"), 120.0).show(ui, at, &mut members, path, (path.to_owned(), None));
            });
            out.textures_delta.clear();
            if let Some(update) = out.platform_output.accesskit_update.take() {
                found = update.nodes.iter().map(|(_, n)| (format!("{:?}", n.role()), n.label().unwrap_or_default().to_string())).collect();
            }
        }
        let has = |role: &str, label: &str| found.iter().any(|(r, l)| r == role && l == label);
        assert!(has("Button", "Belém tower, in Places, Portugal, Lisbon"), "{found:?}");
        assert!(has("Button", "Remove “Belém tower, in Places, Portugal, Lisbon”"), "{found:?}");
    }
}
