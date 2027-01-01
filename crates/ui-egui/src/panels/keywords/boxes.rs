//! What the panel's boxes share: the frame, the title with its fold, and the names their folds are kept under.
//!
//! A box is [`framed`]: a title ([`fold_title`], or [`plain_title`] without a fold), then its [`contents`].
//! [`fold_box`] is all three for the usual box.

use craft::theme::{Space, TypeRole};
use egui::epaint::RectShape;
use egui::{Align2, Rangef, Rect, Sense, Shape, Stroke, StrokeKind, Ui, pos2, vec2};

use super::model::chip_label;
use crate::LightcraftApp;
use crate::icons::{Icon, paint};
use crate::state::UiState;
use crate::theme::Tokens;
use crate::widgets::{HitArea, PANEL_LEFT, PANEL_RIGHT, measuring, panel_margin};

/// The fold of the panel's own title, Keywords, with every box in it except All Keywords.
pub(crate) const PANEL: &str = "keywording";
/// The boxes' folds ([`UiState::folded_sections`], and `section:<fold>` for their titles). On This Photo has none.
pub(crate) const SET: &str = "keywordSet";
pub(crate) const SUGGESTIONS: &str = "keywordSuggestions";
pub(crate) const TAGGING: &str = "keywordTagging";
pub(crate) const LIST: &str = "keywordList";

/// A box's title is this tall.
const TITLE_H: f32 = 32.0;
/// From a box's edge to its contents, which line up with the panel's own title and rows.
const INSET: f32 = 1.0 + Space::S8.px();

/// Opens the box `fold`, and the panel's own fold when the box is inside it: for a command that leads there.
pub(crate) fn open_box(ui: &mut UiState, fold: &str) {
    ui.folded_sections.retain(|s| s != fold && (fold == LIST || s != PANEL));
}

/// From side to side of a box's frame, in the panel drawn by `ui`.
fn sides(ui: &Ui) -> Rangef {
    let panel = ui.max_rect();
    Rangef::new(panel.left() + PANEL_LEFT - INSET, panel.right() - PANEL_RIGHT + INSET)
}

/// Draws `body`, which is as wide as the panel, with a box's frame around it.
pub(in crate::panels) fn framed(ui: &mut Ui, body: impl FnOnce(&mut Ui)) {
    let edge = Tokens::get(ui.ctx()).field_border;
    let frame = ui.painter().add(Shape::Noop);
    let top = ui.cursor().top();
    body(ui);
    let rect = Rect::from_x_y_ranges(sides(ui), top..=ui.cursor().top());
    ui.painter().set(frame, RectShape::stroke(rect, 4.0, Stroke::new(1.0, edge), StrokeKind::Inside));
    ui.add_space(Space::S8.px());
}

/// The room between a box's title and its lower edge, inside its side margins.
pub(super) fn contents(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    egui::Frame::NONE.inner_margin(panel_margin(0.0, Space::S12.px())).show(ui, add);
}

/// A box that folds: its frame, its title (in English) and, while it is open, its contents.
pub(super) fn fold_box(app: &mut LightcraftApp, ui: &mut Ui, fold: &str, title: &str, add: impl FnOnce(&mut LightcraftApp, &mut Ui)) {
    framed(ui, |ui| {
        if fold_title(app, ui, fold, crate::i18n::tr(title)).open {
            contents(ui, |ui| add(app, ui));
        }
    });
}

/// What [`fold_title`] drew.
pub(in crate::panels) struct Title {
    pub(in crate::panels) open: bool,
    pub(in crate::panels) rect: Rect,
}

/// The title of a box that folds shut and open (`section:<fold>`), showing `title`, already translated.
pub(in crate::panels) fn fold_title(app: &mut LightcraftApp, ui: &mut Ui, fold: &str, title: &str) -> Title {
    let t = Tokens::get(ui.ctx());
    let rect = title_rect(ui);
    let open = !app.ui.section_folded(fold);
    // (folded, the box of a mode that is on says so in its title)
    let tagging = app.session.tagging().filter(|_| fold == TAGGING && !open).map(|k| k.replace('|', " › "));
    let name = match &tagging {
        Some(k) => format!("{title}, {}", crate::i18n::tr_format!("Tagging with {keyword}", keyword = format!("“{k}”"))),
        None => title.to_owned(),
    };
    let heading = &mut crate::widgets::heading(ui, rect, 3, &name);
    let shown = HitArea::new(name, egui::Id::unique(("keyword-box", fold))).widget(format!("section:{fold}")).expanded(open).show_at(heading, rect);
    if shown.hovered() {
        ui.painter().rect_filled(rect.shrink(1.0), 3.0, t.hover.gamma_multiply(0.4));
    }
    let chevron = Rect::from_center_size(pos2(rect.right() - INSET - 7.0, rect.center().y), vec2(14.0, 14.0));
    match &tagging {
        Some(k) => paint_mode(ui, rect.with_max_x(chevron.left() - Space::S8.px()), title, k),
        None => paint_title(ui, rect, title),
    }
    paint(ui.painter(), chevron, if open { Icon::ChevronDown } else { Icon::ChevronRight }, t.icon);
    shown.face_under_ring();
    if !measuring(ui) && shown.clicked() && super::mouse::once(&shown.response) {
        // (held down, the key would open and fold it over and over)
        crate::shortcuts::use_up_held_keys(ui.ctx());
        app.ui.toggle_folded(fold);
    }
    Title { open, rect }
}

/// The title of a box without a fold, a heading to screen readers, with `tip` as its tooltip and description.
pub(super) fn plain_title(ui: &mut Ui, title: &str, tip: Option<&str>) -> egui::Response {
    let (row, response) = ui.allocate_exact_size(vec2(ui.available_width(), TITLE_H), Sense::hover());
    let rect = Rect::from_x_y_ranges(sides(ui), row.y_range());
    paint_title(ui, rect, title);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, title));
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_role(egui::accesskit::Role::Heading);
        node.set_level(3);
        node.clear_value();
        node.set_label(title);
        if let Some(tip) = tip {
            node.set_description(tip);
        }
    });
    match tip {
        Some(tip) => response.on_hover_text(tip),
        None => response,
    }
}

/// Takes the room of a title, as wide as the box.
fn title_rect(ui: &mut Ui) -> Rect {
    let (_, row) = ui.allocate_space(vec2(ui.available_width(), TITLE_H));
    Rect::from_x_y_ranges(sides(ui), row.y_range())
}

/// The title of a box whose mode is on: `title`, and at the right end of `rect` an amber sign with a brush and the keyword
/// `path` being given. Where both don't fit the keyword matters more: it goes by its own name, and the title is cut.
fn paint_mode(ui: &Ui, rect: Rect, title: &str, path: &str) {
    const ICON: f32 = 12.0;
    const PAD: f32 = 6.0;
    let t = Tokens::get(ui.ctx());
    let font = Tokens::role(ui, TypeRole::Caption);
    let width = |s: &str| ui.painter().layout_no_wrap(s.to_owned(), font.clone(), t.tagging_text).size().x;
    let around = ICON + PAD * 2.5;
    let (left, middle, gap) = (rect.left() + INSET, rect.center().y, Space::S8.px());
    let cut_title = |room: f32| crate::widgets::one_line(ui.painter(), title, Tokens::role(ui, TypeRole::BodyStrong), t.text, room);
    let beside = rect.right() - left - cut_title(f32::INFINITY).size().x - gap - around;
    let name = path.rsplit(" › ").next().unwrap_or(path);
    let shown = if width(name) <= beside {
        chip_label(path, beside, width)
    } else {
        let room = ((rect.right() - left) / 2.0 - around).max(0.0);
        crate::widgets::elide_end(name, |s| width(s) <= room)
    };
    let rect = Rect::from_x_y_ranges(rect.right() - around - width(&shown)..=rect.right(), middle - 10.0..=middle + 10.0);
    let titled = cut_title(rect.left() - gap - left);
    ui.painter().galley(pos2(left, middle - titled.size().y / 2.0), titled, t.text);
    ui.painter().rect(rect, 4.0, t.tagging, Stroke::new(1.0, t.tagging_border), StrokeKind::Inside);
    paint(ui.painter(), Rect::from_min_size(pos2(rect.left() + PAD, middle - ICON / 2.0), vec2(ICON, ICON)), Icon::Brush, t.tagging_text);
    ui.painter().text(pos2(rect.right() - PAD, middle), Align2::RIGHT_CENTER, shown, font.clone(), t.tagging_text);
}

fn paint_title(ui: &Ui, rect: Rect, title: &str) {
    let color = Tokens::get(ui.ctx()).text;
    let at = pos2(rect.left() + INSET, rect.center().y);
    ui.painter().text(at, Align2::LEFT_CENTER, title, Tokens::role(ui, TypeRole::BodyStrong), color);
}
