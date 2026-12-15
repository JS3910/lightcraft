//! The import review opens with the transfer, destination folder, folder structure and file names of the last import.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::json;

use crate::dialogs::import::{ImportDialog, LastImport};
use crate::headless::Headless;
use crate::state::{Dialog, UiState};
use crate::{LightcraftApp, Services};

const T: Duration = Duration::from_secs(20);
const SETTLE: Duration = Duration::from_secs(120);

/// A scratch folder that goes away with the test, however it ends.
struct Scratch(PathBuf);

impl Scratch {
    fn new(tag: &str) -> Scratch {
        let dir = std::env::temp_dir().join(format!("lc-ui-import-last-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Scratch(dir)
    }
    /// A folder in it with one picture of its own.
    fn source(&self, name: &str, seed: u8) -> PathBuf {
        let dir = self.0.join(name);
        std::fs::create_dir_all(&dir).unwrap();
        let img = lightcraft_raster::Rgba8 { width: 24, height: 16, data: vec![[seed, 80, 20, 255]; 24 * 16] };
        let png = lightcraft_codecs::encode_png(&lightcraft_codecs::EncodeImage::rgba8(&img), &Default::default()).unwrap();
        std::fs::write(dir.join(format!("{name}.png")), png).unwrap();
        dir
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The app as started with the saved settings `ui`.
fn start_app(ui: UiState) -> Headless {
    let mut app = LightcraftApp::new(lightcraft_engine::Session::new().with_fs(), Services { png: None, ..Default::default() });
    app.ui = ui;
    Headless::new(app, [1300.0, 900.0], 1.0)
}

fn review<'a>(h: &'a mut Headless, command: &str, dir: &Path) -> &'a mut ImportDialog {
    let r = h.request("engine.execute", json!({"command": command, "params": {"path": dir.to_string_lossy()}}), T);
    assert_eq!(r["ok"], true, "{r}");
    assert!(h.step_until(SETTLE, |h| matches!(h.app.ui.dialog, Some(Dialog::Import { .. }))), "the review opens");
    match &mut h.app.ui.dialog {
        Some(Dialog::Import { opts }) => opts,
        other => panic!("no import review: {other:?}"),
    }
}

fn import(h: &mut Headless) {
    let r = h.request("ui.dialog.confirm", json!({}), T);
    assert_eq!(r["ok"], true, "{r}");
    assert!(h.step_until(SETTLE, |h| h.app.import.is_none()), "the import finishes");
}

#[test]
fn the_next_review_opens_with_the_last_imports_folders_and_names() {
    let scratch = Scratch::new("again");
    let target = scratch.0.join("Photos").to_string_lossy().to_string();
    let mut h = start_app(UiState::default());
    let d = review(&mut h, "file.addFolder", &scratch.source("one", 1));
    assert!(!d.copy, "nothing to remember yet: add in place");
    d.set_transfer(true, false);
    d.destination = target.clone();
    d.organize = "custom".into();
    d.folder_template = "trips/{date:%Y}".into();
    d.rename = "shot_{name}".into();
    d.keywords = "harbour".into();
    import(&mut h);

    // after a restart, from the saved settings
    let saved = serde_json::to_string(&h.app.ui).unwrap();
    let mut h = start_app(serde_json::from_str::<UiState>(&saved).unwrap().sanitized());
    let d = review(&mut h, "file.addFolder", &scratch.source("two", 2));
    assert!(d.copy && !d.move_files);
    assert_eq!((&d.destination, d.organize.as_str(), d.folder_template.as_str()), (&target, "custom", "trips/{date:%Y}"));
    assert_eq!(d.rename, "shot_{name}");
    assert_eq!(d.keywords, "", "keywords belong to one import");
    import(&mut h);
    let photo = h.app.session.catalog.photos().next().expect("imported");
    let lightcraft_catalog::Source::File { path } = &photo.source else { panic!("{:?}", photo.source) };
    assert!(Path::new(path).starts_with(Path::new(&target).join("trips")), "{path}");
    assert!(path.contains("shot_two"), "{path}");
}

/// Only an import that started counts, and one that adds in place keeps the folders of the last copy.
#[test]
fn cancelling_changes_nothing_and_adding_in_place_keeps_the_folders() {
    let scratch = Scratch::new("keep");
    let last = LastImport { copy: true, destination: "D:/Photos".into(), organize: "month".into(), ..Default::default() };
    let mut h = start_app(UiState { last_import: last.clone(), ..Default::default() });
    let dir = scratch.source("one", 1);
    let d = review(&mut h, "file.addFolder", &dir);
    d.destination = "D:/Elsewhere".into();
    h.request("ui.dialog.cancel", json!({}), T);
    assert_eq!(h.app.ui.last_import, last);

    let d = review(&mut h, "file.addFolder", &dir);
    d.set_transfer(false, false);
    d.organize = "flat".into();
    import(&mut h);
    assert_eq!(h.app.ui.last_import, LastImport { copy: false, ..last });
}

/// A card is copied from even after a Move, and importing from it leaves the choice for folders alone.
#[test]
fn a_card_is_copied_from_whatever_the_last_import_did() {
    let scratch = Scratch::new("card");
    let target = scratch.0.join("Photos").to_string_lossy().to_string();
    for (copy, move_files) in [(false, false), (true, true)] {
        let last = LastImport { copy, move_files, destination: target.clone(), ..Default::default() };
        let mut h = start_app(UiState { last_import: last, ..Default::default() });
        let d = review(&mut h, "file.addFromDevice", &scratch.source("card", 1));
        assert!(d.copy && !d.move_files);
        assert_eq!(d.destination, target);
        d.organize = "flat".into();
        import(&mut h);
        let last = &h.app.ui.last_import;
        assert_eq!((last.copy, last.move_files, last.organize.as_str()), (copy, move_files, "flat"));
    }
}
