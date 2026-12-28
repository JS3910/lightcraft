//! Your Keyword Set: nine keywords on ⌥1–⌥9.

use craft::behavior::Mixed;
use craft::ui::buttons::{Button, ToggleButton};
use craft::ui::contract::{Bind, Props as _, Show as _};
use craft::ui::primitives::IconSpec;
use egui::vec2;
use lightcraft_catalog::PhotoId;
use serde_json::json;

use super::boxes;
use crate::LightcraftApp;
use crate::icons::Icon;
use crate::panels::detail::host::IconGlyph;
use crate::theme::Tokens;
use crate::widgets::measuring;

/// The columns the set's places stand in.
const COLUMNS: usize = 2;

/// Your Keyword Set: pick a set, then nine buttons (⌥1–⌥9) that toggle its keywords on the photos of
/// `selection`, greyed without one; "Save as Set…" keeps the current nine under a name. A check marks a keyword
/// every selected photo has, a dash one that only some have.
pub(super) fn show(app: &mut LightcraftApp, ui: &mut egui::Ui, selection: &[PhotoId]) {
    boxes::fold_box(app, ui, boxes::SET, "Your Keyword Set", |app, ui| keyword_set(app, ui, selection));
}

fn keyword_set(app: &mut LightcraftApp, ui: &mut egui::Ui, selection: &[PhotoId]) {
    // on: every selected photo has it (⌥1–⌥9 then take it off them); partly on: only some do
    let chips = app.caches.keyword_chips(&app.session.catalog, selection);
    let usable = ui.is_enabled() && !selection.is_empty();
    let t = Tokens::get(ui.ctx());
    let gap = craft::ui::runtime::env::Env::of(ui).tokens.space.gap;
    let sets = lightcraft_engine::cmd::keywords::keyword_sets_json(&app.session);
    let current = sets["current"].as_str().unwrap_or_default().to_string();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap.inline;
        let recent = lightcraft_engine::cmd::keywords::RECENT;
        let face = crate::i18n::builtin_label(&current, current == recent).to_owned();
        // (the dropdown takes the whole line, so a long set name is not cut and the chevron stays)
        let room = ui.available_width();
        crate::widgets::dropdown_menu_sized(
            ui,
            "keywordSetCombo",
            crate::i18n::tr("Keyword Set"),
            &face,
            Some(room),
            craft::theme::ControlSize::Sm,
            |ui| {
                for set in sets["sets"].as_array().into_iter().flatten() {
                    let name = set["name"].as_str().unwrap_or_default();
                    if crate::widgets::menu_row(
                        ui,
                        ("keywordSet", name),
                        None,
                        crate::i18n::builtin_label(name, name == recent),
                        None,
                        name == current,
                        true,
                    ) {
                        let _ = app.run("keyword.useSet", json!({"name": name}));
                    }
                }
                crate::widgets::menu_divider(ui);
                // Edit Set…: the current nine, slot by slot (named, Recent Keywords becomes a set)
                if crate::widgets::menu_row(ui, "keywordSetMenu:edit", Some("keywordSetMenu:edit"), crate::i18n::tr("Edit Set…"), None, false, true)
                {
                    let mut slots: Vec<String> =
                        sets["keywords"].as_array().into_iter().flatten().filter_map(|k| k.as_str().map(str::to_string)).collect();
                    slots.resize(9, String::new());
                    let named = current != recent;
                    app.ui.dialog = Some(crate::state::Dialog::KeywordSet {
                        replaces: named.then(|| current.clone()),
                        name: if named { current.clone() } else { String::new() },
                        slots,
                        as_new: false,
                    });
                }
                if crate::widgets::menu_row(ui, "keywordSetMenu:save", None, crate::i18n::tr("Save Current Keywords as Set…"), None, false, true) {
                    app.ui.dialog = Some(crate::state::Dialog::TextPrompt {
                        title: "Save Keyword Set".into(),
                        hint: "Set name".into(),
                        value: String::new(),
                        command: "keyword.saveSet".into(),
                        params: json!({}),
                        key: "name".into(),
                    });
                }
                if current != recent
                    && crate::widgets::menu_row(
                        ui,
                        "keywordSetMenu:delete",
                        None,
                        &crate::i18n::tr_format!("Delete “{current}”", current = current),
                        None,
                        false,
                        true,
                    )
                {
                    let _ = app.run("keyword.deleteSet", json!({"name": current}));
                }
            },
        );
    });
    ui.add_space(gap.item);
    let kws: Vec<String> = sets["keywords"].as_array().into_iter().flatten().filter_map(|k| k.as_str().map(str::to_string)).collect();
    if kws.is_empty() {
        ui.label(egui::RichText::new(keys_hint(ui)).color(t.text_dim));
        return;
    }
    // (three columns would leave a marked keyword no room for its name)
    let bw = ((ui.available_width() - 4.0) / COLUMNS as f32).floor().max(40.0);
    egui::Grid::new("kw-set-grid").num_columns(COLUMNS).spacing([4.0, 4.0]).show(ui, |ui| {
        for (i, k) in kws.iter().enumerate() {
            // an empty slot: an idle button, so the others keep their ⌥ keys
            if k.is_empty() {
                let (rect, _) = ui.allocate_exact_size(vec2(bw, 22.0), egui::Sense::hover());
                let shown = Button::new(crate::i18n::tr_format!("Keyword slot {n}, empty", n = i + 1))
                    .painted(String::new())
                    .id_salt(("kw-set-slot", i))
                    .size(craft::theme::ControlSize::Sm)
                    .enabled(false)
                    .show_at(ui, rect);
                if !measuring(ui) {
                    crate::widgets::register_response(format!("kwSetEmpty:{}", i + 1), rect, &shown.response);
                }
                if i % COLUMNS == COLUMNS - 1 {
                    ui.end_row();
                }
                continue;
            }
            let chip = chips.iter().find(|c| lightcraft_catalog::keywords::same(&c.path, &lightcraft_catalog::keywords::clean(k)));
            let on = chip.is_some_and(|c| c.on_all());
            let some = chip.is_some() && !on;
            let mark = if some { Some(IconGlyph(Icon::Minus)) } else { on.then_some(IconGlyph(Icon::Check)) };
            let (rect, _) = ui.allocate_exact_size(vec2(bw, 22.0), egui::Sense::hover());
            let mac = ui.ctx().os() == egui::os::OperatingSystem::Mac;
            let name = format!("{} — {}", k.replace('|', " › "), crate::shortcuts::keyword_set_key(i + 1, mac));
            let state = if some { Mixed::Mixed } else { Mixed::Same(on) };
            let mut button = ToggleButton::new(name.clone(), Bind::given(state))
                .painted(k.rsplit('|').next().unwrap_or(k).to_owned())
                .id_salt(("kw-set-slot", i))
                .size(craft::theme::ControlSize::Sm)
                .variant(craft::theme::Variant::GHOST)
                .enabled(usable)
                .tooltip(name);
            if let Some(mark) = &mark {
                button = button.trailing_icon(IconSpec::glyph(mark));
            }
            let shown = button.show_at(ui, rect);
            if !measuring(ui) {
                let r = &shown.response;
                crate::widgets::register_response(format!("kwSet:{}", i + 1), rect, r);
                if on {
                    crate::widgets::register_response(format!("kwSetOn:{}", i + 1), rect, r);
                } else if some {
                    crate::widgets::register_response(format!("kwSetSome:{}", i + 1), rect, r);
                }
                if shown.events.committed().is_some() {
                    let _ = app.run("keyword.toggleFromSet", json!({"index": i + 1}));
                }
            }
            if i % COLUMNS == COLUMNS - 1 {
                ui.end_row();
            }
        }
    });
}

/// What stands where the keywords added last will be, before there are any.
pub(super) fn keys_hint(ui: &egui::Ui) -> String {
    let mac = ui.ctx().os() == egui::os::OperatingSystem::Mac;
    let (first, last) = (crate::shortcuts::keyword_set_key(1, mac), crate::shortcuts::keyword_set_key(9, mac));
    crate::i18n::tr_format!("Keywords you add appear here; {first}–{last} apply them.", first = first, last = last)
}

/// The slots typed in the set editor, each the keyword its name means
/// ([`lightcraft_catalog::Catalog::resolve_typed`]). A keyword the edited set holds (`held`) stays as it is: one
/// deleted from the library is not swapped for another called the same.
pub(crate) fn typed_slots(
    catalog: &lightcraft_catalog::Catalog,
    slots: &[String],
    held: &[String],
) -> Result<Vec<String>, lightcraft_catalog::keywords::SeveralKeywords> {
    slots.iter().map(|k| if held.contains(k) { Ok(k.clone()) } else { catalog.resolve_typed(k).one() }).collect()
}
