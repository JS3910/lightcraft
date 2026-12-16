use std::collections::HashMap;

use super::albums::refuse_photos;
use super::dates::browse_all_photos;
use super::rows::{MenuAt, SideEvent, SideRow, SideSpec, entry, host_menu, rule, side_list};
use super::{LightcraftApp, json};
use crate::panels::filterbar::{filter_people, toggle_person};

/// "People": everyone named on a face in the library, by name, with how many photos they are in. A click shows the photos
/// with that person (a second one all photos again), Ctrl/Cmd-click adds someone to the filter or takes them out, and the
/// context menu does that too, opens their page and renames them.
pub(super) fn people_rows(app: &mut LightcraftApp, ui: &mut egui::Ui, people: &[(String, usize)]) {
    let mut rows = Vec::with_capacity(people.len());
    let mut names = HashMap::with_capacity(people.len());
    let mut chosen = Vec::new();
    for (name, count) in people {
        let id = format!("person:{name}");
        if app.session.filter.names_person(name) {
            chosen.push(id.clone());
        }
        rows.push(SideRow::new(id.clone(), "scan", name.clone()).count(Some(*count)));
        names.insert(id, name.clone());
    }
    let spec = SideSpec::new("people", crate::i18n::tr("People"), app.ui.show_counts).several(&chosen);
    let out = side_list(ui, spec, rows);
    let mut request = None;
    for event in &out.events {
        match event {
            SideEvent::Activate(key) => {
                let Some(name) = names.get(key) else { continue };
                if ui.input(|i| i.modifiers.command) {
                    browse_all_photos(app, true);
                    toggle_person(app, name);
                } else {
                    let only = chosen.len() == 1 && chosen[0] == *key;
                    browse_all_photos(app, !only);
                    filter_people(app, if only { Vec::new() } else { vec![name.clone()] }, false);
                }
            }
            SideEvent::Menu { key, at } => request = Some((key.clone(), MenuAt::Point(*at))),
            SideEvent::Open { .. } => {}
        }
    }
    for row in &out.shown {
        refuse_photos(
            app,
            ui,
            row.rect,
            crate::i18n::tr("Name people on their faces"),
            crate::i18n::tr("People are named on their faces: in the People view, or on a face box in the photo"),
        );
    }
    host_menu(ui, "people", crate::i18n::tr("Person"), out.response.as_ref(), request, |ui, key| {
        let Some(name) = names.get(key) else { return };
        person_menu(app, ui, name);
    });
}

/// A person's context menu.
fn person_menu(app: &mut LightcraftApp, ui: &mut egui::Ui, name: &str) {
    let filtered = app.session.filter.names_person(name);
    let label = if filtered { crate::i18n::tr("Remove from Filter") } else { crate::i18n::tr("Add to Filter") };
    if entry("person", label).widget("personRow:filter").show(ui) {
        browse_all_photos(app, !filtered);
        toggle_person(app, name);
    }
    if entry("person", crate::i18n::tr("Show Person")).widget("personRow:page").show(ui) {
        let _ = app.run("view.person", json!({"name": name}));
    }
    rule(ui);
    if entry("person", crate::i18n::tr("Rename Person…")).widget("personRow:rename").show(ui) {
        crate::panels::people::open_rename(app, name);
    }
}
