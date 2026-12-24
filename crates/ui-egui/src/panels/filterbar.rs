//! The library filter bar above the grid: rating (≥ / = / ≤), flags, colour labels, kind,
//! edited state and camera / lens / keyword / people pickers — every control drives `library.filter`.
//! "Save as Smart Album…" keeps the current view as a live album; "Clear" resets the filter.

#[cfg(test)]
#[path = "filterbar_actions_external155_tests.rs"]
mod actions_external155_tests;
#[cfg(test)]
mod sdk_tests;
#[cfg(test)]
mod tests;
pub(crate) mod timeline;

use craft::ui::buttons::{Button, ToggleButton};
use craft::ui::contract::{Bind, Props as _, Show as _, ShowContainer as _, Trigger};
use craft::ui::controls::disclosure::DisclosureGlyph;
use craft::ui::display::{Shade, Text};
use craft::ui::menu::{Menu, MenuItem};
use craft::ui::primitives::IconSpec;
use craft::ui::style::TypeRole;
use egui::{Color32, Rect, Sense, Stroke, vec2};
use lightcraft_catalog::{ColorLabel, Flag, MediaKind, PersonId, PersonRef, RatingOp};
use serde_json::{Value, json};

use crate::LightcraftApp;
use crate::icons::{Icon, paint};
use crate::theme::Tokens;
use crate::widgets::register;

pub const HEIGHT: f32 = 40.0;
/// Bar width (points) below which the controls take two rows: one row needs 1672 with the default labels, and the people
/// picker's room beside them.
const WIDE: f32 = 2060.0;
/// Bar width below which Missing, the save and clear buttons and the presets take a row of their own, below the other pickers.
const NARROW: f32 = 800.0;
/// What the LoRA picker adds to both, with the strengths of a chosen one.
const LORA_WIDE: f32 = 260.0;

/// Colour-label swatches (UI colours, our own choice).
pub use crate::theme::label_color;

fn filter(app: &mut LightcraftApp, patch: Value) {
    let _ = app.run("library.filter", patch);
}

/// Whether this pass draws nothing the user can reach: a sizing or measuring run publishes no
/// automation names and runs no command.
pub(crate) fn measuring(ui: &egui::Ui) -> bool {
    ui.is_sizing_pass() || craft::ui::runtime::measure::active(ui.ctx())
}

/// A small label before a group of controls.
fn caption(ui: &mut egui::Ui, text: &str) {
    Text::new(crate::i18n::tr(text).to_owned()).role(TypeRole::Caption).shade(Shade::Muted).show(ui);
}

/// What a filter toggle shows: one of the app's icons (in its own ink when `tint` is not
/// transparent, else the framework button's), or a colour-label swatch.
#[derive(craft::ui::contract::MemoProps)]
enum FilterGlyph {
    Icon { icon: Icon, tint: Color32 },
    Swatch(Color32),
}

impl craft::ui::primitives::Glyph for FilterGlyph {
    fn paint(&self, painter: &egui::Painter, _: &craft::ui::style::UiTokens, rect: Rect, color: Color32, _: bool) {
        match self {
            FilterGlyph::Icon { icon, tint } => {
                let ink = if *tint == Color32::TRANSPARENT { color } else { *tint };
                paint(painter, Rect::from_center_size(rect.center(), vec2(16.0, 16.0)), *icon, ink);
            }
            FilterGlyph::Swatch(swatch) => {
                painter.circle_filled(rect.center(), 5.5, *swatch);
            }
        }
    }
}

/// A square toggle with an icon or a colour swatch: the framework's icon-only toggle button,
/// published as `filter:<id>`. True when this pass switched it.
fn toggle(ui: &mut egui::Ui, id: &str, on: bool, tip: &str, glyph: FilterGlyph) -> bool {
    let label = crate::i18n::tr(tip).to_owned();
    let out = ToggleButton::new(label.clone(), Bind::given(on))
        .id(egui::Id::unique(("filter-toggle", id)))
        .icon(IconSpec::glyph(&glyph))
        .icon_only()
        .tooltip(label)
        .show(ui);
    if measuring(ui) {
        return false;
    }
    crate::widgets::register_response(format!("filter:{id}"), out.response.rect, &out.response);
    ui.is_enabled() && out.events.committed().is_some()
}

/// A dropdown face: the framework push button showing `text` and the menu chevron, lit while its
/// filter `active`, published as `dropdown:<id>`. The caller hangs a framework menu from the
/// returned response.
pub(crate) fn dropdown_face(ui: &mut egui::Ui, id: &str, text: &str, active: bool) -> egui::Response {
    let shown = Button::new(text.to_owned())
        .id(egui::Id::unique(("filter-dropdown", id)))
        .size(craft::theme::ControlSize::Sm)
        .variant(craft::theme::Variant::GHOST)
        .selected(active)
        .trailing_icon(DisclosureGlyph::dropdown())
        .show(ui);
    if !measuring(ui) {
        crate::widgets::register_response(format!("dropdown:{id}"), shown.response.rect, &shown.response);
    }
    shown.response
}

/// Before a dropdown's menu is shown: remember that a press on its opener (rather than a key) opens it.
fn note_opening(ui: &egui::Ui, opener: &egui::Response) {
    if ui.input(|i| i.pointer.any_pressed()) && opener.contains_pointer() {
        ui.data_mut(|d| d.insert_temp(opener.id.with("lc-menu-by-pointer"), true));
    }
}

/// When a dropdown's menu closes: one the pointer opened gives the keyboard back to the grid, so its shortcuts
/// keep working, even when the framework returns the focus to the opener a few frames after the close; one a key
/// opened leaves the focus on its opener, where the framework returns it.
fn menu_closed(ui: &egui::Ui, opener: &egui::Response, closed: bool) {
    let by_pointer = opener.id.with("lc-menu-by-pointer");
    let release = opener.id.with("lc-menu-release");
    let pass = ui.ctx().cumulative_pass_nr();
    if closed {
        if ui.data(|d| d.get_temp::<bool>(by_pointer)).unwrap_or(false) {
            ui.data_mut(|d| d.insert_temp(release, pass));
        }
        ui.data_mut(|d| d.remove::<bool>(by_pointer));
    }
    let Some(since) = ui.data(|d| d.get_temp::<u64>(release)) else { return };
    if let Some(rec) = craft::ui::runtime::focus::focused_rec(ui.ctx()).filter(|rec| rec.stop.id == opener.id) {
        ui.memory_mut(|m| m.surrender_focus(rec.stop.root));
        ui.data_mut(|d| d.remove::<u64>(release));
    } else if pass.saturating_sub(since) > 60 {
        ui.data_mut(|d| d.remove::<u64>(release));
    }
}

/// One row of a value menu: radio-marked while `checked`, the lead when the menu opens. `caption` is
/// shown as it is (it may be a user's keyword or camera name). True when the row ran.
pub(crate) fn value_row(ui: &mut egui::Ui, salt: impl egui::AsIdSalt, caption: &str, checked: bool) -> bool {
    let row = MenuItem::new(caption.replace('&', "&&")).id_salt(salt).entry_checked(checked);
    let row = if checked { row.default_stop() } else { row };
    let out = row.show(ui);
    !measuring(ui) && out.ran
}

/// A dropdown showing `current`; `items` are (label, filter patch, selected).
fn picker(app: &mut LightcraftApp, ui: &mut egui::Ui, id: &str, current: &str, active: bool, items: Vec<(String, Value, bool)>) {
    let user_names = matches!(id, "camera" | "lens" | "keyword" | "lora" | "filmStock" | "filmCamera" | "filmLens");
    let shown = if active && user_names {
        current.to_owned()
    } else if active && id == "missing" {
        crate::i18n::tr_format!("Missing {field}", field = crate::i18n::tr(current))
    } else {
        crate::i18n::tr(current).to_owned()
    };
    let face = dropdown_face(ui, &format!("filter-{id}"), &shown, active);
    let mut chosen = None;
    // A measuring or sizing run shows no layer: its rows would claim the menu's ids a second time in the pass.
    if measuring(ui) {
        return;
    }
    note_opening(ui, &face);
    let menu = Menu::new(shown).id_salt(("filter-menu", id)).values().opened_by(&face, Trigger::Click).show(ui, |ui, _| {
        for (label, patch, sel) in &items {
            // a camera, lens or keyword the library names is data; the "Any …" row is a built-in label
            let literal = user_names && patch.get(id).is_some_and(|value| !value.is_null());
            let caption = if literal { label.clone() } else { crate::i18n::tr(label).to_owned() };
            if value_row(ui, (id, label.as_str()), &caption, *sel) {
                chosen = Some(patch.clone());
            }
        }
    });
    menu_closed(ui, &face, menu.output.closed.is_some());
    if let Some(p) = chosen {
        filter(app, p);
    }
}

/// The LoRA dropdown and, with one chosen, the lowest and highest strength to show (empty: any).
fn lora_picker(app: &mut LightcraftApp, ui: &mut egui::Ui, current: Option<&lightcraft_catalog::LoraFilter>, names: Vec<String>) {
    let mut items = vec![("Any LoRA".to_string(), json!({"lora": Value::Null}), current.is_none())];
    items.extend(names.into_iter().map(|n| {
        let on = current.is_some_and(|c| c.name.to_lowercase() == n.to_lowercase());
        // another LoRA starts without the last one's range
        (n.clone(), json!({"lora": {"name": n, "min": null, "max": null}}), on)
    }));
    let shown = current.map_or("LoRA", |c| c.name.as_str());
    picker(app, ui, "lora", &cut(shown), current.is_some(), items);
    let Some(current) = current else { return };
    for (key, hint, name, value) in [("min", "from", "Lowest strength", current.min), ("max", "to", "Highest strength", current.max)] {
        let stored = value.map(|v| v.to_string()).unwrap_or_default();
        let draft = egui::Id::unique(("filter-lora", key));
        // what is being typed, until it is entered; a filter changed elsewhere shows at once
        let typed = ui.data(|d| d.get_temp::<(String, String)>(draft)).filter(|(from, _)| *from == stored);
        let mut text = typed.map_or_else(|| stored.clone(), |(_, text)| text);
        let r = crate::text_field::TextField::singleline(&format!("field:loraStrength:{key}"), &mut text)
            .hint(crate::i18n::tr(hint))
            .label(crate::i18n::tr(name))
            .width(46.0)
            .show(ui);
        if measuring(ui) {
            continue;
        }
        if r.committed() && text.trim() != stored {
            ui.data_mut(|d| d.remove::<(String, String)>(draft));
            let number = text.trim().replace(',', ".").parse::<f64>().ok().filter(|n| n.is_finite());
            // (text that is no number goes back to what is filtered)
            if number.is_some() || text.trim().is_empty() {
                filter(app, json!({"lora": {key: number}}));
            }
        } else {
            ui.data_mut(|d| d.insert_temp(draft, (stored, text)));
        }
    }
}

/// Filter by exactly these people: photos with any of them, or (`all`) with all of them. None: everyone's.
pub(crate) fn filter_people(app: &mut LightcraftApp, people: &[PersonRef], all: bool) {
    let params = json!({"person": Value::Null, "peopleAll": all});
    let params = crate::held_person::with_people(&app.session.catalog, params, people, "personIds", "people");
    filter(app, params);
}

/// Add `person` to the people the filter asks for, or take them out; any or all of them stays as it was.
pub(crate) fn toggle_person(app: &mut LightcraftApp, person: PersonId) {
    let (f, cat) = (&app.session.filter, &app.session.catalog);
    let mut people = f.people_asked().to_vec();
    if f.asks_for(cat, person) {
        people.retain(|who| cat.person_meant(who) != Some(person));
    } else {
        people.push(person.into());
    }
    let all = f.people_all;
    filter_people(app, &people, all);
}

/// The People dropdown: everyone named in the library, to tick one or more of (the menu stays open for it), and with
/// several ticked whether a photo needs any or all of them. Unnamed Faces keeps the photos with a face nobody is named
/// on, and Suspected Face Mistakes those with a named face that is probably wrong, alone or together with the people ticked.
fn people_picker(app: &mut LightcraftApp, ui: &mut egui::Ui) {
    let people = app.caches.people_by_name(&app.session.catalog);
    let f = &app.session.filter;
    let chosen = f.people_shown(&app.session.catalog);
    let (all, several, unnamed, suspect) = (f.people_all, f.people.len() > 1, f.unnamed_faces, f.suspect_faces);
    let joined = chosen.join(&format!(" {} ", if all { crate::i18n::tr("and") } else { crate::i18n::tr("or") }));
    let shown = match (chosen.is_empty(), unnamed) {
        (false, _) => cut(&joined),
        (true, true) => crate::i18n::tr("Unnamed Faces").to_string(),
        (true, false) if suspect => cut(crate::i18n::tr("Suspected Face Mistakes")),
        (true, false) => crate::i18n::tr("People").to_string(),
    };
    let face = dropdown_face(ui, "filter-people", &shown, unnamed || suspect || !chosen.is_empty());
    if measuring(ui) {
        return;
    }
    let mut action: Option<Box<dyn FnOnce(&mut LightcraftApp)>> = None;
    note_opening(ui, &face);
    let menu = Menu::new(crate::i18n::tr("People")).id_salt("filter-people-menu").opened_by(&face, Trigger::Click).show(ui, |ui, _| {
        let row = |ui: &mut egui::Ui, widget: String, item: MenuItem<'_>| {
            let out = item.id_salt(widget.clone()).show(ui);
            if measuring(ui) {
                return false;
            }
            crate::widgets::register_response(widget, out.response.rect, &out.response);
            out.ran
        };
        if row(ui, "filter:people-none".into(), MenuItem::new(crate::i18n::tr("Anyone")).radio_mark(chosen.is_empty() && !unnamed && !suspect)) {
            // everything this menu filters by
            let none = json!({"person": Value::Null, "people": [], "peopleAll": false, "unnamedFaces": false, "suspectFaces": false});
            action = Some(Box::new(|app| filter(app, none)));
        }
        for (widget, label, value) in [("any", "Any of Them", false), ("all", "All of Them", true)] {
            let item = MenuItem::new(crate::i18n::tr(label)).radio_mark(several && all == value).enabled(several).keep_open(true);
            if row(ui, format!("filter:people-{widget}"), item) && several {
                let asked = f.people_asked().to_vec();
                action = Some(Box::new(move |app| filter_people(app, &asked, value)));
            }
        }
        craft::ui::display::Divider::horizontal().show(ui);
        let item = MenuItem::new(crate::i18n::tr("Unnamed Faces")).check(unnamed).keep_open(true);
        if row(ui, "filter:people-unnamed".into(), item) {
            action = Some(Box::new(move |app| filter(app, json!({"unnamedFaces": !unnamed}))));
        }
        let tip = crate::i18n::tr(
            "Photos with a named face that probably has the wrong name or a badly placed box. Finds some mistakes, not all. Needs face recognition.",
        );
        let item = MenuItem::new(crate::i18n::tr("Suspected Face Mistakes")).check(suspect).tooltip(tip.to_owned()).keep_open(true);
        if row(ui, "filter:people-suspect".into(), item) {
            action = Some(Box::new(move |app| filter(app, json!({"suspectFaces": !suspect}))));
        }
        craft::ui::display::Divider::horizontal().show(ui);
        if people.is_empty() {
            MenuItem::heading(crate::i18n::tr("No named people yet")).show(ui);
        }
        for (person, name, _) in people.iter() {
            // (a name is the user's: shown as written, never read for a mnemonic marker)
            let ticked = f.asks_for(&app.session.catalog, *person);
            let item = MenuItem::new(name.replace('&', "&&")).check(ticked).keep_open(true);
            if row(ui, format!("filter:person-{name}"), item) {
                let person = *person;
                action = Some(Box::new(move |app| toggle_person(app, person)));
            }
        }
    });
    menu_closed(ui, &face, menu.output.closed.is_some());
    if let Some(act) = action {
        act(app);
    }
}

/// A dropdown's value, cut where it would take too much of the bar.
fn cut(shown: &str) -> String {
    if shown.chars().count() > 22 { format!("{}…", shown.chars().take(21).collect::<String>()) } else { shown.to_string() }
}

/// The media-kind dropdown: a framework menu of radio rows from the framework button that opens it.
fn kind_picker(app: &mut LightcraftApp, ui: &mut egui::Ui) {
    let choices = [
        ("all", "All types"),
        ("image", "Photos"),
        ("raw", "Raw"),
        ("video", "Videos"),
        ("hdr", "HDR"),
        ("panorama", "Panoramas"),
        ("hdrPanorama", "HDR Panoramas"),
    ];
    let f = &app.session.filter;
    let current = f.merged.clone().unwrap_or_else(|| {
        match f.kind {
            None => "all",
            Some(MediaKind::Image) => "image",
            Some(MediaKind::Raw) => "raw",
            Some(MediaKind::Video) => "video",
        }
        .to_string()
    });
    let shown = choices.iter().find(|(value, _)| *value == current).map_or("Merged", |(_, label)| *label);
    let active = f.kind.is_some() || f.merged.is_some();
    let opener = dropdown_face(ui, "filter-kind", crate::i18n::tr(shown), active);
    if measuring(ui) {
        return;
    }
    let mut chosen = None;
    note_opening(ui, &opener);
    let menu = Menu::new(crate::i18n::tr("Type")).id_salt("filter-kind-menu").values().opened_by(&opener, Trigger::Click).show(ui, |ui, _| {
        for (value, label) in choices {
            let item = MenuItem::new(crate::i18n::tr(label).replace('&', "&&")).id_salt(value).entry_checked(value == current);
            let item = if value == current { item.default_stop() } else { item };
            let out = item.show(ui);
            if !measuring(ui) {
                crate::widgets::register_response(format!("filter:kind-{value}"), out.response.rect, &out.response);
                if out.ran {
                    chosen = Some(value);
                }
            }
        }
    });
    menu_closed(ui, &opener, menu.output.closed.is_some());
    if !measuring(ui)
        && ui.is_enabled()
        && let Some(value) = chosen
    {
        let patch = match value {
            "all" => json!({"kind": null, "merged": null}),
            "image" | "raw" | "video" => json!({"kind": value, "merged": null}),
            "hdr" | "panorama" | "hdrPanorama" => json!({"kind": null, "merged": value}),
            _ => return,
        };
        filter(app, patch);
    }
}

/// Framework buttons own both pointer and keyboard activation; sizing must not publish targets or run actions.
fn filter_action(ui: &mut egui::Ui, widget: &str, label: &str, enabled: bool) -> bool {
    let enabled = enabled && ui.is_enabled();
    let shown = Button::new(crate::i18n::tr(label).to_owned())
        .id(egui::Id::unique(widget))
        .size(craft::theme::ControlSize::Sm)
        .variant(craft::theme::Variant::GHOST)
        .enabled(enabled)
        .show(ui);
    if measuring(ui) {
        return false;
    }
    crate::widgets::register_response(widget, shown.response.rect, &shown.response);
    enabled && shown.clicked()
}

/// A button that picks one of several choices: the chosen one stays enabled and exposes its
/// selected state, so it is not read as unavailable. True when another choice was activated.
fn filter_choice(ui: &mut egui::Ui, widget: &str, label: &str, chosen: bool) -> bool {
    let enabled = ui.is_enabled();
    let shown = Button::new(crate::i18n::tr(label).to_owned())
        .id(egui::Id::unique(widget))
        .size(craft::theme::ControlSize::Sm)
        .variant(craft::theme::Variant::GHOST)
        .selected(chosen)
        .enabled(enabled)
        .show(ui);
    if measuring(ui) {
        return false;
    }
    crate::widgets::register_response(widget, shown.response.rect, &shown.response);
    enabled && !chosen && shown.clicked()
}

/// What the filter presets menu asked for.
enum PresetAction {
    Apply(String),
    Delete(String),
    Save,
}

/// The saved filters: apply one (right-click deletes it) or save the current filter.
fn presets_menu(app: &mut LightcraftApp, ui: &mut egui::Ui, filtering: bool) {
    let title = crate::i18n::tr_ctx(crate::i18n::FILTER_BAR_CONTEXT, "Presets");
    let face = dropdown_face(ui, "filterPresets", title, false);
    if !measuring(ui) {
        register(ui, "button:filterPresets", face.rect);
    }
    if measuring(ui) {
        return;
    }
    let names: Vec<String> = app.session.filter_presets.iter().map(|f| f.name.clone()).collect();
    let mut action = None;
    note_opening(ui, &face);
    let menu = Menu::new(title).id_salt("filter-presets-menu").opened_by(&face, Trigger::Click).show(ui, |ui, _| {
        // a preset's name is the user's: shown as written, never read for a mnemonic marker
        for name in &names {
            let row = MenuItem::new(name.replace('&', "&&")).id_salt(("filter-preset", name.as_str())).show(ui);
            if !measuring(ui) && row.ran {
                action = Some(PresetAction::Apply(name.clone()));
            }
            Menu::context(crate::i18n::tr("Filter preset"), &row.response).id_salt(("filter-preset-context", name.as_str())).show(ui, |ui, _| {
                let delete = MenuItem::new(crate::i18n::tr("Delete Preset")).id_salt("delete").show(ui);
                if !measuring(ui) && delete.ran {
                    action = Some(PresetAction::Delete(name.clone()));
                }
            });
        }
        if names.is_empty() {
            MenuItem::heading(crate::i18n::tr("No filter presets yet")).show(ui);
        }
        craft::ui::display::Divider::horizontal().show(ui);
        let save = MenuItem::new(crate::i18n::tr("Save Current Filter as Preset…")).id_salt("save").enabled(filtering).show(ui);
        if !measuring(ui) && filtering && save.ran {
            action = Some(PresetAction::Save);
        }
    });
    menu_closed(ui, &face, menu.output.closed.is_some());
    match action {
        Some(PresetAction::Apply(name)) => {
            let _ = app.run("filter.applyPreset", json!({"name": name}));
        }
        Some(PresetAction::Delete(name)) => {
            let _ = app.run("filter.deletePreset", json!({"name": name}));
        }
        Some(PresetAction::Save) => {
            crate::panels::dialogs::prompt(app, "Save Filter Preset", "Preset name", "", "filter.savePreset", json!({}), "name");
        }
        None => {}
    }
}

pub fn show(app: &mut LightcraftApp, ui: &mut egui::Ui) {
    let gap = craft::ui::runtime::env::Env::of(ui).tokens.space.gap;
    let t = Tokens::get(ui.ctx());
    // one row when there is room, else the metadata pickers and actions go to a second row
    let f = app.session.filter.clone();
    let values = app.caches.filter_values(&app.session.catalog);
    let with_lora = f.lora.is_some() || !values.loras.is_empty();
    let lora_wide = if with_lora { LORA_WIDE } else { 0.0 };
    let two_rows = ui.available_width() < WIDE + lora_wide;
    let own_actions = ui.available_width() < NARROW + lora_wide;
    // the film pickers appear once the library holds a film note to pick (or a film filter is set), and take a row of their own
    let film_shown = !values.film_stocks.is_empty()
        || !values.film_cameras.is_empty()
        || !values.film_lenses.is_empty()
        || f.film_stock.is_some()
        || f.film_camera.is_some()
        || f.film_lens.is_some();
    let rows = if own_actions {
        3.0
    } else if two_rows {
        2.0
    } else {
        1.0
    } + if film_shown { 1.0 } else { 0.0 };
    let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), rows * (HEIGHT - 8.0) + 8.0), Sense::hover());
    ui.painter().rect_filled(bar, 0.0, t.chrome);
    ui.painter().line_segment([bar.left_bottom(), bar.right_bottom()], Stroke::new(1.0, t.divider));
    register(ui, "filterbar", bar);
    let row = |ui: &mut egui::Ui, i: f32| {
        let r = Rect::from_min_size(bar.min + vec2(16.0, 4.0 + i * (HEIGHT - 8.0)), vec2(bar.width() - 32.0, HEIGHT - 8.0));
        let mut c = ui.new_child(egui::UiBuilder::new().max_rect(r).layout(egui::Layout::left_to_right(egui::Align::Center)));
        c.spacing_mut().item_spacing.x = gap.inline;
        c
    };
    let mut row1 = row(ui, 0.0);
    let mut row2 = row(ui, 1.0);
    let mut action_row = row(ui, 2.0);
    // the last row, holding the film pickers
    let mut film_row = row(ui, rows - 1.0);
    let ui = &mut row1;

    if toggle(
        ui,
        "timeline",
        app.ui.timeline.is_some(),
        "Capture Date Timeline",
        FilterGlyph::Icon { icon: Icon::Calendar, tint: Color32::TRANSPARENT },
    ) {
        let _ = app.run("view.timeline", json!({}));
    }
    // rating: operator + stars
    caption(ui, "Rating");
    let op_label = match f.rating_op {
        RatingOp::AtLeast => "≥",
        RatingOp::Exactly => "=",
        RatingOp::AtMost => "≤",
    };
    picker(
        app,
        ui,
        "ratingOp",
        op_label,
        false,
        [("≥  at least", "atLeast", RatingOp::AtLeast), ("=  exactly", "exactly", RatingOp::Exactly), ("≤  at most", "atMost", RatingOp::AtMost)]
            .into_iter()
            .map(|(l, k, op)| (l.to_string(), json!({"ratingOp": k}), f.rating_op == op))
            .collect(),
    );
    if let Some(r) = crate::rating::Rating::new("filter", f.rating).automation_ids("filter:star").show(ui) {
        filter(app, json!({"rating": r}));
    }
    ui.add_space(gap.section);

    // flags: several can be on at once (any of them matches), as in Lightroom Classic
    caption(ui, "Flag");
    let chosen: Vec<Flag> = f.flags_shown().unwrap_or_default();
    for (id, icon, flag, tip) in [
        ("pick", Icon::FlagPick, Flag::Pick, "Picked"),
        ("reject", Icon::FlagReject, Flag::Reject, "Rejected"),
        ("none", Icon::Circle, Flag::None, "Unflagged"),
    ] {
        let on = chosen.contains(&flag);
        let color = match flag {
            Flag::Pick if on => t.pick,
            Flag::Reject if on => t.reject,
            _ => Color32::TRANSPARENT,
        };
        let icon = if on && flag == Flag::Pick { Icon::FlagPickFilled } else { icon };
        if toggle(ui, id, on, tip, FilterGlyph::Icon { icon, tint: color }) {
            // in the bar's order, so the chip reads the same whichever was clicked first
            let names: Vec<String> = [Flag::Pick, Flag::Reject, Flag::None]
                .into_iter()
                .filter(|x| if *x == flag { !on } else { chosen.contains(x) })
                .map(|x| format!("{x:?}").to_lowercase())
                .collect();
            filter(app, json!({"flag": Value::Null, "flags": names}));
        }
    }
    ui.add_space(gap.section);

    // colour labels
    caption(ui, "Label");
    // several labels can be on at once (any of them matches); lit are those `label` and `labels` both let through
    let chosen: Vec<ColorLabel> = f.labels_shown().unwrap_or_default();
    for l in ColorLabel::ALL {
        let on = chosen.contains(&l);
        let name = format!("{l:?}").to_lowercase();
        let tip = crate::i18n::tr_format!("{} label (click more labels to show any of them)", crate::i18n::color_label(&app.session.catalog, l));
        if toggle(ui, &format!("label-{name}"), on, &tip, FilterGlyph::Swatch(label_color(l))) {
            let mut next = chosen.clone();
            if on {
                next.retain(|x| *x != l);
            } else {
                next.push(l);
            }
            next.sort();
            let names: Vec<String> = next.iter().map(|x| format!("{x:?}").to_lowercase()).collect();
            filter(app, json!({"label": Value::Null, "labels": names, "unlabeled": f.unlabeled_shown()}));
        }
    }
    // the photos without a label, one more choice of the same multi-select (#5028)
    let none_on = f.unlabeled_shown();
    if toggle(
        ui,
        "label-none",
        none_on,
        "No label (click labels too to show any of them)",
        FilterGlyph::Icon { icon: Icon::Circle, tint: Color32::TRANSPARENT },
    ) {
        let names: Vec<String> = chosen.iter().map(|x| format!("{x:?}").to_lowercase()).collect();
        filter(app, json!({"label": Value::Null, "labels": names, "unlabeled": !none_on}));
    }
    ui.add_space(gap.section);

    // The media-kind flow uses the SDK; all other filter controls keep their existing paths.
    kind_picker(app, ui);
    let edited_label = match f.edited {
        None => "Edited or not",
        Some(true) => "Edited",
        Some(false) => "Unedited",
    };
    picker(
        app,
        ui,
        "edited",
        edited_label,
        f.edited.is_some(),
        [("Edited or not", Value::Null, None), ("Edited", json!(true), Some(true)), ("Unedited", json!(false), Some(false))]
            .into_iter()
            .map(|(l, v, e)| (l.to_string(), json!({"edited": v}), f.edited == e))
            .collect(),
    );
    // originals and their virtual copies, apart from the file type so the two combine (#5029)
    let copy_label = match f.virtual_copy {
        None => "Originals and copies",
        Some(false) => "Originals",
        Some(true) => "Virtual copies",
    };
    picker(
        app,
        ui,
        "virtualCopy",
        copy_label,
        f.virtual_copy.is_some(),
        [("Originals and copies", Value::Null, None), ("Originals", json!(false), Some(false)), ("Virtual copies", json!(true), Some(true))]
            .into_iter()
            .map(|(l, v, c)| (l.to_string(), json!({"virtualCopy": v}), f.virtual_copy == c))
            .collect(),
    );

    // metadata pickers
    let ui: &mut egui::Ui = if two_rows { &mut row2 } else { &mut row1 };
    for (id, key, all_label, current, values) in [
        ("camera", "camera", "Camera", f.camera.clone(), values.cameras.clone()),
        ("lens", "lens", "Lens", f.lens.clone(), values.lenses.clone()),
        ("keyword", "keyword", "Keyword", f.keyword.clone(), values.keywords.clone()),
        ("filmStock", "filmStock", "Film stock", f.film_stock.clone(), values.film_stocks.clone()),
        ("filmCamera", "filmCamera", "Film camera", f.film_camera.clone(), values.film_cameras.clone()),
        ("filmLens", "filmLens", "Film lens", f.film_lens.clone(), values.film_lenses.clone()),
    ] {
        let film = id.starts_with("film");
        // a film picker is shown once the library holds a film note to pick
        if film && values.is_empty() && current.is_none() {
            continue;
        }
        let mut items = vec![(format!("Any {}", all_label.to_lowercase()), json!({key: Value::Null}), current.is_none())];
        items.extend(values.into_iter().map(|v| (v.clone(), json!({key: v.clone()}), current.as_deref() == Some(v.as_str()))));
        let shown = current.clone().unwrap_or_else(|| all_label.to_string());
        picker(app, if film { &mut film_row } else { &mut *ui }, id, &cut(&shown), current.is_some(), items);
    }
    people_picker(app, ui);

    // the LoRAs an image generator used (nothing in a library of photographs)
    if with_lora {
        lora_picker(app, ui, f.lora.as_ref(), values.loras.clone());
    }

    let ui: &mut egui::Ui = if own_actions { &mut action_row } else { ui };
    // Missing values are independent of exact camera, lens and keyword filters.
    let mut items = vec![("Any photo".into(), json!({"missing": Value::Null}), f.missing.is_none())];
    items.extend(
        lightcraft_catalog::rules::MISSING_FIELDS
            .iter()
            .map(|&(key, label)| (label.to_owned(), json!({"missing": key}), f.missing.as_deref() == Some(key))),
    );
    let selected = f.missing.as_deref().and_then(|field| lightcraft_catalog::rules::choice_label("missing", field));
    picker(app, ui, "missing", selected.unwrap_or("Missing"), selected.is_some(), items);

    // save / clear
    ui.add_space(gap.section);
    let filtering = app.session.filter != Default::default();
    if filter_action(ui, "button:filterSave", "Save as Smart Album…", filtering) {
        let _ = app.run("dialog.newSmartAlbum", json!({}));
    }
    if filter_action(ui, "button:filterClear", "Clear", filtering) {
        app.ui.search.clear();
        let _ = app.run("library.clearFilter", json!({}));
    }
    // filter presets: apply one, save the current filter, delete
    presets_menu(app, ui, filtering);
}
