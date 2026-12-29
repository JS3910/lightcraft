//! A keyword on the selected photos: a blue capsule with the keyword's name and a × at its end. Nothing else in the panel
//! looks like it. One that only some of the photos have is an edge without a fill, and says how many have it.

use std::sync::Arc;

use craft::behavior::{Metrics, NavMove};
use craft::theme::{Stateful, States, TypeRole};
use craft::ui::contract::overlay::opened_from;
use craft::ui::contract::{Access, Common, Component, Cx, MeasureCx, NoValue, Outcome, PaintUi, Props as _, Role, Show as _};
use craft::ui::runtime::access::PopupKind;
use craft::ui::runtime::focus::KeyUse;
use craft::ui::style::{ComponentStyle, FocusLook, StyleCx, SurfaceLook};
use egui::epaint::TextShape;
use egui::text::{LayoutJob, TextFormat};
use egui::{Color32, CornerRadius, Galley, Rect, Response, Shape, Stroke, Ui, Vec2, pos2, vec2};

use super::group::Members;
use super::model::{capsule_name, spoken_name};
use super::on_photo::{chip_id, cross_id};
use crate::theme::Tokens;
use crate::widgets::{measuring, member_keys, take_arrow};

/// A capsule is this tall, and round at both ends.
pub(super) const HEIGHT: f32 = 24.0;
const RADIUS: u8 = 12;
/// The room before the name.
const PAD: f32 = 10.0;
/// The × at a capsule's end is a target this wide, and as tall as the capsule.
const CROSS_W: f32 = 26.0;
/// The name before it is a target at least this wide.
const NAME_W: f32 = 24.0;
/// The room between the name and the number of photos after it.
const COUNT_GAP: f32 = 8.0;
/// The room a capsule needs besides its name and count.
pub(super) const EDGES: f32 = PAD + CROSS_W;

/// Which part of a capsule a [`Part`] is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Face {
    /// The capsule, with the name; it opens the keyword's menu.
    Name,
    /// The × over its end.
    Cross,
}

/// The colours a part shows, all from the theme.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Palette {
    fill: Color32,
    /// The fill under the pointer and while the menu is open.
    lit: Color32,
    edge: Color32,
    /// The keyword's own name, and the × under the pointer.
    ink: Color32,
    /// The levels above it, the count and the ×.
    dim: Color32,
    focus: Color32,
}

impl Palette {
    fn new(ui: &Ui, partial: bool) -> Self {
        let t = Tokens::get(ui.ctx());
        let (fill, lit, ink) =
            if partial { (Color32::TRANSPARENT, t.hover, t.text) } else { (t.capsule, t.capsule.lerp_to_gamma(t.capsule_text, 0.1), t.capsule_text) };
        Self { fill, lit, edge: t.accent, ink, dim: t.text_label, focus: t.focus }
    }
}

#[derive(Clone, Debug, PartialEq, ComponentStyle)]
struct PartStyle {
    #[style(surface)]
    surface: SurfaceLook,
    #[style(focus)]
    focus: FocusLook,
    #[style(metrics)]
    metrics: Metrics,
}

#[derive(Component)]
struct Part {
    #[common]
    common: Common,
    #[style_key]
    palette: Palette,
    #[style_key]
    face: Face,
    /// The texts of the name's part, left to right, each this far from the capsule's left edge.
    texts: Vec<(f32, Arc<Galley>)>,
    opacity: f32,
    /// The arrow key pressed on it in this pass.
    arrow: Option<NavMove>,
}

impl Component for Part {
    const ROLE: Role = Role::BUTTON;
    const OVERLAYS: bool = false;
    const PARTS: bool = false;
    type Style = PartStyle;
    type Output = PartOutput;

    fn style(cx: &StyleCx<'_>, key: PartStyleKey) -> PartStyle {
        let p = key.palette;
        let color = |value: Color32| cx.color(craft::theme::Rgba::from(value));
        let (surface, ring) = match key.face {
            Face::Name => {
                let fill = Stateful::new(color(p.fill)).off(States::new(color(p.fill), color(p.lit), color(p.lit), color(p.fill)));
                // (2 points clear of the edge: in the light themes the two have the same colour)
                (SurfaceLook::new(fill).border(Stateful::new(color(p.edge)), 1.0), 4.0)
            }
            // (around the ×, clear of the name before it and of the capsule's edge)
            Face::Cross => (SurfaceLook::new(Stateful::new(color(Color32::TRANSPARENT))), -4.0),
        };
        PartStyle {
            surface: surface.radius(CornerRadius::same(RADIUS)),
            focus: FocusLook::new(Stroke::new(2.0, p.focus), ring),
            metrics: Metrics::new(),
        }
    }

    fn measure(&mut self, _: &MeasureCx<'_, Self>) -> Vec2 {
        vec2(CROSS_W, HEIGHT)
    }

    fn keys(&self) -> KeyUse {
        member_keys(Self::KEYS)
    }

    fn update(&mut self, cx: &mut Cx<'_, Self>) {
        cx.join_roving();
        self.arrow = take_arrow(cx);
    }

    fn access(&self, access: &mut Access, cx: &Cx<'_, Self>) {
        if self.face == Face::Name {
            access.has_popup(PopupKind::Menu).expanded(opened_from(&cx.ctx, cx.response.id));
        }
    }

    fn paint(&mut self, ui: &mut PaintUi<'_>, cx: &Cx<'_, Self>) {
        let ink = |color: Color32| color.gamma_multiply(self.opacity);
        let r = cx.rect;
        let shapes: Vec<Shape> = match self.face {
            Face::Name => self
                .texts
                .iter()
                .map(|(x, galley)| {
                    let at = pos2(r.left() + x, r.center().y - galley.size().y / 2.0);
                    TextShape::new(at, Arc::clone(galley), self.palette.ink).with_opacity_factor(self.opacity).into()
                })
                .collect(),
            Face::Cross => {
                let hovered = cx.response.hovered();
                let stroke = Stroke::new(1.3, ink(if hovered { self.palette.ink } else { self.palette.dim }));
                let arm = |dx: f32, dy: f32| Shape::line_segment([r.center() - vec2(dx, dy), r.center() + vec2(dx, dy)], stroke);
                let disc = hovered.then(|| Shape::circle_filled(r.center(), 9.0, ink(self.palette.edge.gamma_multiply(0.35))));
                disc.into_iter().chain([arm(3.5, 3.5), arm(3.5, -3.5)]).collect()
            }
        };
        ui.reserve_slot(cx.visible).extend(&cx.response.ctx, shapes);
    }

    fn finish(self, cx: Cx<'_, Self>) -> PartOutput {
        PartOutput { response: cx.response.clone(), arrow: self.arrow }
    }
}

struct PartOutput {
    response: Response,
    arrow: Option<NavMove>,
}

impl PartOutput {
    fn clicked(&self) -> bool {
        craft::ui::contract::clicked(&self.response)
    }
}

impl Outcome for PartOutput {
    type Value = NoValue;

    fn response(&self) -> &Response {
        &self.response
    }
}

/// A capsule laid out for a row: its texts and its width.
pub(super) struct Capsule {
    texts: Vec<(f32, Arc<Galley>)>,
    palette: Palette,
    pub(super) width: f32,
}

impl Capsule {
    /// The capsule that shows `name` (a keyword's path, or the end of it) and, when only some of the selected photos have
    /// the keyword, `count` ("1 of 2"), in a row `row_w` wide. Too long, the name gives way, its upper levels first.
    pub(super) fn new(ui: &Ui, name: &str, count: Option<&str>, row_w: f32) -> Self {
        let palette = Palette::new(ui, count.is_some());
        let font = Tokens::role(ui, TypeRole::Body);
        let count = count.map(|text| ui.painter().layout_no_wrap(text.to_owned(), Tokens::role(ui, TypeRole::Caption), palette.dim));
        let count_w = count.as_ref().map_or(0.0, |galley| COUNT_GAP + galley.size().x);
        let measure = |s: &str| ui.painter().layout_no_wrap(s.to_owned(), font.clone(), Color32::WHITE).size().x;
        let (above, own) = capsule_name(name, (row_w - EDGES - count_w).max(24.0), measure);
        let mut job = LayoutJob::default();
        job.append(&above, 0.0, TextFormat::simple(font.clone(), palette.dim));
        job.append(&own, 0.0, TextFormat::simple(font.clone(), palette.ink));
        let named = ui.painter().layout_job(job);
        let name_w = named.size().x;
        let texts = std::iter::once((PAD, named)).chain(count.map(|galley| (PAD + name_w + COUNT_GAP, galley))).collect();
        Self { texts, palette, width: (EDGES + name_w + count_w).max(NAME_W + CROSS_W) }
    }

    /// Shows the capsule of the keyword `path` in `rect`, its name and its × as two of the group's `members`. `tip` is the
    /// name's tooltip, and `count` what a screen reader hears of the photos that have it, when not all do. The two answer
    /// under ids of their keyword, so an open menu stays with it when the capsules change. A screen reader says the
    /// keyword's own name first, however much of the path the capsule shows.
    pub(super) fn show(&self, ui: &mut Ui, rect: Rect, members: &mut Members, path: &str, (tip, count): (String, Option<String>)) -> Drawn {
        let part = |face, texts| Part { common: Common::new(), palette: self.palette, face, texts, opacity: ui.opacity(), arrow: None };
        let (name, cross) = (part(Face::Name, self.texts.clone()), part(Face::Cross, Vec::new()));
        let spoken = spoken_name(path);
        let mut name = name.id(chip_id(path)).label(spoken.clone()).tooltip(tip);
        if let Some(count) = count {
            name = name.description(count);
        }
        let name = name.show_at(ui, rect);
        let opened = !measuring(ui) && ui.is_enabled() && name.clicked();
        // The name's part spans the capsule, to be its face and to have the ring around it; the × lies over its end and
        // takes the press there. The name answers as the rest.
        let split = rect.right() - CROSS_W;
        let named = name.arrow;
        let mut body = name.response;
        body.rect = Rect::from_min_max(rect.min, pos2(split, rect.bottom()));
        body.interact_rect = body.interact_rect.intersect(body.rect);
        let cross = cross
            .id(cross_id(path))
            .label(crate::i18n::tr_format!("Remove “{name}”", name = spoken))
            .tooltip(crate::i18n::tr("Remove from Selected Photos").to_owned())
            .show_at(ui, Rect::from_min_max(pos2(split, rect.top()), rect.max));
        let key = path.to_lowercase();
        members.add((&key, "name"), &body, body.rect, named);
        members.add((&key, "remove"), &cross.response, cross.response.rect, cross.arrow);
        let removed = !measuring(ui) && ui.is_enabled() && cross.clicked();
        Drawn { body, opened, cross: cross.response, removed }
    }
}

/// What [`Capsule::show`] drew: the responses of the name and the ×, and what this pass did with them.
pub(super) struct Drawn {
    pub(super) body: Response,
    /// The name was clicked, or pressed with a key: it opens or closes the menu.
    pub(super) opened: bool,
    pub(super) cross: Response,
    pub(super) removed: bool,
}
