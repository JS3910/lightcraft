//! `ui.accessibility`: what a screen reader gets, for a script. AccessKit makes its tree only while something asks for it,
//! so the method turns it on and answers with the tree of the next finished frame.

use std::collections::HashMap;
use std::sync::mpsc::Sender;

use egui::ViewportId;
use egui::accesskit::{Node, NodeId, Role, TreeUpdate};
use serde_json::{Map, Value, json};

use crate::control::{ControlResponse, success};

/// Takes the main window's tree from the output of its frames for the requests that wait for it.
#[derive(Default)]
pub(crate) struct AccessTree {
    /// The windows whose passes are running, the innermost last.
    passes: Vec<ViewportId>,
    waiting: Vec<(Sender<ControlResponse>, String)>,
}

/// Answers `reply` with the tree of the next frame, or those of its nodes that say `filter`. False when the runtime that
/// does it is not installed in `ctx`.
pub(crate) fn ask(ctx: &egui::Context, reply: Sender<ControlResponse>, filter: String) -> bool {
    let asked = ctx.with_plugin(|plugin: &mut AccessTree| plugin.waiting.push((reply, filter))).is_some();
    if asked {
        ctx.enable_accesskit();
        ctx.request_repaint();
    }
    asked
}

/// Whether a request waits for the next frame, which a hidden window draws only when asked to.
pub(crate) fn is_waiting(ctx: &egui::Context) -> bool {
    ctx.with_plugin(|plugin: &mut AccessTree| !plugin.waiting.is_empty()).unwrap_or(false)
}

impl egui::Plugin for AccessTree {
    fn debug_name(&self) -> &'static str {
        "lightcraft.access-tree"
    }

    fn on_begin_pass(&mut self, ui: &mut egui::Ui) {
        self.passes.push(ui.ctx().viewport_id());
    }

    fn output_hook(&mut self, ctx: &egui::Context, output: &mut egui::FullOutput) {
        let main = self.passes.pop() == Some(ViewportId::ROOT);
        if !main || self.waiting.is_empty() {
            return;
        }
        let out = &output.platform_output;
        let drawn_again = out.requested_discard() && out.num_completed_passes < ctx.options(|o| o.max_passes.get());
        match &out.accesskit_update {
            Some(tree) if !drawn_again => {
                for (reply, filter) in self.waiting.drain(..) {
                    let _ = reply.send(success(listed(tree, &filter)));
                }
            }
            // (it begins with the frame after the one that turned it on)
            _ => ctx.request_repaint(),
        }
    }
}

/// The nodes of `tree` in reading order, each with its place in that order as `id` and that of the node it is in as
/// `parent`; with a `filter`, those whose role, name, description or value has it, in any case. Left out are containers
/// without a name, and the pieces of a text, which the text's own node has.
fn listed(tree: &TreeUpdate, filter: &str) -> Value {
    let mut nodes: HashMap<NodeId, &Node> = tree.nodes.iter().map(|(id, node)| (*id, node)).collect();
    let mut out: Vec<Map<String, Value>> = Vec::new();
    let mut focus = None;
    let mut todo: Vec<(NodeId, Option<usize>)> = tree.tree.iter().map(|t| (t.root, None)).collect();
    while let Some((id, parent)) = todo.pop() {
        // (taken out: each node is listed once)
        let Some(node) = nodes.remove(&id) else { continue };
        let skipped = node.role() == Role::TextRun || (node.role() == Role::GenericContainer && node.label().is_none());
        let inside = if skipped {
            parent
        } else {
            out.push(said(node, out.len(), parent));
            Some(out.len() - 1)
        };
        if id == tree.focus {
            focus = inside;
        }
        todo.extend(node.children().iter().rev().map(|child| (*child, inside)));
    }
    let filter = filter.to_lowercase();
    let has = |node: &Map<String, Value>| {
        let mut texts = ["role", "name", "description", "value"].into_iter().filter_map(|key| node.get(key)?.as_str());
        texts.any(|text| text.to_lowercase().contains(&filter))
    };
    out.retain(has);
    json!({"focus": focus, "nodes": out})
}

/// What `node` says. What it doesn't say is left out.
fn said(node: &Node, id: usize, parent: Option<usize>) -> Map<String, Value> {
    let bounds = node.bounds().map(|r| json!([r.x0, r.y0, r.width(), r.height()]));
    let yes = |on: bool| on.then_some(Value::Bool(true));
    let named = |value: Option<String>| value.map(Value::from);
    let facts = [
        ("id", Some(json!(id))),
        ("parent", parent.map(|at| json!(at))),
        ("role", Some(json!(format!("{:?}", node.role())))),
        ("name", node.label().map(Value::from)),
        ("description", node.description().map(Value::from)),
        ("value", node.value().map(Value::from)),
        ("number", node.numeric_value().map(|n| json!(n))),
        ("min", node.min_numeric_value().map(|n| json!(n))),
        ("max", node.max_numeric_value().map(|n| json!(n))),
        ("toggled", named(node.toggled().map(|t| format!("{t:?}")))),
        ("selected", node.is_selected().map(Value::from)),
        ("expanded", node.is_expanded().map(Value::from)),
        ("disabled", yes(node.is_disabled())),
        ("readOnly", yes(node.is_read_only())),
        ("modal", yes(node.is_modal())),
        ("hidden", yes(node.is_hidden())),
        ("live", named(node.live().map(|l| format!("{l:?}")))),
        ("level", node.level().map(|n| json!(n))),
        ("position", node.position_in_set().map(|n| json!(n))),
        ("of", node.size_of_set().map(|n| json!(n))),
        ("shortcut", node.keyboard_shortcut().map(Value::from)),
        ("bounds", bounds),
    ];
    facts.into_iter().filter_map(|(key, value)| Some((key.to_owned(), value?))).collect()
}
