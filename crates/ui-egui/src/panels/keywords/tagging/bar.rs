//! What the grid shows while tagging is on: the amber bar in place of its title, and the hint at the pointer.

use craft::ui::runtime::focus::stops_in;
use craft::ui::runtime::overlay;
use craft::ui::style::TypeRole;
use egui::{Align2, Rect, Stroke, StrokeKind, UiBuilder, pos2, vec2};

use super::{ICON, Target, note_keyboard, quoted, stop_button};
use crate::LightcraftApp;
use crate::icons::{Icon, paint};
use crate::panels::keywords::model::chip_label;
use crate::theme::Tokens;
use crate::widgets::{measuring, register, text_button_size};

/// From the bar's ends to what is in it, as the grid's title has it.
const SIDE: f32 = 16.0;
const GAP: f32 = 8.0;
/// The hint is this wide at most: a longer name is cut.
const HINT_W: f32 = 260.0;

/// The bar's whole text, for the keyword as [`quoted`] has it.
pub(super) fn sentence(keyword: &str) -> String {
    crate::i18n::tr_format!("Tagging with {keyword}. Click photos to add or remove it.", keyword = keyword)
}

/// The bar, in the room `rect` of the grid's title: the keyword's whole path, and Stop. With little room it says less, and
/// in the end cuts the path from the front; the tooltip has it all.
pub(in crate::panels) fn bar(app: &mut LightcraftApp, ui: &mut egui::Ui, rect: Rect, keyword: &str) {
    if measuring(ui) {
        return;
    }
    let t = Tokens::get(ui.ctx());
    let font = Tokens::role(ui, TypeRole::Body);
    let width = |s: &str| ui.painter().layout_no_wrap(s.to_owned(), font.clone(), t.tagging_text).size().x;
    let named = quoted(&app.session.catalog, keyword);
    let whole = sentence(&named);
    let short = |named: &str| crate::i18n::tr_format!("Tagging with {keyword}", keyword = named);
    let esc = crate::i18n::tr("or press Esc");
    let (esc_w, stop_w) = (width(esc) + GAP, text_button_size(ui, "Stop"));
    let left = rect.left() + SIDE + ICON + GAP;
    let room = rect.right() - SIDE - stop_w - GAP - left;
    let (text, with_esc) = if width(&whole) <= room - esc_w {
        (whole.clone(), true)
    } else if width(&short(&named)) <= room - esc_w {
        (short(&named), true)
    } else {
        let path = chip_label(keyword, false, room, |path| width(&short(&named.replace(&keyword.replace('|', " › "), path))));
        (short(&named.replace(&keyword.replace('|', " › "), &path)), false)
    };
    let edge = Stroke::new(1.0, t.tagging_border);
    ui.painter().rect(rect, 0.0, t.tagging, edge, StrokeKind::Inside);
    let middle = rect.center().y;
    paint(ui.painter(), Rect::from_center_size(pos2(rect.left() + SIDE + ICON / 2.0, middle), vec2(ICON, ICON)), Icon::Brush, t.tagging_text);
    let text_rect = ui.painter().text(pos2(left, middle), Align2::LEFT_CENTER, &text, font.clone(), t.tagging_text);
    let mut stop_right = rect.right() - SIDE;
    if with_esc {
        ui.painter().text(pos2(stop_right, middle), Align2::RIGHT_CENTER, esc, font.clone(), t.tagging_text);
        stop_right -= esc_w;
    }
    register(ui, "taggingBar", rect);
    let said = ui.interact(text_rect, egui::Id::unique("tagging-bar-text"), egui::Sense::hover());
    said.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, whole.as_str()));
    if text != whole {
        craft::ui::contract::tooltip::attach(&said, &whole.clone().into());
    }
    let stop = Rect::from_min_size(pos2(stop_right - stop_w, middle - 12.0), vec2(stop_w, 24.0));
    let ctx = ui.ctx().clone();
    // (in a Ui of its own: what follows the bar starts where it does below the title)
    let mut at_stop = ui.new_child(UiBuilder::new().max_rect(stop));
    let ((), stops) = stops_in(&ctx, || stop_button(app, &mut at_stop, "taggingStop"));
    note_keyboard(&ctx, stops.focused);
}

/// At the pointer over a photo: what a click does, `Add “dusk”` or `Remove “dusk”`, and for a closed stack to how many
/// photos. Not while something is dragged or a menu is open.
pub(in crate::panels) fn pointer_hint(app: &LightcraftApp, ui: &egui::Ui, target: &Target) {
    let ctx = ui.ctx();
    if measuring(ui) || app.ui.drag_active() || egui::Popup::is_any_open(ctx) || overlay::any_open(ctx, overlay::OpenFilter::Keys) {
        return;
    }
    let Some(pos) = ctx.input(|i| i.pointer.latest_pos()) else { return };
    ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
    let t = Tokens::get(ctx);
    let font = Tokens::role(ui, TypeRole::Body);
    let says = |name: &str| {
        let does = if target.removes() {
            crate::i18n::tr_format!("Remove “{name}”", name = name)
        } else {
            crate::i18n::tr_format!("Add “{name}”", name = name)
        };
        match target.count() {
            None => does,
            Some(1) => crate::i18n::tr_format!("{toast} · 1 photo", toast = does),
            Some(n) => crate::i18n::tr_format!("{toast} · {n} photos", toast = does, n = n),
        }
    };
    let galley = |text: String| ui.painter().layout_no_wrap(text, font.clone(), t.tagging_text);
    // (only the name is cut, so the number of photos stays)
    let name = target.name();
    let galley = galley(says(&crate::widgets::elide_end(&name, |name| galley(says(name)).size().x <= HINT_W)));
    let area = egui::Area::new(egui::Id::unique("tagging-hint")).order(egui::Order::Tooltip).interactable(false).fade_in(false);
    area.fixed_pos(pos + vec2(14.0, 14.0)).show(ctx, |ui| {
        let (rect, _) = ui.allocate_exact_size(galley.size() + vec2(16.0, 8.0), egui::Sense::hover());
        ui.painter().rect(rect, 4.0, t.tagging, Stroke::new(1.0, t.tagging_border), StrokeKind::Inside);
        ui.painter().galley(rect.min + vec2(8.0, 4.0), galley, t.tagging_text);
        register(ui, "taggingHint", rect);
    });
}
