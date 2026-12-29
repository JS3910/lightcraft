//! Suggestions: keywords to give with a click, a row each, in groups with a caption.
//!
//! What the box lists ([`groups`]) is worked out apart from how a row looks ([`Placed::show`]), which asks at every draw how
//! many of the selected photos have its keyword: the list is held while its rows are clicked ([`HeldSuggestions`]). Another
//! source of suggestions is another [`Group`].

use craft::ui::display::Shade;
use craft::ui::style::TypeRole;
use egui::text::LayoutJob;
use egui::{Rect, TextFormat, pos2, vec2};
use lightcraft_catalog::PhotoId;
use lightcraft_catalog::keywords::{SEP, Suggested, clean, one_line, same};
use lightcraft_engine::cmd::keywords::{current_keywords, current_set};
use serde_json::json;

use super::model::{chip_label, spoken_name};
use super::{Chip, boxes, group, hold, mouse, note};
use crate::LightcraftApp;
use crate::icons::{Icon, paint};
use crate::theme::Tokens;
use crate::widgets::{HitArea, measuring, text_button};

/// This many keywords are suggested…
const MOST: usize = 12;
/// …and this many of them shown until Show More.
const SHORT: usize = 6;
/// A row is this tall, and this far from the next one: its focus ring fits between them.
const ROW_H: f32 = 24.0;
const GAP: f32 = 4.0;
/// The name starts here, after the plus or check.
const NAME_X: f32 = 22.0;
/// A row reaches this far past its text on either side, and leaves room for its ring before the box's edge.
const SIDE: f32 = 2.0;

/// The suggestions as they were worked out last. They stay until the engine says that the rows renew
/// ([`lightcraft_engine::Session::keyword_renewals`]), so a click hits the row it is aimed at.
pub(crate) struct HeldSuggestions {
    /// The library and its renewals they are of.
    renewed: (u64, u64),
    /// What the number keys offered beside them.
    on_keys: Vec<String>,
    suggested: std::sync::Arc<Suggested>,
    /// What the clicks on the rows gave, the newest last.
    given: Vec<Given>,
}

/// A keyword given to photos with a click on its row: the next click takes it off these alone, unless Undo has taken the
/// click back. Then all the photos have the keyword another way.
struct Given {
    /// In lower case.
    keyword: String,
    photos: Vec<u64>,
    /// The click's undo step ([`lightcraft_engine::UndoEntry::number`]).
    step: u64,
}

/// The keywords to suggest beside `on_keys`: those held, or new ones when the rows renew. An empty list is not held.
fn held_or_new(app: &mut LightcraftApp, on_keys: &[String]) -> std::sync::Arc<Suggested> {
    let renewed = (app.session.library_generation(), app.session.keyword_renewals());
    let held = app.held_suggestions.take().filter(|h| h.renewed == renewed && h.on_keys == on_keys);
    let (suggested, given) = match held {
        Some(h) if !h.suggested.keywords.is_empty() => (h.suggested, h.given),
        held => {
            // (asked anew: a click in a box above may have changed the photos since this pass began)
            let selection = app.session.selected();
            let have = super::on_every_photo(app, &selection);
            (app.caches.suggested(&app.session.catalog, &have, on_keys, MOST), held.map(|h| h.given).unwrap_or_default())
        }
    };
    app.held_suggestions = Some(HeldSuggestions { renewed, on_keys: on_keys.to_vec(), suggested: suggested.clone(), given });
    suggested
}

/// Suggestions for the photos of `selection`.
pub(super) fn show(app: &mut LightcraftApp, ui: &mut egui::Ui, selection: &[PhotoId]) {
    boxes::fold_box(app, ui, boxes::SUGGESTIONS, "Suggestions", |app, ui| {
        let groups = groups(app, ui, selection);
        show_groups(app, ui, selection, &groups);
    });
}

/// Keywords from one source.
struct Group {
    /// Where they come from.
    caption: Option<String>,
    rows: Vec<Row>,
    /// What it says without any.
    empty: String,
    /// Only the first [`SHORT`] show until Show More.
    shortened: bool,
}

/// One keyword to give.
struct Row {
    /// Its whole path.
    keyword: String,
    /// Under Recently added: the number key that acts on it.
    key: Option<usize>,
}

/// What the box lists: while no keyword set is chosen the keywords added last, in the order of the number keys, then those
/// the library's use suggests. These leave out what the set or Recently added offers already.
fn groups(app: &mut LightcraftApp, ui: &egui::Ui, selection: &[PhotoId]) -> Vec<Group> {
    // (what the rows follow may have changed outside a command: asked before the keys' order is read)
    app.session.keyword_renewals();
    let on_keys = current_keywords(&app.session);
    let suggested = held_or_new(app, &on_keys);
    let mut groups = Vec::new();
    if current_set(&app.session).is_none() {
        groups.push(Group {
            caption: Some(crate::i18n::tr("Recently added").to_owned()),
            rows: on_keys.into_iter().enumerate().map(|(i, keyword)| Row { keyword, key: Some(i + 1) }).collect(),
            empty: super::set::keys_hint(ui),
            shortened: false,
        });
    }
    let several = app.caches.selected_photos(&app.session.catalog, selection) > 1;
    let ranked_by = match (suggested.together, several) {
        (true, true) => crate::i18n::tr("Often used with their shared keywords, then most used"),
        (true, false) => crate::i18n::tr("Often used with these keywords, then most used"),
        (false, _) => crate::i18n::tr("Most used in this library"),
    };
    groups.push(Group {
        caption: (!suggested.keywords.is_empty()).then(|| ranked_by.to_owned()),
        rows: suggested.keywords.iter().map(|k| Row { keyword: k.clone(), key: None }).collect(),
        empty: crate::i18n::tr("Nothing to suggest yet.").to_owned(),
        shortened: true,
    });
    groups
}

fn show_groups(app: &mut LightcraftApp, ui: &mut egui::Ui, selection: &[PhotoId], groups: &[Group]) {
    let gap = craft::ui::runtime::env::Env::of(ui).tokens.space.gap;
    let chips = app.caches.keyword_chips(&app.session.catalog, selection);
    // grouped by parent: the keyword's own name, its whole path in the tooltip
    let own_names = app.ui.settings.keyword_chips == crate::state::KeywordChips::Grouped;
    let clashing = if own_names { shared_names(groups.iter().flat_map(|g| &g.rows).map(|r| r.keyword.as_str())) } else { Default::default() };
    let mut placed: Vec<Placed<'_>> = Vec::new();
    let mut left_out = None;
    for (i, group) in groups.iter().enumerate() {
        if i > 0 {
            ui.add_space(gap.item);
        }
        if let Some(caption) = &group.caption {
            note(ui, caption.clone(), TypeRole::Caption, Shade::Muted);
            ui.add_space(gap.stack);
        }
        if group.rows.is_empty() {
            note(ui, group.empty.clone(), TypeRole::Body, Shade::Muted);
            continue;
        }
        let long = group.shortened && group.rows.len() > SHORT;
        let shown = if long && !app.ui.keyword_suggestions_all { SHORT } else { group.rows.len() };
        for (i, row) in group.rows.iter().take(shown).enumerate() {
            ui.add_space(if i == 0 { 0.0 } else { GAP });
            let (_, at) = ui.allocate_space(vec2(ui.available_width(), ROW_H));
            let alone = own_names && !clashing.contains(&own_name(&row.keyword).to_lowercase());
            let chip = chips.iter().find(|c| same(&c.path, &clean(&row.keyword)));
            placed.push(Placed { row, chip, alone, at });
        }
        if long {
            left_out = Some(group.rows.len() - SHORT);
        }
    }
    show_placed(app, ui, selection, &placed);
    if let Some(more) = left_out {
        ui.add_space(gap.item);
        more_or_fewer(app, ui, more);
    }
}

/// Shows the rows where they were placed, those of every caption in one group for the keyboard, and does what a click on
/// one does.
fn show_placed(app: &mut LightcraftApp, ui: &mut egui::Ui, selection: &[PhotoId], placed: &[Placed<'_>]) {
    let Some(around) = placed.iter().map(|p| p.at).reduce(|a, b| a.union(b)) else { return };
    let name = ("suggestions", crate::i18n::tr("Suggested keywords"));
    let clicked = group::show_at(ui, around, name, |ui, members| {
        let mut clicked = None;
        for p in placed {
            if p.show(app, ui, selection, members) {
                clicked = Some(p);
            }
        }
        clicked
    });
    if let Some(p) = clicked.flatten()
        && !measuring(ui)
    {
        // (held down, the key would take back what it did)
        crate::shortcuts::use_up_held_keys(ui.ctx());
        hold::clicked(ui.ctx(), hold::Part::Suggestions);
        p.row.clicked(app, p.chip.is_some_and(Chip::on_all));
    }
}

/// The button under a long list: shows the `more` keywords left out, or leaves them out again. Its choice holds for every
/// photo.
fn more_or_fewer(app: &mut LightcraftApp, ui: &mut egui::Ui, more: usize) {
    let all = app.ui.keyword_suggestions_all;
    let label = if all { crate::i18n::tr("Show Fewer").to_owned() } else { crate::i18n::tr_format!("Show {n} More", n = more) };
    // (one id for both, so the keyboard focus stays on it)
    let shown = text_button(ui, "keywordSuggestMore", &label, false);
    if measuring(ui) {
        return;
    }
    crate::widgets::register_response(if all { "kwSuggestFewer" } else { "kwSuggestMore" }, shown.response.rect, &shown.response);
    if ui.is_enabled() && shown.clicked() && mouse::once(&shown.response) {
        app.ui.keyword_suggestions_all = !all;
    }
}

/// A row with its place in the box.
struct Placed<'a> {
    row: &'a Row,
    /// Its keyword on the selected photos.
    chip: Option<&'a Chip>,
    /// It shows the keyword's own name, without its parents.
    alone: bool,
    at: Rect,
}

impl Placed<'_> {
    /// Shows the row as one of `members`: a plus, or a check when every photo of `selection` has the keyword, its name, on
    /// how many photos it is when only on some, and the number key it answers to. True when it is clicked: that gives the
    /// keyword to the photos, or takes it off when they all have it, off those the click before gave it to, else off all.
    fn show(&self, app: &LightcraftApp, ui: &mut egui::Ui, selection: &[PhotoId], members: &mut group::Members) -> bool {
        let Self { row, chip, alone, at: rect } = *self;
        let real = !measuring(ui);
        let generation = app.session.library_generation();
        let active = app.session.active();
        let area_rect = rect.expand2(vec2(SIDE, 0.0));
        // A different library, selection or active photo is a different input owner: a press begun on this row never lands
        // on the one that takes its place.
        let owner = egui::Id::unique(("lc-keyword-suggestion", generation, active, selection, &row.keyword));
        let on = chip.is_some_and(Chip::on_all);
        let some = chip.filter(|c| !c.on_all());
        let key = row.key.map(|n| crate::shortcuts::keyword_set_key(n, ui.ctx().os() == egui::os::OperatingSystem::Mac));
        // (a measuring run must not arm the row for a later release)
        let mut area = HitArea::new(spoken_name(&row.keyword), owner)
            .widget(format!("kwSuggest:{}", row.keyword))
            .selected(on)
            .mixed(some.is_some())
            .ring_outside()
            .member()
            .enabled(real && ui.is_enabled());
        if let Some(key) = &key {
            area = area.shortcut(key.clone());
        }
        let shown = area.show_at(ui, area_rect);
        members.add(&row.keyword, &shown.response, area_rect, shown.arrow);
        if real && let Some(n) = row.key {
            crate::widgets::register_response(format!("kwRecent:{n}"), area_rect, &shown.response);
        }
        let count = some.map(|c| crate::i18n::tr_format!("{have} of {of}", have = c.have, of = c.of));
        let whole = row.face(ui, rect, shown.hovered(), on, count.into_iter().chain(key).collect::<Vec<_>>().join(" · "), alone);
        shown.face_under_ring();
        let clicked =
            real && ui.is_enabled() && ui.is_visible() && ui.clip_rect().intersects(rect) && shown.clicked() && mouse::once(&shown.response);
        let path = one_line(&row.keyword).replace(SEP, " › ");
        // (it lies over the next rows, so only when it says more than the row)
        let tip = match some {
            Some(c) => Some(format!("{path}\n{}", crate::i18n::tr_format!("On {have} of {of} selected photos", have = c.have, of = c.of))),
            None => (!whole).then_some(path),
        };
        if let Some(tip) = tip {
            let _ = shown.on_hover_text(tip);
        }
        clicked && app.session.library_generation() == generation && app.session.active() == active && app.session.selected() == selection
    }
}

impl Row {
    /// Gives the keyword to the selected photos, or takes it off when they all have it (`on`).
    fn clicked(&self, app: &mut LightcraftApp, on: bool) {
        let keyword = clean(&self.keyword).to_lowercase();
        // (the rows stay where they are for the next click)
        let mut params = json!({"holdRecent": true});
        let undone = |step: u64| app.session.undo.iter().all(|e| e.number() != step);
        let given = app.held_suggestions.as_ref().map(|h| h.given.as_slice()).unwrap_or_default();
        if on && let Some(last) = given.iter().rev().find(|g| g.keyword == keyword && !undone(g.step)) {
            params["ids"] = json!(last.photos);
        }
        let step_before = app.session.undo.last().map(lightcraft_engine::UndoEntry::number);
        // (what it changed is read from its undo step: a change that could not be written to disk is an error, and is there)
        let _ = match self.key {
            Some(n) => {
                params["index"] = json!(n);
                app.run("keyword.toggleFromSet", params)
            }
            None => {
                params[if on { "removeKeywords" } else { "addKeywords" }] = json!([self.keyword]);
                app.run("photo.setMeta", params)
            }
        };
        let step = app.session.undo.last().filter(|e| !on && Some(e.number()) != step_before);
        let gave = step.map(|e| Given { keyword, photos: e.photos().iter().map(|p| p.0).collect(), step: e.number() });
        if let (Some(gave), Some(held)) = (gave, app.held_suggestions.as_mut()) {
            held.given.push(gave);
        }
    }

    /// Paints the row: `note` at its end, the name in the room left, its parents quieter and cut short before its own name.
    /// Returns whether the whole path shows.
    fn face(&self, ui: &egui::Ui, rect: Rect, hovered: bool, on: bool, note: String, alone: bool) -> bool {
        let t = Tokens::get(ui.ctx());
        if hovered {
            ui.painter().rect_filled(rect.expand2(vec2(SIDE, 0.0)), 3.0, t.hover.gamma_multiply(0.4));
        }
        let mark = Rect::from_center_size(pos2(rect.left() + 8.0, rect.center().y), vec2(12.0, 12.0));
        let (icon, ink) = if on { (Icon::Check, t.text) } else { (Icon::Plus, t.text_dim) };
        paint(ui.painter(), mark, icon, ink);
        let note = ui.painter().layout_no_wrap(note, Tokens::role(ui, TypeRole::Caption), t.text_dim);
        let note_x = rect.right() - 2.0 - note.size().x;
        let room = note_x - if note.size().x > 0.0 { 8.0 } else { 0.0 } - (rect.left() + NAME_X);
        let font = Tokens::role(ui, TypeRole::Body);
        let measure = |s: &str| ui.painter().layout_no_wrap(s.to_owned(), font.clone(), t.text).size().x;
        let path = one_line(&self.keyword);
        let own = own_name(&path);
        let name = if alone { None } else { with_parents(&path, room, measure) }.unwrap_or_else(|| chip_label(own, false, room.max(1.0), measure));
        let whole = name == path.replace(SEP, " › ");
        let (parents, own) = name.strip_suffix(own).map_or(("", name.as_str()), |parents| (parents, own));
        let mut job = LayoutJob::default();
        job.append(parents, 0.0, TextFormat::simple(font.clone(), t.text_dim));
        job.append(own, 0.0, TextFormat::simple(font.clone(), t.text));
        let name = ui.painter().layout_job(job);
        ui.painter().galley(pos2(rect.left() + NAME_X, rect.center().y - name.size().y / 2.0), name, t.text);
        ui.painter().galley(pos2(note_x, rect.center().y - note.size().y / 2.0), note, t.text_dim);
        whole
    }
}

/// A keyword's own name: its last level.
pub(super) fn own_name(path: &str) -> &str {
    path.rsplit(SEP).next().unwrap_or(path)
}

/// The keyword `path` with its parents in at most `room`: as many of them as fit, the ones left out shown as "…". None
/// when not one fits.
fn with_parents(path: &str, room: f32, measure: impl Fn(&str) -> f32) -> Option<String> {
    let whole = path.replace(SEP, " › ");
    if measure(&whole) <= room {
        return Some(whole);
    }
    path.match_indices(SEP)
        .map(|(at, sep)| format!("… › {}", path.get(at + sep.len()..).unwrap_or_default().replace(SEP, " › ")))
        .find(|s| measure(s) <= room)
}

/// The own names, in lower case, that more than one of the keywords `paths` has: these show their parents, to be told
/// apart.
pub(super) fn shared_names<'a>(paths: impl Iterator<Item = &'a str>) -> std::collections::HashSet<String> {
    let mut seen = std::collections::HashSet::new();
    paths.map(|p| own_name(p).to_lowercase()).filter(|name| !seen.insert(name.clone())).collect()
}
