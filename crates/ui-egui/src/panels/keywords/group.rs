//! A group of the panel's controls that is one Tab stop: the arrow keys go between them the way they stand and stop at the
//! edges, Home and End go to the first and the last, and Tab comes back to the one used last.
//!
//! The framework has the group as its one stop and does Home and End. It does not know where the members stand, so the
//! arrow keys come from the member that has the focus ([`Members::add`]) and [`next`] finds where they lead. A member that
//! can't be used is none: every key passes it.
//!
//! All Keywords is such a group too ([`list_at`]), but finds its own way: most of its rows are not drawn.

use craft::behavior::{Arrows, Metrics, NavMove, NavShape, Roving};
use craft::ui::contract::{Access, Common, Component, Container, ContainerProps, Cx, Props as _, Role, ShowContainer as _};
use craft::ui::runtime::focus::{FocusTarget, focused_rec, request};
use craft::ui::style::{ComponentStyle, StyleCx};
use egui::{Id, Rect, Response, Ui};

use crate::widgets::measuring;

/// A member drawn in this pass.
struct Member {
    /// What it stays while its widget's id changes with the photos.
    key: Id,
    id: Id,
    rect: Rect,
    arrow: Option<NavMove>,
}

/// The members of a group in the order they are drawn, which is the order of Home and End.
#[derive(Default)]
pub(super) struct Members(Vec<Member>);

impl Members {
    /// Adds the member drawn as `response` in `rect`, on which the key `arrow` was pressed. `key` names it for good: Tab
    /// comes back to it by that.
    pub(super) fn add(&mut self, key: impl std::hash::Hash + std::fmt::Debug, response: &Response, rect: Rect, arrow: Option<NavMove>) {
        if response.enabled() {
            self.0.push(Member { key: Id::unique(("kw-group-member", key)), id: response.id, rect, arrow });
        }
    }

    /// Moves the focus where the arrow key leads, and notes in the group `group` where Tab comes back to.
    fn settle(&self, ctx: &egui::Context, group: Id) {
        let rects: Vec<Rect> = self.0.iter().map(|m| m.rect).collect();
        let pressed = self.0.iter().enumerate().find_map(|(at, m)| Some((at, m.arrow?)));
        let to = pressed.and_then(|(at, arrow)| self.0.get(next(&rects, at, arrow)?));
        if let Some(to) = to {
            request(ctx, FocusTarget::Id(to.id));
        }
        let focused = focused_rec(ctx).map(|rec| rec.stop.id);
        let used = to.or_else(|| self.0.iter().find(|m| Some(m.id) == focused));
        ctx.data_mut(|d| {
            let last = group.with("last");
            if let Some(used) = used {
                d.insert_temp(last, used.key);
            }
            let last = d.get_temp::<Id>(last);
            match self.0.iter().find(|m| Some(m.key) == last) {
                Some(back) => {
                    d.insert_temp(arrival(group), back.id);
                }
                None => d.remove::<Id>(arrival(group)),
            }
        });
    }
}

/// A group reaches this far past the room of its members: what it draws is cut at its edge, their focus rings too.
const RING_ROOM: f32 = 6.0;

/// Where the widget that Tab arrives at in the group `group` is kept; nothing means the first.
fn arrival(group: Id) -> Id {
    group.with("arrival")
}

/// The place in `members` that `arrow` leads to from the one at `at`: Left and Right to the neighbour on the same line, Up
/// and Down to the nearest on the next line there is. None at the edge. No line is passed, also not one without a member in
/// the same column: what stands alone on its line has no neighbour there to be reached from.
fn next(members: &[Rect], at: usize, arrow: NavMove) -> Option<usize> {
    let from = *members.get(at)?;
    let half = from.height() / 2.0;
    let across = |r: &Rect| (r.center().x - from.center().x).abs();
    let others = || members.iter().enumerate().filter(move |(i, _)| *i != at);
    let nearest = |found: &mut dyn Iterator<Item = (usize, f32)>| found.min_by(|a, b| a.1.total_cmp(&b.1)).map(|(i, _)| i);
    let ahead = match arrow {
        NavMove::Back | NavMove::Forward => {
            let sign = if arrow == NavMove::Back { -1.0 } else { 1.0 };
            let on_the_line = others().filter(|(_, r)| (r.center().y - from.center().y).abs() < half);
            return nearest(&mut on_the_line.map(|(i, r)| (i, (r.center().x - from.center().x) * sign)).filter(|(_, by)| *by > 0.0));
        }
        NavMove::Up => -1.0,
        NavMove::Down => 1.0,
        _ => return None,
    };
    let by = |r: &Rect| (r.center().y - from.center().y) * ahead;
    let line = others().map(|(_, r)| by(r)).filter(|by| *by > half).min_by(f32::total_cmp)?;
    nearest(&mut others().filter(|(_, r)| (by(r) - line).abs() < half).map(|(i, r)| (i, across(r))))
}

/// Shows the group `name` in `rect`, which the caller reserved: `add` draws the members in it, each a
/// [`crate::widgets::HitArea::member`] or its like, and adds them. `label` is what a screen reader calls the group. Gives
/// what `add` gives, none when nothing was drawn.
pub(super) fn show_at<R>(ui: &mut Ui, rect: Rect, (name, label): (&str, &str), mut add: impl FnMut(&mut Ui, &mut Members) -> R) -> Option<R> {
    let id = Id::unique(("kw-group", name));
    let shown = Group::new(label, false).id(id).show_at(ui, rect.expand(RING_ROOM), |ui, _| {
        let mut members = Members::default();
        let out = add(ui, &mut members);
        if !measuring(ui) {
            members.settle(ui.ctx(), id);
        }
        out
    });
    shown.inner
}

/// Shows the list `name` in `rect`, which the caller reserved, as one Tab stop: `rows` draws the rows it has built, whose
/// controls join the group and get every key, Home and End too. Tab arrives at the control `arrival`, which is among them.
/// `label` is what a screen reader calls the list.
pub(in crate::panels) fn list_at<R>(
    ui: &mut Ui,
    rect: Rect,
    (name, label): (&str, &str),
    arrives_at: Id,
    mut rows: impl FnMut(&mut Ui) -> R,
) -> Option<R> {
    let id = Id::unique(("kw-group", name));
    ui.data_mut(|d| d.insert_temp(arrival(id), arrives_at));
    Group::new(label, true).id(id).show_at(ui, rect.expand(RING_ROOM), |ui, _| rows(ui)).inner
}

#[derive(Clone, Debug, PartialEq, ComponentStyle)]
struct GroupStyle {
    #[style(metrics)]
    metrics: Metrics,
}

/// The one Tab stop, without a look of its own.
#[derive(Component)]
#[component(container)]
struct Group {
    #[common]
    common: Common,
    #[container]
    props: ContainerProps,
    /// It is a list of rows, not all of them drawn, which do Home and End themselves.
    list: bool,
}

impl Group {
    fn new(label: &str, list: bool) -> Self {
        let roving = Roving::new(NavShape::Flat).arrows(Arrows::None).home_end(!list);
        Self { common: Common::new(), props: ContainerProps::new().roving(roving), list }.label(label.to_owned())
    }
}

impl Component for Group {
    const ROLE: Role = Role::GROUP;
    const ALT_ROLES: &'static [Role] = &[Role::LIST];
    const PARTS: bool = false;
    type Style = GroupStyle;
    type Output = Response;

    fn style(_: &StyleCx<'_>, _: GroupStyleKey) -> GroupStyle {
        GroupStyle { metrics: Metrics::new() }
    }

    fn sense(&self) -> craft::behavior::Sense {
        craft::behavior::Sense::empty()
    }

    fn access(&self, access: &mut Access, _: &Cx<'_, Self>) {
        if self.list {
            access.role(Role::LIST);
        }
    }

    fn finish(self, mut cx: Cx<'_, Self>) -> Response {
        if !craft::ui::runtime::measure::active(&cx.ctx)
            && let Some(member) = cx.ctx.data(|d| d.get_temp::<Id>(arrival(cx.id)))
        {
            cx.roving_arrival(member);
        }
        cx.response.clone()
    }
}

impl Container for Group {}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{pos2, vec2};

    /// Where each arrow leads from each place, `<` `>` `^` `v`, `-` at an edge.
    fn ways(members: &[Rect]) -> Vec<String> {
        let way = |at, arrow| next(members, at, arrow).map_or_else(|| "-".to_owned(), |to| to.to_string());
        let arrows = [NavMove::Back, NavMove::Forward, NavMove::Up, NavMove::Down];
        (0..members.len()).map(|at| arrows.map(|arrow| way(at, arrow)).join(" ")).collect()
    }

    /// The place at `at` of a keyword set in so many `columns`.
    fn place(at: usize, columns: usize) -> Rect {
        Rect::from_min_size(pos2((at % columns) as f32 * 104.0, (at / columns) as f32 * 28.0), vec2(100.0, 24.0))
    }

    /// Up and Down keep to their column where the next line has it, and go across where it has not.
    #[test]
    fn arrows_keep_to_their_column_on_the_next_line() {
        let members = [0, 1, 2, 4, 5, 6].map(|at| place(at, 2));
        assert_eq!(ways(&members), ["- 1 - 2", "0 - - 2", "- - 0 3", "- 4 2 5", "3 - 2 5", "- - 3 -"]);
    }

    /// Whichever places of a set are empty, in one column or two, the arrow keys lead from each other place to all others.
    #[test]
    fn arrows_reach_every_member_from_every_other() {
        let arrows = [NavMove::Back, NavMove::Forward, NavMove::Up, NavMove::Down];
        for columns in [1, 2] {
            for filled in 1..1_usize << 9 {
                let members: Vec<Rect> = (0..9).filter(|at| (filled >> at) & 1 == 1).map(|at| place(at, columns)).collect();
                for from in 0..members.len() {
                    let mut reached = vec![from];
                    let mut seen = 0;
                    while let Some(&at) = reached.get(seen) {
                        seen += 1;
                        for to in arrows.into_iter().filter_map(|arrow| next(&members, at, arrow)) {
                            if !reached.contains(&to) {
                                reached.push(to);
                            }
                        }
                    }
                    assert_eq!(reached.len(), members.len(), "{columns} columns, places {filled:#b}, from member {from}: {reached:?}");
                }
            }
        }
    }

    /// Capsules on lines of different lengths: Down from the end of a long line goes to the nearest on the next, not past
    /// it to one that stands right below.
    #[test]
    fn arrows_go_to_the_next_line_however_short() {
        let capsule = |left: f32, line: f32, width: f32| Rect::from_min_size(pos2(left, line * 28.0), vec2(width, 24.0));
        let members =
            [capsule(0.0, 0.0, 60.0), capsule(66.0, 0.0, 120.0), capsule(0.0, 1.0, 50.0), capsule(0.0, 2.0, 70.0), capsule(76.0, 2.0, 100.0)];
        assert_eq!(ways(&members), ["- 1 - 2", "0 - - 2", "- - 0 3", "- 4 2 -", "3 - 2 -"]);
    }
}
