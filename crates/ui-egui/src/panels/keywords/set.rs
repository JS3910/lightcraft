//! Your Keyword Set: the set chooser, and the nine places of the chosen set, which ⌥1–⌥9 act on.

use craft::ui::contract::{Props as _, Show as _, ShowContainer as _};
use craft::ui::display::Shade;
use craft::ui::menu::{Menu, MenuItem};
use craft::ui::style::TypeRole;
use egui::text::LayoutJob;
use egui::{Align2, Color32, Rect, Stroke, StrokeKind, TextFormat, Ui, pos2, vec2};
use lightcraft_catalog::PhotoId;
use lightcraft_catalog::keywords::{SEP, clean, one_line, same};
use lightcraft_engine::cmd::keywords::{KeywordSet, RECENT, current_set};
use serde_json::json;

use super::model::{capsule_name, spoken_name};
use super::suggestions::{own_name, shared_names};
use super::{Chip, boxes, group, hold, keys, mouse, note};
use crate::LightcraftApp;
use crate::icons::{Icon, paint};
use crate::state::Dialog;
use crate::theme::Tokens;
use crate::widgets::{HitArea, measuring, menu_divider, menu_field_with_id, menu_row, register_response, text_button};

/// The places' group for the keyboard.
const GROUP: &str = "set";
/// A set has this many places, one for each number key.
pub(super) const PLACES: usize = 9;
/// A place is this tall, and this far from the next one: its focus ring fits between them.
const PLACE_H: f32 = 24.0;
const GAP: f32 = 4.0;
/// The number stands on a square this big, this far from the place's edges.
const NUMBER: f32 = 18.0;
const NUMBER_X: f32 = 3.0;
/// The name starts here…
const NAME_X: f32 = NUMBER_X + NUMBER + 5.0;
/// …and leaves this much at the place's end for the check or dash, whether or not there is one.
const MARK_ROOM: f32 = 20.0;

/// Your Keyword Set: the chooser and the chosen set's places, which act on the photos of `selection` and are greyed
/// without one.
pub(super) fn show(app: &mut LightcraftApp, ui: &mut Ui, selection: &[PhotoId]) {
    boxes::fold_box(app, ui, boxes::SET, "Your Keyword Set", |app, ui| keyword_set(app, ui, selection));
}

fn keyword_set(app: &mut LightcraftApp, ui: &mut Ui, selection: &[PhotoId]) {
    let gap = craft::ui::runtime::env::Env::of(ui).tokens.space.gap;
    let (first, last) = (key(ui, 1), key(ui, PLACES));
    let photos = group::photos_key(app, selection);
    if app.session.keyword_sets.is_empty() {
        let what = crate::i18n::tr_format!(
            "Put up to nine keywords of your own on {first} to {last}; until then the keys use the keywords under Recently added.",
            first = first,
            last = last
        );
        note(ui, what, TypeRole::Body, Shade::Muted);
        ui.add_space(gap.item);
        let new = text_button(ui, "keywordSetNew", crate::i18n::tr("New Set…"), false);
        if group::lost_focus(ui, GROUP, photos) {
            keys::move_focus(ui.ctx(), new.response.id);
        }
        if new.clicked() && !measuring(ui) && mouse::once(&new.response) {
            new_set(app);
        }
        return;
    }
    let set = current_set(&app.session).cloned();
    let chooser = chooser(app, ui, set.as_ref());
    ui.add_space(gap.item);
    let empty = |set: &KeywordSet| set.keywords.iter().all(|k| clean(k).is_empty());
    if set.as_ref().is_none_or(empty) && group::lost_focus(ui, GROUP, photos) {
        keys::move_focus(ui.ctx(), chooser);
    }
    let Some(set) = set else {
        let what =
            crate::i18n::tr_format!("Until you choose a set, {first} to {last} use the keywords under Recently added.", first = first, last = last);
        note(ui, what, TypeRole::Body, Shade::Muted);
        return;
    };
    if empty(&set) {
        note(ui, crate::i18n::tr("Nothing in this set yet.").to_owned(), TypeRole::Body, Shade::Muted);
        ui.add_space(gap.item);
        let edit = text_button(ui, "keywordSetEdit", crate::i18n::tr("Edit Set…"), false);
        if edit.clicked() && !measuring(ui) && mouse::once(&edit.response) {
            edit_set(app, &set);
        }
        return;
    }
    let what = crate::i18n::tr_format!("Click one, or press {first} to {last}", first = first, last = last);
    note(ui, what, TypeRole::Caption, Shade::Muted);
    ui.add_space(gap.stack);
    places(app, ui, selection, &set);
}

/// The key of place `n`, as this system writes it.
fn key(ui: &Ui, n: usize) -> String {
    crate::shortcuts::keyword_set_key(n, ui.ctx().os() == egui::os::OperatingSystem::Mac)
}

/// The set chooser, showing the `chosen` set. Gives the id of its field.
fn chooser(app: &mut LightcraftApp, ui: &mut Ui, chosen: Option<&KeywordSet>) -> egui::Id {
    let label = crate::i18n::tr("Keyword Set");
    let shown = chosen.map_or(crate::i18n::tr("No set"), |set| set.name.as_str());
    let (_, rect) = ui.allocate_space(vec2(ui.available_width(), 24.0));
    let face = menu_field_with_id(ui, rect, egui::Id::unique("keyword-set-chooser"), label, shown);
    if !measuring(ui) {
        register_response("keywordSetCombo", rect, &face);
        let open = craft::ui::contract::overlay::opened_from(ui.ctx(), face.id);
        ui.ctx().accesskit_node_builder(face.id, |node| {
            node.set_role(egui::accesskit::Role::ComboBox);
            node.set_expanded(open);
        });
    }
    Menu::new(label.to_owned())
        .id_salt("keyword-set-menu")
        .values()
        .opened_by(&face, mouse::opens_menu(&face))
        .show(ui, |ui, _| choices(app, ui, chosen));
    face.id
}

/// The chooser's rows: the sets in the order they were made, No set, and what can be done with sets.
fn choices(app: &mut LightcraftApp, ui: &mut Ui, chosen: Option<&KeywordSet>) {
    let names: Vec<String> = app.session.keyword_sets.iter().map(|set| set.name.clone()).collect();
    for name in names {
        let id = format!("keywordSetChoice:{name}");
        let picked = chosen.is_some_and(|set| set.name == name);
        if menu_row(ui, ("keywordSet", &name), Some(&id), &name.replace('&', "&&"), None, picked, true) {
            let _ = app.run("keyword.useSet", json!({"name": name}));
        }
    }
    if menu_row(ui, "keywordSetNone", Some("keywordSetNone"), crate::i18n::tr("No set"), None, chosen.is_none(), true) {
        let _ = app.run("keyword.useSet", json!({"name": RECENT}));
    }
    menu_divider(ui);
    if action(ui, "keywordSetMenu:new", crate::i18n::tr("New Set…")) {
        new_set(app);
    }
    let Some(set) = chosen else { return };
    let name = set.name.replace('&', "&&");
    if action(ui, "keywordSetMenu:edit", &crate::i18n::tr_format!("Edit “{name}”…", name = name)) {
        edit_set(app, set);
    }
    if action(ui, "keywordSetMenu:duplicate", &crate::i18n::tr_format!("Duplicate “{name}”…", name = name)) {
        duplicate_set(app, set);
    }
    if action(ui, "keywordSetMenu:delete", &crate::i18n::tr_format!("Delete “{name}”…", name = name)) {
        app.ui.dialog = Some(Dialog::DeleteKeywordSet { name: set.name.clone() });
    }
}

/// A row of the chooser that does something with sets: without the mark of a choice, which [`menu_row`] gives. True when
/// it ran.
fn action(ui: &mut Ui, id: &str, label: &str) -> bool {
    let row = MenuItem::new(label.to_owned()).id_salt(id).show(ui);
    if measuring(ui) {
        return false;
    }
    register_response(id, row.response.rect, &row.response);
    row.ran
}

/// Opens the set editor with nine empty places.
fn new_set(app: &mut LightcraftApp) {
    let slots = vec![String::new(); PLACES];
    app.ui.dialog = Some(Dialog::KeywordSet { replaces: None, duplicate: false, name: String::new(), given: slots.clone(), slots });
}

/// Opens the set editor on `set`.
fn edit_set(app: &mut LightcraftApp, set: &KeywordSet) {
    let mut slots = set.keywords.clone();
    slots.resize(PLACES, String::new());
    app.ui.dialog =
        Some(Dialog::KeywordSet { replaces: Some(set.name.clone()), duplicate: false, name: set.name.clone(), given: slots.clone(), slots });
}

/// Opens the set editor for a new set with the keywords of `set`, under a name no set has.
fn duplicate_set(app: &mut LightcraftApp, set: &KeywordSet) {
    let copy = crate::i18n::tr_format!("{name} copy", name = set.name);
    let taken = |name: &str| app.session.keyword_sets.iter().any(|x| same(x.name.trim(), name));
    let mut name = copy.clone();
    let mut n = 2_usize;
    while taken(&name) {
        name = format!("{copy} {n}");
        n = n.saturating_add(1);
    }
    let mut slots = set.keywords.clone();
    slots.resize(PLACES, String::new());
    app.ui.dialog = Some(Dialog::KeywordSet { replaces: None, duplicate: true, name, given: slots.clone(), slots });
}

/// The nine places of `set`, side by side in two columns when every name fits there beside its check, else in one. What
/// the photos have plays no part in it, so a click moves nothing.
fn places(app: &mut LightcraftApp, ui: &mut Ui, selection: &[PhotoId], set: &KeywordSet) {
    let chips = app.caches.keyword_chips(&app.session.catalog, selection);
    let library = app.caches.keyword_flat(&app.session.catalog);
    let usable = ui.is_enabled() && !selection.is_empty();
    let clashing = shared_names(set.keywords.iter().map(String::as_str).filter(|k| !k.is_empty()));
    let places: Vec<Place> = (1..=PLACES)
        .map(|n| {
            let keyword = n.checked_sub(1).and_then(|at| set.keywords.get(at)).map(|k| clean(k)).unwrap_or_default();
            let own = own_name(&keyword);
            let name = if clashing.contains(&own.to_lowercase()) { keyword.clone() } else { own.to_owned() };
            let chip = chips.iter().find(|c| same(&c.path, &keyword)).cloned();
            let missing = chip.is_none() && !library.has(&keyword);
            Place { n, keyword, name, chip, missing, usable }
        })
        .collect();
    let font = Tokens::role(ui, TypeRole::Body);
    let measure = |s: &str| ui.painter().layout_no_wrap(s.to_owned(), font.clone(), Color32::WHITE).size().x;
    let width = ui.available_width();
    let half = ((width - GAP) / 2.0).floor();
    let fits = places.iter().all(|p| measure(&p.whole_name()) <= half - NAME_X - MARK_ROOM);
    let (columns, place_w) = if fits { (2, half) } else { (1, width) };
    let (_, area) = ui.allocate_space(vec2(width, PLACES.div_ceil(columns) as f32 * (PLACE_H + GAP) - GAP));
    let photos = group::photos_key(app, selection);
    let clicked = group::show_at(ui, area, (GROUP, set.name.as_str()), |ui, members| {
        members.keep_focus_for(photos);
        let mut clicked = None;
        for (i, place) in places.iter().enumerate() {
            let at = vec2((i % columns) as f32 * (place_w + GAP), (i / columns) as f32 * (PLACE_H + GAP));
            let of = Of { photos, selection, set: &set.name };
            if place.show(app, ui, Rect::from_min_size(area.min + at, vec2(place_w, PLACE_H)), of, members) {
                clicked = Some(place.n);
            }
        }
        clicked
    });
    if let Some(n) = clicked.flatten()
        && !measuring(ui)
    {
        // (held down, the key would take back what it did)
        crate::shortcuts::use_up_held_keys(ui.ctx());
        hold::clicked(ui.ctx(), hold::Part::Set);
        if let Err(e) = app.run("keyword.toggleFromSet", json!({"index": n})) {
            app.toast_error(ui.ctx(), e);
        }
    }
}

/// What a place acts on, and the set it is in.
#[derive(Clone, Copy)]
struct Of<'a> {
    /// [`group::photos_key`] of `selection`.
    photos: u64,
    selection: &'a [PhotoId],
    set: &'a str,
}

/// One of the nine places.
struct Place {
    /// Its number, from 1.
    n: usize,
    /// The keyword's whole path; empty for an empty place.
    keyword: String,
    /// What it shows of it: its own name, with its parents when another place has a keyword of that name.
    name: String,
    /// The keyword on the selected photos.
    chip: Option<Chip>,
    /// The library doesn't have the keyword (any more).
    missing: bool,
    /// Photos are selected, for it to act on.
    usable: bool,
}

impl Place {
    /// The name when nothing is cut.
    fn whole_name(&self) -> String {
        if self.keyword.is_empty() { crate::i18n::tr("Empty").to_owned() } else { one_line(&self.name).replace(SEP, " › ") }
    }

    /// Every selected photo has the keyword.
    fn on(&self) -> bool {
        self.chip.as_ref().is_some_and(Chip::on_all)
    }

    /// Only some of them have it.
    fn some(&self) -> bool {
        self.chip.is_some() && !self.on()
    }

    /// Shows the place in `rect`, as one of `members`. True when it is clicked, which does what its key does, to the photos
    /// it is `of`.
    fn show(&self, app: &LightcraftApp, ui: &mut Ui, rect: Rect, of: Of<'_>, members: &mut group::Members) -> bool {
        let generation = app.session.library_generation();
        let active = app.session.active();
        // As on the rows of Suggestions, a press begun for one library, selection or active photo never lands on another.
        let id = egui::Id::unique(("kw-set-place", of.photos, of.set, self.n, &self.keyword));
        if self.keyword.is_empty() {
            let area = HitArea::new(crate::i18n::tr_format!("Place {n}, empty", n = self.n), id);
            let shown = area.widget(format!("kwSetEmpty:{}", self.n)).enabled(false).show_at(ui, rect);
            self.face(ui, rect, false);
            shown.face_under_ring();
            return false;
        }
        let shown = HitArea::new(spoken_name(&self.keyword), id)
            .widget(format!("kwSet:{}", self.n))
            .selected(self.on())
            .mixed(self.some())
            .shortcut(key(ui, self.n))
            .enabled(self.usable)
            .ring_outside()
            .member()
            .show_at(ui, rect);
        members.add(self.n, &shown.response, rect, shown.arrow);
        self.face(ui, rect, self.usable && shown.hovered());
        shown.face_under_ring();
        if measuring(ui) {
            return false;
        }
        if self.on() {
            register_response(format!("kwSetOn:{}", self.n), rect, &shown.response);
        } else if self.some() {
            register_response(format!("kwSetSome:{}", self.n), rect, &shown.response);
        }
        let mut tip = one_line(&self.keyword).replace(SEP, " › ");
        if let Some(more) = self.explained() {
            ui.ctx().accesskit_node_builder(shown.response.id, |node| node.set_description(more.clone()));
            tip = format!("{tip}\n{more}");
        }
        let clicked = self.usable && shown.clicked() && mouse::once(&shown.response);
        let _ = shown.response.on_hover_text(&tip).on_disabled_hover_text(&tip);
        clicked && app.session.library_generation() == generation && app.session.active() == active && app.session.selected() == of.selection
    }

    /// What the tooltip and a screen reader say of the place besides its keyword.
    fn explained(&self) -> Option<String> {
        match &self.chip {
            Some(c) if !c.on_all() => Some(crate::i18n::tr_format!("On {have} of {of} selected photos", have = c.have, of = c.of)),
            None if self.missing && self.usable => Some(crate::i18n::tr("Not in your library. A click makes it again.").to_owned()),
            None if self.missing => Some(crate::i18n::tr("Not in your library.").to_owned()),
            _ => None,
        }
    }

    /// Paints the number, the name and the check or dash. Blue says that the photos have the keyword, as on the capsules.
    fn face(&self, ui: &Ui, rect: Rect, hovered: bool) {
        let t = Tokens::get(ui.ctx());
        let empty = self.keyword.is_empty();
        let (ink, parents) = if self.on() {
            (t.capsule_text, t.text_label)
        } else if self.some() {
            (t.text, t.text_label)
        } else if !self.usable {
            (t.text_disabled, t.text_disabled)
        } else if empty || self.missing {
            (t.text_dim, t.text_dim)
        } else {
            (t.text, t.text_dim)
        };
        let fill = match (self.on(), hovered) {
            (true, false) => t.capsule,
            (true, true) => t.capsule.lerp_to_gamma(ink, 0.1),
            (false, true) => t.hover.gamma_multiply(0.4),
            (false, false) => Color32::TRANSPARENT,
        };
        let p = ui.painter();
        p.rect_filled(rect, 4.0, fill);
        if self.chip.is_some() {
            p.rect_stroke(rect, 4.0, Stroke::new(1.0, t.accent), StrokeKind::Inside);
        }
        let number = Rect::from_min_size(rect.min + vec2(NUMBER_X, NUMBER_X), vec2(NUMBER, NUMBER));
        // (grey, as blue is for what the photos have; an empty place has a fainter one than a keyword that is dimmed)
        if !self.on() {
            p.rect_filled(number, 3.0, if empty { t.pressed.gamma_multiply(0.4) } else { t.pressed });
        }
        let number_ink = if self.usable && self.missing && !empty { t.text } else { ink };
        p.text(number.center(), Align2::CENTER_CENTER, self.n, Tokens::role(ui, TypeRole::Caption), number_ink);
        let font = Tokens::role(ui, TypeRole::Body);
        let measure = |s: &str| p.layout_no_wrap(s.to_owned(), font.clone(), ink).size().x;
        let name = if empty { crate::i18n::tr("Empty") } else { &self.name };
        let (above, own) = capsule_name(name, rect.width() - NAME_X - MARK_ROOM, measure);
        let mut job = LayoutJob::default();
        job.append(&above, 0.0, TextFormat::simple(font.clone(), parents));
        job.append(&own, 0.0, TextFormat::simple(font.clone(), ink));
        let name = p.layout_job(job);
        p.galley(pos2(rect.left() + NAME_X, rect.center().y - name.size().y / 2.0), name, ink);
        if self.chip.is_some() {
            let mark = Rect::from_center_size(pos2(rect.right() - MARK_ROOM / 2.0, rect.center().y), vec2(12.0, 12.0));
            paint(p, mark, if self.on() { Icon::Check } else { Icon::Minus }, ink);
        }
    }
}

/// What stands where the keywords added last will be, before there are any.
pub(super) fn keys_hint(ui: &egui::Ui) -> String {
    let (first, last) = (key(ui, 1), key(ui, PLACES));
    crate::i18n::tr_format!("Keywords you add appear here; {first}–{last} apply them.", first = first, last = last)
}
