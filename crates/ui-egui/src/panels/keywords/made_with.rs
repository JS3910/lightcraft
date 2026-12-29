//! Made with: the keywords that name what an image generator made the selected photos with, under the photographer's own.
//! A click on one shows its photos. They can't be taken off here.
//!
//! A keyword belongs here when the recipe of a selected photo that has it names it, whatever keyword it is inside. The
//! other keywords are [`MadeWith::own`], which the capsules and Edit as Text show.

use std::collections::BTreeMap;
use std::sync::Arc;

use craft::behavior::{Arrows, Metrics, NavMove, NavShape, Roving};
use craft::theme::TypeRole;
use craft::ui::contract::{Common, Component, Container, ContainerProps, Cx, Input, MeasureCx, NoValue, Outcome, PaintUi};
use craft::ui::contract::{Focus as _, Props as _, Role, Show as _, ShowContainer as _};
use craft::ui::display::{Divider, Shade};
use craft::ui::menu::{Menu, MenuItem};
use craft::ui::runtime::focus::{FocusTarget, KeyUse, request};
use craft::ui::style::{ComponentStyle, FocusLook, StyleCx};
use egui::epaint::TextShape;
use egui::{Color32, Galley, Rect, Response, Shape, Stroke, Ui, Vec2, pos2, vec2};
use lightcraft_catalog::keywords::{clean, one_line};
use lightcraft_catalog::recipe::named_keywords;
use lightcraft_catalog::{Catalog, PhotoId, RecipeKind};

use super::keys::{Part, keep_focus, saw};
use super::model::{Chip, distinct};
use super::note;
use super::on_photo::show_photos;
use crate::LightcraftApp;
use crate::i18n::{tr, tr_format};
use crate::panels::right::lora_strength;
use crate::theme::Tokens;
use crate::widgets::{elide_end, measuring};

/// A keyword the recipe of a selected photo names.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Made {
    kind: RecipeKind,
    /// The keyword, as a capsule would show it: its path, and how many of the selected photos have it.
    chip: Chip,
    /// The strengths of a LoRA, as they stand in brackets after its name ("0.8", "0.5, 0.8", "0.3 – 0.8").
    strength: Option<String>,
}

impl Made {
    /// The keyword's own name, on one line.
    fn name(&self) -> String {
        let path = one_line(&self.chip.path);
        path.rsplit('|').next().unwrap_or_default().to_owned()
    }
}

/// The selection's keywords in two: those that say what the photos were made with, and all others.
#[derive(Clone, Debug, Default)]
pub(crate) struct MadeWith {
    /// By kind, then by name.
    made: Vec<Made>,
    pub(crate) own: Arc<Vec<Chip>>,
}

/// The strengths a LoRA was used at in each photo, those of a photo in order and each once.
type Strengths = Vec<Vec<f64>>;

impl MadeWith {
    /// Parts `chips`, the keywords of the selected `photos`, by the photos' recipes.
    pub(crate) fn of(catalog: &Catalog, photos: &[PhotoId], chips: Arc<Vec<Chip>>) -> Self {
        // by the keyword in lower case
        let mut named: BTreeMap<String, (RecipeKind, Strengths)> = BTreeMap::new();
        for photo in distinct(catalog, photos) {
            let Some(recipe) = photo.meta.recipe.as_deref() else { continue };
            let has: std::collections::HashSet<String> = photo.meta.keywords.iter().map(|k| clean(k).to_lowercase()).collect();
            let mut here: BTreeMap<String, (RecipeKind, Vec<f64>)> = BTreeMap::new();
            for keyword in named_keywords(recipe) {
                let path = clean(&keyword.path).to_lowercase();
                if has.contains(&path) {
                    here.entry(path).or_insert_with(|| (keyword.kind, Vec::new())).1.extend(keyword.strength);
                }
            }
            for (path, (kind, mut strengths)) in here {
                strengths.sort_by(f64::total_cmp);
                strengths.dedup();
                named.entry(path).or_insert_with(|| (kind, Vec::new())).1.push(strengths);
            }
        }
        if named.is_empty() {
            return Self { made: Vec::new(), own: chips };
        }
        let mut made = Vec::new();
        let mut own = Vec::new();
        for chip in chips.iter().cloned() {
            match named.get(&chip.path.to_lowercase()) {
                Some((kind, strengths)) => made.push(Made { kind: *kind, chip, strength: said(strengths) }),
                None => own.push(chip),
            }
        }
        made.sort_by_key(|m| m.kind);
        Self { made, own: Arc::new(own) }
    }

    /// The keywords in Made with, in the order shown.
    pub(super) fn paths(&self) -> impl Iterator<Item = &str> {
        self.made.iter().map(|made| made.chip.path.as_str())
    }
}

/// The id of the name of the keyword `path` in Made with.
pub(super) fn made_id(path: &str) -> egui::Id {
    egui::Id::unique(("keyword-made-with", path.to_lowercase()))
}

/// The strengths a LoRA was used at in each photo, as text: all of them while the photos agree, else the lowest and the
/// highest. A photo whose file doesn't say is left out.
fn said(photos: &[Vec<f64>]) -> Option<String> {
    let mut recorded = photos.iter().filter(|strengths| !strengths.is_empty());
    let first = recorded.next()?;
    if recorded.all(|other| other == first) {
        return Some(first.iter().map(|s| lora_strength(*s)).collect::<Vec<_>>().join(", "));
    }
    let all = || photos.iter().flatten().copied();
    let (low, high) = (all().min_by(f64::total_cmp)?, all().max_by(f64::total_cmp)?);
    Some(format!("{} – {}", lora_strength(low), lora_strength(high)))
}

/// The word for `kind`, as the Info panel has it.
fn kind_name(kind: RecipeKind) -> &'static str {
    match kind {
        RecipeKind::Model => tr("Model"),
        RecipeKind::Refiner => tr("Refiner"),
        RecipeKind::Lora => tr("LoRA"),
        RecipeKind::Embedding => tr("Embedding"),
        RecipeKind::NegativeEmbedding => tr("Negative embedding"),
    }
}

/// A line of names, and the least width of one: what a finger or an unsteady hand can hit.
const LINE: f32 = 24.0;
/// The names stand this far in, after the word for their kind.
const COLUMN: f32 = 84.0;
/// The room at each side of a name, for the ring around it.
const PAD: f32 = 4.0;
/// The room between a name and the number of photos after it.
const COUNT_GAP: f32 = 6.0;

/// A name laid out: its place in the part, and its texts from the name on, each this far from its top left corner.
struct Placed {
    at: Rect,
    texts: Vec<(Vec2, Arc<Galley>)>,
    /// From where to where a line goes under the name.
    underline: (f32, f32),
    /// The name, with its strength, did not fit and is cut.
    cut: bool,
}

impl Placed {
    /// `made` in a line `room` wide, with a comma after it when another of its kind `follows`. Too long, the name is cut,
    /// and never its strength or its number of photos: when these leave the name no room, they stand under it, on as many
    /// lines as they need.
    fn new(ui: &Ui, made: &Made, room: f32, follows: bool) -> Self {
        let t = Tokens::get(ui.ctx());
        let (body, caption) = (Tokens::role(ui, TypeRole::Body), Tokens::role(ui, TypeRole::Caption));
        let text = |s: String, font: &egui::FontId, color: Color32| ui.painter().layout_no_wrap(s, font.clone(), color);
        let width = |galley: &Option<Arc<Galley>>| galley.as_ref().map_or(0.0, |g| g.size().x);
        let strength = made.strength.as_ref().map(|s| text(format!(" ({s})"), &body, t.text));
        let count =
            (!made.chip.on_all()).then(|| text(tr_format!("{have} of {of}", have = made.chip.have, of = made.chip.of), &caption, t.text_label));
        let comma = follows.then(|| text(",".to_owned(), &body, t.text));
        let counted = count.as_ref().map_or(0.0, |g| COUNT_GAP + g.size().x);
        let fixed = PAD + width(&strength) + counted + width(&comma) + PAD;
        let whole = made.name();
        let beside = |s: &str, more: f32| text(s.to_owned(), &body, t.text).size().x + more <= room;
        let under = made.strength.as_ref().filter(|_| fixed + LINE > room && !beside(&whole, fixed));
        let name = elide_end(&whole, |s| beside(s, if under.is_some() { PAD * 2.0 } else { fixed }));
        let cut = name != whole;
        let name = text(name, &body, t.text);
        let underline = (PAD, PAD + name.size().x);
        let level = |galley: &Galley| (LINE - galley.size().y) / 2.0;
        let mut texts = vec![(vec2(PAD, level(&name)), name)];
        // (where the next text goes: this far from the left, on the line that starts at `top`)
        let (mut x, mut top, mut right) = (underline.1, 0.0, underline.1);
        let strength = if let Some(s) = under {
            let galley = ui.painter().layout(format!("({s})"), body.clone(), t.text, room - PAD * 2.0);
            let row = |row: Option<&egui::epaint::text::PlacedRow>| row.map_or(Rect::ZERO, |row| row.rect());
            let (first, last) = (row(galley.rows.first()), row(galley.rows.last()));
            let at = LINE + (LINE - first.height()) / 2.0;
            right = right.max(PAD + galley.size().x);
            (x, top) = (PAD + last.right(), at + last.center().y - LINE / 2.0);
            texts.push((vec2(PAD, at), galley));
            if x + counted + PAD > room {
                (x, top) = (PAD - COUNT_GAP, top + LINE);
            }
            None
        } else {
            strength
        };
        for (gap, galley) in [(0.0, strength), (COUNT_GAP, count), (0.0, comma)] {
            if let Some(galley) = galley {
                x += gap;
                texts.push((vec2(x, top + level(&galley)), Arc::clone(&galley)));
                x += galley.size().x;
            }
        }
        let size = vec2((right.max(x) + PAD).max(LINE), top + LINE);
        Self { at: Rect::from_min_size(egui::Pos2::ZERO, size), texts, underline, cut }
    }
}

/// The part laid out in a width: where each name and each word for a kind goes, from its top left corner.
struct Plan {
    names: Vec<Placed>,
    kinds: Vec<(f32, Arc<Galley>)>,
    height: f32,
}

impl Plan {
    /// Each LoRA has a line. The names of another kind stand side by side, on more lines when they don't fit one.
    fn new(ui: &Ui, made: &[Made], width: f32) -> Self {
        let t = Tokens::get(ui.ctx());
        let left = COLUMN - PAD;
        let room = (width - left).max(LINE);
        let mut plan = Self { names: Vec::new(), kinds: Vec::new(), height: 0.0 };
        for group in made.chunk_by(|a, b| a.kind == b.kind) {
            let Some(first) = group.first() else { continue };
            let top = plan.height;
            let kind = ui.painter().layout(kind_name(first.kind).to_owned(), Tokens::role(ui, TypeRole::Body), t.text_label, left - PAD);
            // (the word's first line is level with the names')
            let line = kind.rows.first().map_or(kind.size().y, |row| row.rect().height());
            let kind_at = (LINE - line) / 2.0;
            let kind_height = kind_at * 2.0 + kind.size().y;
            plan.kinds.push((top + kind_at, kind));
            // (`bottom` is the lower edge of the line at `y`: a name with its strength under it makes it higher)
            let (mut x, mut y, mut bottom) = (0.0, top, top);
            for (i, made) in group.iter().enumerate() {
                let alone = made.kind == RecipeKind::Lora;
                let mut name = Placed::new(ui, made, room, !alone && i + 1 < group.len());
                if i > 0 && (alone || x + name.at.width() > room) {
                    (x, y) = (0.0, bottom);
                }
                name.at = name.at.translate(vec2(left + x, y));
                x += name.at.width();
                bottom = bottom.max(name.at.bottom());
                plan.names.push(name);
            }
            plan.height = bottom.max(top + kind_height);
        }
        plan
    }

    /// The name that Up or Down (`arrow`) leads to from the one at `from`: the nearest on the next line. None at the edge.
    fn next_line(&self, from: usize, arrow: NavMove) -> Option<usize> {
        let from = self.names.get(from)?.at;
        let ahead = |r: &Rect| if arrow == NavMove::Up { from.top() - r.top() } else { r.top() - from.top() };
        let across = |r: &Rect| (r.center().x - from.center().x).abs();
        let others = self.names.iter().map(|name| name.at).enumerate().filter(|(_, r)| ahead(r) > 0.0);
        others.min_by(|(_, a), (_, b)| ahead(a).total_cmp(&ahead(b)).then(across(a).total_cmp(&across(b)))).map(|(i, _)| i)
    }
}

/// Made with, for the selected photos: nothing without a name to show.
pub(super) fn show(app: &mut LightcraftApp, ui: &mut Ui, selection: &[PhotoId]) {
    let with = app.caches.made_with(&app.session.catalog, selection);
    if !with.made.is_empty() {
        names(app, ui, &with);
    }
    keep_focus(app, ui, selection, &[Part::MadeWith]);
}

/// The part's title, and its names under it.
fn names(app: &mut LightcraftApp, ui: &mut Ui, with: &MadeWith) {
    let gap = craft::ui::runtime::env::Env::of(ui).tokens.space.gap;
    ui.add_space(gap.item);
    Divider::horizontal().show(ui);
    ui.add_space(gap.item);
    note(ui, tr("Made with").to_owned(), TypeRole::Caption, Shade::Muted);
    ui.add_space(gap.row);
    let width = ui.available_width();
    let plan = Plan::new(ui, &with.made, width);
    let (_, area) = ui.allocate_space(vec2(width, plan.height));
    for (y, kind) in &plan.kinds {
        ui.painter().galley(pos2(area.left(), area.top() + y), Arc::clone(kind), Color32::PLACEHOLDER);
    }
    let shown = Names::new(tr("Made with")).show_at(ui, area, |ui, _| {
        let each = with.made.iter().zip(&plan.names);
        each.map(|(made, placed)| name(ui, made, placed, area)).collect::<Vec<_>>()
    });
    if measuring(ui) {
        return;
    }
    crate::widgets::register_response("madeWith", area, &shown.output);
    for (at, (made, name)) in with.made.iter().zip(shown.inner.unwrap_or_default()).enumerate() {
        saw(ui.ctx(), Part::MadeWith, &made.chip.path);
        let to = name.arrow.and_then(|arrow| with.made.get(plan.next_line(at, arrow)?));
        if let Some(to) = to {
            request(ui.ctx(), FocusTarget::Id(made_id(&to.chip.path)));
            ui.ctx().request_repaint();
        }
        act(app, ui, &made.chip.path, &name);
    }
}

/// Shows the name of `made` where the plan has it in `area`.
fn name(ui: &mut Ui, made: &Made, placed: &Placed, area: Rect) -> NameOutput {
    let whole = made.name();
    let strength = made.strength.as_ref();
    let count = (!made.chip.on_all()).then(|| tr_format!("On {have} of {of} selected photos", have = made.chip.have, of = made.chip.of));
    let mut tip = tr("Show Photos with Keyword").to_owned();
    let full = placed.cut.then(|| strength.map_or_else(|| whole.clone(), |s| format!("{whole} ({s})")));
    for line in full.iter().chain(&count) {
        tip.push('\n');
        tip.push_str(line);
    }
    let said: Vec<String> = strength.map(|s| tr_format!("Strength {strength}", strength = s)).into_iter().chain(count).collect();
    let mut leaf = Name {
        common: Common::new(),
        focus: Tokens::get(ui.ctx()).focus,
        ink: Tokens::get(ui.ctx()).text,
        texts: placed.texts.clone(),
        underline: placed.underline,
        opacity: ui.opacity(),
        arrow: None,
    }
    .id(made_id(&made.chip.path))
    .label(format!("{whole}, {}", kind_name(made.kind)))
    .tooltip(tip);
    if !said.is_empty() {
        leaf = leaf.description(said.join(", "));
    }
    leaf.show_at(ui, placed.at.translate(area.min.to_vec2()))
}

/// Does the work of the drawn name of the keyword `path`: a click, Return and Space show its photos, and so does the one
/// row of its menu.
fn act(app: &mut LightcraftApp, ui: &mut Ui, path: &str, name: &NameOutput) {
    let response = &name.response;
    crate::widgets::register_response(format!("madeWith:{path}"), response.rect, response);
    if ui.is_enabled() && craft::ui::contract::clicked(response) && super::mouse::once(response) {
        // (the key would go on to whatever has the focus in the photos shown)
        crate::shortcuts::use_up_held_keys(ui.ctx());
        show_photos(app, path);
    }
    // While photos are carried (dragged from the grid) a right-click opens nothing here.
    if response.secondary_clicked() && crate::widgets::carrying(ui.ctx()) {
        return;
    }
    Menu::context(tr("Keyword"), response).id_salt(("made-with-menu", path.to_lowercase())).show(ui, |ui, _| {
        let row = MenuItem::new(tr("Show Photos with Keyword").replace('&', "&&")).id_salt("show").show(ui);
        if measuring(ui) {
            return;
        }
        crate::widgets::register_response("madeWithMenu:show", row.response.rect, &row.response);
        if row.ran {
            crate::shortcuts::use_up_held_keys(ui.ctx());
            show_photos(app, path);
        }
    });
}

#[derive(Clone, Debug, PartialEq, ComponentStyle)]
struct NamesStyle {
    #[style(metrics)]
    metrics: Metrics,
}

/// The names together: one Tab stop. Left, Right, Home and End go through them in order. The framework doesn't know where
/// they stand, so Up and Down come from the name that has the focus ([`Name::arrow`]) and [`Plan::next_line`] has the way.
#[derive(Component)]
#[component(container)]
struct Names {
    #[common]
    common: Common,
    #[container]
    props: ContainerProps,
}

impl Names {
    fn new(label: &str) -> Self {
        let roving = Roving::new(NavShape::Flat).arrows(Arrows::Horizontal);
        Self { common: Common::new(), props: ContainerProps::new().roving(roving) }.label(label.to_owned())
    }
}

impl Component for Names {
    const ROLE: Role = Role::GROUP;
    const PARTS: bool = false;
    type Style = NamesStyle;
    type Output = Response;

    fn style(_: &StyleCx<'_>, _: NamesStyleKey) -> NamesStyle {
        NamesStyle { metrics: Metrics::new() }
    }

    fn sense(&self) -> craft::behavior::Sense {
        craft::behavior::Sense::empty()
    }

    fn finish(self, cx: Cx<'_, Self>) -> Response {
        cx.response.clone()
    }
}

impl Container for Names {}

#[derive(Clone, Debug, PartialEq, ComponentStyle)]
struct NameStyle {
    #[style(focus)]
    focus: FocusLook,
    #[style(metrics)]
    metrics: Metrics,
}

/// A name, with its strength and its number of photos.
#[derive(Component)]
struct Name {
    #[common]
    common: Common,
    #[style_key]
    focus: Color32,
    ink: Color32,
    texts: Vec<(Vec2, Arc<Galley>)>,
    underline: (f32, f32),
    opacity: f32,
    /// Up or Down, pressed on it in this pass.
    arrow: Option<NavMove>,
}

impl Component for Name {
    const ROLE: Role = Role::BUTTON;
    const OVERLAYS: bool = false;
    const PARTS: bool = false;
    const KEYS: KeyUse = KeyUse::of(Input::Pointer).with_moves();
    type Style = NameStyle;
    type Output = NameOutput;

    fn style(_: &StyleCx<'_>, key: NameStyleKey) -> NameStyle {
        // (inside the name's room, so that the edge of a narrow panel never hides it)
        NameStyle { focus: FocusLook::new(Stroke::new(2.0, key.focus), -1.0), metrics: Metrics::new() }
    }

    fn measure(&mut self, _: &MeasureCx<'_, Self>) -> Vec2 {
        Vec2::splat(LINE)
    }

    fn update(&mut self, cx: &mut Cx<'_, Self>) {
        cx.join_roving();
        while let Some((arrow, _)) = cx.intents().take_move_where(|mv, _| matches!(mv, NavMove::Up | NavMove::Down)) {
            self.arrow = Some(arrow);
        }
    }

    fn paint(&mut self, ui: &mut PaintUi<'_>, cx: &Cx<'_, Self>) {
        let r = cx.rect;
        let mut shapes: Vec<Shape> = Vec::new();
        for (at, galley) in &self.texts {
            shapes.push(TextShape::new(r.min + *at, Arc::clone(galley), self.ink).with_opacity_factor(self.opacity).into());
        }
        let bottom = self.texts.first().map_or(r.bottom(), |(at, name)| r.top() + at.y + name.size().y);
        if cx.response.hovered() {
            let (from, to) = self.underline;
            let line = [pos2(r.left() + from, bottom - 1.0), pos2(r.left() + to, bottom - 1.0)];
            shapes.push(Shape::line_segment(line, Stroke::new(1.0, self.ink.gamma_multiply(self.opacity))));
        }
        ui.reserve_slot(cx.visible).extend(&cx.response.ctx, shapes);
    }

    fn finish(self, cx: Cx<'_, Self>) -> NameOutput {
        NameOutput { response: cx.response.clone(), arrow: self.arrow }
    }
}

struct NameOutput {
    response: Response,
    arrow: Option<NavMove>,
}

impl Outcome for NameOutput {
    type Value = NoValue;

    fn response(&self) -> &Response {
        &self.response
    }
}

#[cfg(test)]
mod tests {
    use super::said;

    /// The photos' strengths are listed while the photos agree, and given as a range when they don't; a photo whose file
    /// doesn't say counts for neither.
    #[test]
    fn strengths_are_listed_or_a_range() {
        let of = |photos: &[&[f64]]| said(&photos.iter().map(|p| p.to_vec()).collect::<Vec<_>>());
        assert_eq!(of(&[&[], &[]]), None);
        assert_eq!(of(&[&[0.8], &[]]).as_deref(), Some("0.8"));
        assert_eq!(of(&[&[0.5, 0.8], &[0.5, 0.8]]).as_deref(), Some("0.5, 0.8"));
        assert_eq!(of(&[&[0.5, 0.8], &[], &[0.3]]).as_deref(), Some("0.3 – 0.8"));
        assert_eq!(of(&[&[1.0], &[-0.5]]).as_deref(), Some("-0.5 – 1"));
    }
}
