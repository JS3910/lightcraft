//! What an image generator made photos with, as keywords and in the photo's metadata: at import, and with
//! `photo.addGenerationKeywords` for photos imported before.

use std::path::{Path, PathBuf};

use lightcraft_catalog::{Catalog, Op, Photo, Source};
use serde_json::{Value, json};

use crate::Session;
use crate::import::{ImportMode, import};

const SWARM: &str =
    r#"{"sui_image_params": {"prompt": "a lighthouse", "model": "art/dusk", "seed": 1, "loras": ["l/waves", "l/off"], "loraweights": ["0.5", "0"]}}"#;
const TEXT: &str = "a lighthouse <lora:WAVES:0.8>\nSteps: 20, Sampler: Euler a, Seed: 2, Model: noon";

/// Write a small PNG holding `parameters` (none when empty).
fn png(path: &Path, seed: u8, parameters: &str) {
    use crate::export::{ExportFormat, ExportOptions, encode_image};
    let img = lightcraft_raster::Rgba8::from_fn(16, 12, |x, y| [(x * 9) as u8, (y * 11) as u8, seed, 255]);
    let mut bytes = encode_image(&img, &ExportOptions { format: ExportFormat::Png, ..Default::default() }).unwrap();
    if !parameters.is_empty() {
        let data = [b"tEXtparameters\0".as_slice(), parameters.as_bytes()].concat();
        let len = u32::try_from(data.len() - 4).unwrap().to_be_bytes();
        // after the signature and the IHDR chunk
        bytes.splice(33..33, [len.as_slice(), &data, &crc32fast::hash(&data).to_be_bytes()].concat());
    }
    std::fs::write(path, bytes).unwrap();
}

fn folder(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("lc-recipe-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for (seed, name, text) in [(1, "a.png", SWARM), (2, "b.png", TEXT), (3, "plain.png", "")] {
        png(&dir.join(name), seed, text);
    }
    dir
}

fn keywords(s: &Session, name: &str) -> Vec<String> {
    s.catalog.photos().find(|p| p.file_name == name).unwrap().meta.keywords.clone()
}

#[test]
fn an_import_tags_what_made_each_photo() {
    let dir = folder("import");
    let mut s = Session::new().with_fs();
    s.catalog = Catalog::new();
    let report = import(&mut s, &[dir.to_string_lossy().to_string()], ImportMode::Add).unwrap();
    assert_eq!(report.imported.len(), 3);
    assert_eq!(keywords(&s, "a.png"), ["Model|dusk", "LORA|waves"], "nothing for the LoRA at 0");
    let b = keywords(&s, "b.png");
    assert!(b[0] == "Model|noon" && b[1].eq_ignore_ascii_case("LORA|waves") && b.len() == 2, "{b:?}");
    assert!(keywords(&s, "plain.png").is_empty());
    assert!(s.catalog.export_keywords(&b).flat.is_empty(), "how a photo was made is not exported");
    // the strengths tell the two apart
    let shown = |s: &mut Session, lora: Value| s.execute("library.filter", &json!({"lora": lora})).unwrap()["count"].clone();
    assert_eq!(shown(&mut s, json!({"name": "waves"})), 2);
    assert_eq!(shown(&mut s, json!({"min": 0.6})), 1);
    assert_eq!(shown(&mut s, Value::Null), 3);
    // one step back takes the photos and the keywords away together
    s.execute("edit.undo", &json!({})).unwrap();
    assert!(s.catalog.photos().count() == 0 && !s.catalog.has_keyword("LORA"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_import_renames_the_model_on_the_photos_already_there() {
    let dir = folder("renamed");
    let text = |name: &str| format!("a lighthouse\nSteps: 20, Sampler: Euler a, Seed: 2, Model hash: 0a1b2c3d4e, Model: {name}");
    png(&dir.join("a.png"), 1, &text("dusk"));
    let mut s = Session::new().with_fs();
    s.catalog = Catalog::new();
    let add = |s: &mut Session, name: &str| import(s, &[dir.join(name).to_string_lossy().to_string()], ImportMode::Add).unwrap();
    add(&mut s, "a.png");
    // written later, so its name is the newer one
    png(&dir.join("b.png"), 2, &text("Dusk XL"));
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(3600);
    std::fs::File::options().write(true).open(dir.join("b.png")).unwrap().set_modified(later).unwrap();
    add(&mut s, "b.png");
    assert_eq!([keywords(&s, "a.png"), keywords(&s, "b.png")], [["Model|Dusk XL"], ["Model|Dusk XL"]]);
    s.execute("edit.undo", &json!({})).unwrap();
    assert_eq!(keywords(&s, "a.png"), ["Model|dusk"], "one step back undoes the import and the new name");
    assert!(s.catalog.photos().count() == 1 && !s.catalog.has_keyword("Model|Dusk XL"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Given a LoRA's keyword the photographer renamed, when a picture comes in made with the same file under a newer name,
/// then it gets that keyword and the recipe's own is not left behind. Another file of that name keeps its own.
#[test]
fn an_import_gives_a_renamed_keyword_to_a_picture_with_a_newer_name() {
    let dir = folder("followed");
    let text =
        |name: &str, hash: &str| format!("a lighthouse <lora:{name}:0.8>\nSteps: 20, Sampler: Euler a, Seed: 2, Lora hashes: \"{name}: {hash}\"");
    let mut s = Session::new().with_fs();
    s.catalog = Catalog::new();
    let add = |s: &mut Session, name: &str, hours: u8, text: &str| {
        png(&dir.join(name), hours, text);
        let later = std::time::SystemTime::now() + std::time::Duration::from_secs(3600 * u64::from(hours));
        std::fs::File::options().write(true).open(dir.join(name)).unwrap().set_modified(later).unwrap();
        import(s, &[dir.join(name).to_string_lossy().to_string()], ImportMode::Add).unwrap();
    };
    add(&mut s, "a.png", 1, &text("waves", "0a1b2c3d4e5f"));
    s.execute("keyword.rename", &json!({"from": "LORA", "to": "Looks"})).unwrap();
    s.execute("keyword.rename", &json!({"from": "Looks|waves", "to": "Looks|Sea"})).unwrap();
    add(&mut s, "b.png", 2, &text("waves v2", "0a1b2c3d4e5f"));
    assert_eq!([keywords(&s, "a.png"), keywords(&s, "b.png")], [["Looks|Sea"], ["Looks|Sea"]]);
    assert!(!s.catalog.has_keyword("LORA|waves v2") && !s.catalog.has_keyword("LORA"), "nor what it would be inside");
    s.execute("edit.undo", &json!({})).unwrap();
    assert!(s.catalog.photos().count() == 1 && !s.catalog.has_keyword("LORA"), "one step back");
    // (a name two files have is no reason to take it from the other)
    add(&mut s, "c.png", 3, &text("waves v3", "ffffffffffff"));
    add(&mut s, "d.png", 4, &text("waves v3", "0a1b2c3d4e5f"));
    assert_eq!([keywords(&s, "a.png"), keywords(&s, "c.png"), keywords(&s, "d.png")], [["Looks|Sea"], ["LORA|waves v3"], ["Looks|Sea"]]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn photos_imported_before_are_read_and_tagged() {
    let dir = folder("command");
    let mut s = Session::new().with_fs();
    s.catalog = Catalog::new();
    for name in ["a.png", "b.png", "plain.png", "gone.png"] {
        let id = s.catalog.alloc_photo_id();
        let path = dir.join(name).to_string_lossy().to_string();
        let mut p = Photo::new(id, Source::File { path }, name, "PNG", 16, 12, "2026-01-01");
        p.meta.keywords = vec!["sea".into()];
        s.catalog.apply(Op::AddPhoto { photo: Box::new(p) }).unwrap();
    }
    let done = s.execute("photo.addGenerationKeywords", &json!({})).unwrap();
    assert_eq!(done, json!({"tagged": 2, "none": 1, "unreadable": 1}));
    assert_eq!(keywords(&s, "a.png"), ["sea", "Model|dusk", "LORA|waves"]);
    assert_eq!(keywords(&s, "plain.png"), ["sea"]);
    // a keyword the user takes off stays off: photos read before are not read again unless they are named
    s.execute("keyword.delete", &json!({"keyword": "Model"})).unwrap();
    assert_eq!(s.execute("photo.addGenerationKeywords", &json!({})).unwrap()["tagged"], 0);
    assert_eq!(keywords(&s, "a.png"), ["sea", "LORA|waves"]);
    let a = s.catalog.photos().find(|p| p.file_name == "a.png").unwrap().id;
    assert_eq!(s.execute("photo.addGenerationKeywords", &json!({"ids": [a.0]})).unwrap()["tagged"], 1);
    assert!(keywords(&s, "a.png").contains(&"Model|dusk".to_string()) && !keywords(&s, "b.png").contains(&"Model|noon".to_string()));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn what_made_the_photos_is_found_by_typing_but_not_suggested() {
    let dir = folder("suggest");
    let mut s = Session::new().with_fs();
    s.catalog = Catalog::new();
    import(&mut s, &[dir.to_string_lossy().to_string()], ImportMode::Add).unwrap();
    let id = |name: &str| s.catalog.photos().find(|p| p.file_name == name).unwrap().id.0;
    let (a, b, plain) = (id("a.png"), id("b.png"), id("plain.png"));
    s.execute("photo.setMeta", &json!({"ids": [b], "addKeywords": ["harbour"]})).unwrap();
    s.execute("photo.setMeta", &json!({"ids": [plain], "addKeywords": ["Model|Anna", "boat"]})).unwrap();
    // `waves` is on a.png and b.png, so harbour goes with a.png; Model holds a keyword no recipe names
    let suggested = |s: &mut Session, params: Value| s.execute("keyword.suggest", &params).unwrap();
    assert_eq!(suggested(&mut s, json!({"ids": [a]})), json!(["harbour", "boat", "Model|Anna", "Model"]));
    assert_eq!(suggested(&mut s, json!({"ids": [a], "limit": 3})), json!(["harbour", "boat", "Model|Anna"]), "the list fills");
    assert_eq!(suggested(&mut s, json!({"ids": [plain], "prefix": "wav"})), json!(["LORA|waves"]));
    let listed = s.execute("keyword.list", &json!({})).unwrap().to_string();
    assert!(listed.contains("LORA|waves") && listed.contains("Model|dusk"), "{listed}");
    let _ = std::fs::remove_dir_all(&dir);
}
