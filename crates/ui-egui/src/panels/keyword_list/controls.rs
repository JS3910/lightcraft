//! Actual All Keywords controls on the SDK component pipeline, not native focus proxies.
//! The controls of every row are members of one group, a single Tab stop, and report the keys that go between rows.
use std::ops::Deref;

use craft::behavior::{Metrics, NavMove, PressPhase, Sense};
use craft::keymap::{Chord, Key};
use craft::ui::contract::{Common, Component, Cx, Focus as _, NoValue, Outcome, PaintUi, Pointer as _, Props as _, Role, Show as _};
use craft::ui::runtime::access::{Access, SetPosition};
use craft::ui::runtime::focus::{ActivateKeys, FocusShape, KeyUse};
use craft::ui::style::{ComponentStyle, Flags, FocusLook, StyleCx};
use egui::{Color32, Rect, Response, Shape, Stroke, StrokeKind, Ui, vec2};

use super::Tick;
use crate::theme::Tokens;
use crate::widgets::{member_keys, take_step};

/// The tick box stands this far inside the area that takes its clicks.
pub(super) const TICK_ROOM: f32 = 5.0;

/// The key that ticks the focused row.
const SPACE: &[Chord] = &[Chord::plain(Key::Space)];

#[derive(Clone, Copy)]
pub(super) enum Face {
    /// `place`: the row's place in the whole list, rows out of view and not built too, so screen
    /// readers can say how long the list is.
    /// `state`: whether the photos have its keyword, for a screen reader on the row.
    Row {
        selected: bool,
        place: SetPosition,
        state: Tick,
    },
    Disclosure {
        open: bool,
        can_fold: bool,
    },
    /// `on`: there are photos to tick for.
    Check {
        state: Tick,
        on: bool,
    },
    Arrow {
        revealed: bool,
    },
}

#[derive(Clone, Debug, PartialEq, ComponentStyle)]
struct ControlStyle {
    #[style(focus)]
    focus: FocusLook,
    #[style(metrics)]
    metrics: Metrics,
}

#[derive(Component)]
struct KeywordControl {
    #[common]
    common: Common,
    #[style_key]
    focus: Color32,
    face: Face,
    tokens: Tokens,
    opacity: f32,
    /// The key pressed on it in this pass that goes to another row, or opens or closes this one.
    step: Option<NavMove>,
    /// Space was pressed on the row in this pass.
    space: bool,
}

impl Component for KeywordControl {
    const ROLE: Role = Role::BUTTON;
    const ALT_ROLES: &'static [Role] = &[Role::LIST_ITEM, Role::CHECK_BOX];
    const PARTS: bool = false;
    type Style = ControlStyle;
    type Output = ControlOutput;

    fn style(_: &StyleCx<'_>, key: KeywordControlStyleKey) -> ControlStyle {
        ControlStyle { focus: FocusLook::new(Stroke::new(1.5, key.focus), -2.0), metrics: Metrics::new() }
    }

    fn sense(&self) -> Sense {
        let mut sense = Sense::CLICK | Sense::FOCUS;
        // A tick captures its own drag but never turns it into a keyword drag. A secondary
        // or middle row drag is supported by the SDK press machine too, as on the native row.
        if matches!(self.face, Face::Row { .. } | Face::Check { .. }) {
            sense |= Sense::DRAG;
        }
        sense
    }

    fn keys(&self) -> KeyUse {
        member_keys(match self.face {
            Face::Row { .. } => Self::KEYS.with_activate(ActivateKeys::Enter).with_claims(SPACE),
            _ => Self::KEYS,
        })
    }

    fn update(&mut self, cx: &mut Cx<'_, Self>) {
        cx.join_roving();
        self.step = take_step(cx);
        if matches!(self.face, Face::Row { .. }) {
            self.space = cx.take_claimed(Chord::plain(Key::Space));
            let r = super::face(cx.rect);
            cx.focus_shape(FocusShape::Polygon(vec![r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom()]));
        }
    }

    fn flags(&self) -> Flags {
        let ticked = |state: Tick| match state {
            Tick::All => Flags::CHECKED,
            Tick::Some => Flags::MIXED,
            Tick::No => Flags::empty(),
        };
        match self.face {
            Face::Row { selected, state, .. } => ticked(state) | if selected { Flags::SELECTED } else { Flags::empty() },
            Face::Check { state, .. } => ticked(state),
            _ => Flags::empty(),
        }
    }

    fn access(&self, access: &mut Access, _: &Cx<'_, Self>) {
        match self.face {
            Face::Row { place, .. } => {
                access.role(Role::LIST_ITEM).position(place);
                if let Some(level) = place.level {
                    access.level(level);
                }
            }
            Face::Check { .. } => {
                access.role(Role::CHECK_BOX);
            }
            Face::Disclosure { open, .. } => {
                access.expanded(open);
            }
            Face::Arrow { .. } => {}
        }
    }

    fn paint(&mut self, ui: &mut PaintUi<'_>, cx: &Cx<'_, Self>) {
        let t = self.tokens;
        let ink = |color: Color32| color.gamma_multiply(self.opacity);
        let r = cx.rect;
        let hover = cx.response.hovered();
        let mut shapes = Vec::with_capacity(3);
        match self.face {
            Face::Row { selected, .. } => {
                let inner = super::face(r);
                if selected || hover {
                    shapes.push(Shape::rect_filled(inner, 4.0, if selected { ink(t.canvas) } else { ink(t.hover).gamma_multiply(0.6) }));
                }
            }
            Face::Disclosure { open, can_fold } => {
                shapes.push(chevron(r, open, if hover && can_fold { ink(t.text) } else { ink(t.text_dim) }));
            }
            Face::Check { state, on } => {
                let boxr = r.shrink(TICK_ROOM);
                // (filled: on the photos, on all of them or on some)
                let mark = match state {
                    Tick::All => Some(vec![vec2(3.0, 7.2), vec2(5.8, 10.0), vec2(11.0, 4.4)]),
                    Tick::Some => Some(vec![vec2(3.5, 7.0), vec2(10.5, 7.0)]),
                    Tick::No => None,
                };
                if let Some(mark) = mark {
                    shapes.push(Shape::rect_filled(boxr, 3.0, ink(t.accent)));
                    shapes.push(Shape::line(mark.into_iter().map(|by| boxr.min + by).collect(), Stroke::new(1.6, ink(t.on_accent))));
                } else {
                    let edge = match (on, hover) {
                        (false, _) => ink(t.text_dim).gamma_multiply(0.5),
                        (true, false) => ink(t.text_label),
                        (true, true) => ink(t.text),
                    };
                    shapes.push(Shape::rect_stroke(boxr, 3.0, Stroke::new(1.0, edge), StrokeKind::Inside));
                }
            }
            Face::Arrow { revealed } => {
                if revealed || hover || cx.response.has_focus() {
                    shapes.push(chevron(r, false, if hover { ink(t.text) } else { ink(t.text_dim) }));
                }
            }
        }
        ui.reserve_slot(cx.visible).extend(&cx.response.ctx, shapes);
    }

    fn finish(self, cx: Cx<'_, Self>) -> ControlOutput {
        let clicks = if cx.activation().is_some() {
            match cx.press().phase {
                PressPhase::Release { start, click: true, .. } => start.clicks,
                _ => 1,
            }
        } else {
            0
        };
        let cancelled = matches!(cx.press().phase, PressPhase::Cancel { .. });
        ControlOutput { response: cx.response.clone(), clicks, cancelled, step: self.step, space: self.space }
    }
}

fn chevron(rect: Rect, down: bool, ink: Color32) -> Shape {
    // Same 20-unit artwork and 16-point cap as icons::{ChevronDown, ChevronRight}.
    let side = rect.width().min(rect.height()).min(16.0);
    let r = Rect::from_center_size(rect.center(), vec2(side, side));
    let k = side / 20.0;
    let points = if down { [(5.0, 7.5), (10.0, 12.5), (15.0, 7.5)] } else { [(7.5, 5.0), (12.5, 10.0), (7.5, 15.0)] };
    Shape::line(points.into_iter().map(|(x, y)| r.min + vec2(x * k, y * k)).collect(), Stroke::new((1.5 * k).max(1.0), ink))
}

pub(super) struct ControlOutput {
    pub response: Response,
    /// The actual control's captured press was cancelled (Escape, focus loss or removal).
    pub cancelled: bool,
    /// The key pressed on it that goes to another row, or opens or closes its own.
    pub step: Option<NavMove>,
    /// Space was pressed on the row.
    pub space: bool,
    clicks: u32,
}

impl ControlOutput {
    pub fn clicked(&self) -> bool {
        craft::ui::contract::clicked(&self.response)
    }
    pub fn double_clicked(&self) -> bool {
        self.clicked() && self.clicks >= 2
    }
    pub fn on_hover_text(mut self, text: impl Into<egui::WidgetText>) -> Self {
        self.response = self.response.on_hover_text(text);
        self
    }
    pub fn on_disabled_hover_text(mut self, text: impl Into<egui::WidgetText>) -> Self {
        self.response = self.response.on_disabled_hover_text(text);
        self
    }
}

impl Deref for ControlOutput {
    type Target = Response;
    fn deref(&self) -> &Response {
        &self.response
    }
}

impl Outcome for ControlOutput {
    type Value = NoValue;
    fn response(&self) -> &Response {
        &self.response
    }
}

pub(super) fn show(ui: &mut Ui, widget: &str, rect: Rect, face: Face, label: String, enabled: bool) -> ControlOutput {
    let t = Tokens::get(ui.ctx());
    let control = KeywordControl { common: Common::new(), focus: t.focus, face, tokens: t, opacity: ui.opacity(), step: None, space: false };
    let shown = control.label(label).id(egui::Id::unique(widget)).enabled(enabled && ui.is_enabled()).show_at(ui, rect);
    if !super::measuring(ui) {
        let visual = if matches!(face, Face::Check { .. }) { rect.shrink(TICK_ROOM) } else { rect };
        crate::widgets::register_response(widget, visual, &shown.response);
    }
    shown
}
