//! What library queries cost at 100k photos (ignored:
//! `cargo test --release -p lightcraft-catalog --lib scale_100k -- --ignored --nocapture`).

use std::time::Instant;

use serde_json::json;

use super::*;

/// 100k photos, 10k two-photo stacks, a 20k-photo album, keywords and flags.
fn library(n: u64) -> (Catalog, AlbumId) {
    let mut c = Catalog::new();
    let mut ops: Vec<Op> = (0..n)
        .map(|i| {
            let mut p = Photo::new(
                PhotoId(i + 1),
                Source::Demo { scene: (i % 20) as u32 },
                &format!("IMG_{:06}.jpg", mix64(i) % 1_000_000),
                "JPEG",
                6000,
                4000,
                "2026-01-01T00:00:00",
            );
            p.captured = Some(format!("20{:02}-{:02}-{:02}T{:02}:00:00", 10 + i % 16, 1 + i % 12, 1 + i % 28, i % 24));
            p.rating = (i % 6) as u8;
            p.flag = if i % 7 == 0 { Flag::Pick } else { Flag::None };
            p.meta.keywords = vec![format!("kw{}", i % 500), "travel|italy".into()];
            Op::AddPhoto { photo: Box::new(p) }
        })
        .collect();
    ops.extend(
        (0..n / 10)
            .map(|s| Op::AddStack { stack: Stack { id: StackId(s + 1), photos: vec![PhotoId(s * 10 + 1), PhotoId(s * 10 + 2)], collapsed: false } }),
    );
    let album = AlbumId(1);
    let mut a = Album::new(album, "Big");
    a.photos = (0..n).step_by(5).map(|i| PhotoId(i + 1)).collect();
    ops.push(Op::AddAlbum { album: a });
    let t = Instant::now();
    c.apply(Op::Batch { ops }).unwrap();
    eprintln!("build {n} photos, {} stacks: {:.0} ms", n / 10, t.elapsed().as_secs_f64() * 1e3);
    (c, album)
}

fn smart(c: &mut Catalog, id: u64, rules: serde_json::Value) -> AlbumId {
    let mut a = Album::new(AlbumId(id), format!("Smart {id}"));
    a.smart = Some(Box::new(Filter { rule_set: Some(serde_json::from_value(rules).unwrap()), ..Default::default() }));
    c.apply(Op::AddAlbum { album: a }).unwrap();
    AlbumId(id)
}

/// Best of five runs (the machine may be busy with other work).
fn time<T>(what: &str, f: impl Fn() -> T) -> T {
    let mut best = f64::MAX;
    let mut r = None;
    for _ in 0..5 {
        let t = Instant::now();
        r = Some(f());
        best = best.min(t.elapsed().as_secs_f64() * 1e3);
    }
    eprintln!("{what}: {best:.1} ms");
    r.unwrap()
}

#[test]
#[ignore]
fn scale_100k() {
    let (mut c, album) = library(100_000);
    let all = Filter::default();
    time("query, capture date", || c.query(&all, &Sort::default()));
    time("query, file name", || c.query(&all, &Sort { key: SortKey::FileName, ..Default::default() }));
    time("query, text", || c.query(&Filter { text: "kw42".into(), ..Default::default() }, &Sort::default()));
    time("query, album of 20k", || c.query(&Filter { album: Some(album), ..Default::default() }, &Sort::default()));
    let only: Vec<PhotoId> = (0..5000).map(|i| PhotoId(i * 7 + 1)).collect();
    time("query, only 5k ids", || c.query(&Filter { only: only.clone(), ..Default::default() }, &Sort::default()));
    let stacked = smart(&mut c, 10, json!({"match": "all", "rules": [{"field": "stacked", "op": "is", "value": true}]}));
    let flagged = smart(
        &mut c,
        11,
        json!({"match": "all", "rules": [{"field": "flag", "op": "is", "value": "pick"}, {"field": "kind", "op": "is", "value": "image"}]}),
    );
    let keyword = smart(&mut c, 12, json!({"match": "all", "rules": [{"field": "keywords", "op": "contains", "value": "kw42"}]}));
    let in_album = smart(&mut c, 13, json!({"match": "all", "rules": [{"field": "album", "op": "is", "value": album.0}]}));
    let recent = smart(&mut c, 14, json!({"match": "all", "rules": [{"field": "captureDate", "op": "inLast", "value": {"n": 2, "unit": "years"}}]}));
    for (what, a) in [("stacked", stacked), ("flag + kind", flagged), ("keyword", keyword), ("in album", in_album), ("in the last 2 years", recent)] {
        let n = time(&format!("smart album count, {what}"), || c.album_count(a));
        eprintln!("  = {n}");
    }
    time("albums_of", || c.albums_of(PhotoId(6)));
    time("arrange stacks", || c.arrange_stacks(&c.query(&all, &Sort::default())));
    time("stack_of × 1000", || (0..1000u64).filter(|i| c.stack_of(PhotoId(i * 97 + 1)).is_some()).count());
}

/// What a copy of the catalog costs (a count on a worker takes one), and what the first edits after it cost
/// while the copy is still held (`cargo test --release -p lightcraft-catalog --lib copy_cost -- --ignored --nocapture`;
/// `COPY_COST_N` sets the size, default 1,000,000).
#[test]
#[ignore]
fn copy_cost() {
    let n = std::env::var("COPY_COST_N").ok().and_then(|s| s.parse().ok()).unwrap_or(1_000_000u64);
    let (mut c, _) = library(n);
    let ms = |t: Instant| t.elapsed().as_secs_f64() * 1e3;
    let t = Instant::now();
    let photos = c.photos.clone();
    let photos_ms = ms(t);
    let t = Instant::now();
    let stacks = c.stacks.clone();
    eprintln!("of a copy: the photos {photos_ms:.2} ms, the stacks {:.2} ms", ms(t));
    drop((photos, stacks));
    for round in 0..3 {
        let t = Instant::now();
        let copy = c.clone();
        let copied = ms(t);
        let id = PhotoId(1 + (round * 7919) % n);
        let t = Instant::now();
        c.apply(Op::SetDevelop { id, settings: Arc::new(DevelopSettings::default()), label: "Exposure".into(), edited: None }).unwrap();
        let first = ms(t);
        let t = Instant::now();
        c.apply(Op::SetRating { id: PhotoId(1 + (round * 104_729 + 13) % n), rating: 3 }).unwrap();
        let second = ms(t);
        let t = Instant::now();
        c.apply(Op::SetRating { id: PhotoId(1 + (round * 104_729 + 13) % n), rating: 4 }).unwrap();
        let third = ms(t);
        let t = Instant::now();
        let counted = copy.count(&Filter::default());
        let count = ms(t);
        let t = Instant::now();
        drop(copy);
        let dropped = ms(t);
        eprintln!(
            "{n} photos: copy {copied:.2} ms; held copy: first edit {first:.3} ms, a second photo {second:.3} ms, again {third:.3} ms; count on the copy {count:.0} ms (= {counted}); drop {dropped:.1} ms"
        );
    }
}

/// `n` photos an image generator made, tagged with their recipes' names and a keyword of the user's own: 120 models,
/// 1500 LoRAs (one to four a photo) and 60 embeddings, 400 keywords of the user's.
fn generated(n: u64) -> Catalog {
    use lightcraft_meta::{Lora, Recipe};
    let ops = (0..n)
        .map(|i| {
            let mut p = Photo::new(
                PhotoId(i + 1),
                Source::Demo { scene: (i % 20) as u32 },
                &format!("g{i:06}.png"),
                "PNG",
                1024,
                1024,
                "2026-01-01T00:00:00",
            );
            let r = mix64(i);
            let loras = (0..1 + r % 4)
                .map(|k| Lora { name: format!("lora{}", (r >> (8 * k)) % 1500), strength: Some(0.1 * (1 + r % 10) as f64), ..Lora::default() })
                .collect();
            let recipe = Recipe { model: format!("model{}", r % 120), loras, embeddings: vec![format!("emb{}", r % 60)], ..Recipe::default() };
            p.meta.keywords = crate::recipe::recipe_keywords(&recipe);
            p.meta.keywords.push(format!("own{}", (r >> 40) % 400));
            p.meta.recipe = Some(Box::new(recipe));
            Op::AddPhoto { photo: Box::new(p) }
        })
        .collect();
    let mut c = Catalog::new();
    c.apply(Op::Batch { ops }).unwrap();
    c
}

/// What the panels wait for after a keyword is given to one photo: the keyword tree, the index and the names, followed from
/// before the edit, against counted anew (by a clone, which starts without)
/// (`cargo test --release -p lightcraft-catalog --lib scale_keyword_edit -- --ignored --nocapture`).
#[test]
#[ignore]
fn scale_keyword_edit() {
    let mut c = generated(170_000);
    let ask = |c: &Catalog| {
        let t = Instant::now();
        let told = (c.keyword_tree().len(), c.keyword_index().entries().len(), c.keyword_names().named("own1").len());
        (told, t.elapsed().as_secs_f64() * 1e3)
    };
    ask(&c);
    for round in 0..5u64 {
        let id = PhotoId(1 + round * 30_011);
        let mut meta = c.photo(id).unwrap().meta.clone();
        meta.keywords.push("own1".into());
        let t = Instant::now();
        c.apply(Op::SetMeta { id, meta: Box::new(meta) }).unwrap();
        let edit = t.elapsed().as_secs_f64() * 1e3;
        let (followed, (anew, all)) = (ask(&c), ask(&c.clone()));
        assert_eq!(followed.0, anew);
        eprintln!("one photo's keywords: edit {edit:.2} ms, then followed {:.1} ms, counted anew {all:.1} ms", followed.1);
    }
    // what a panel pays to know a selection of every photo again: a key made of all of it, or a comparison with a copy
    use std::hash::{BuildHasher, BuildHasherDefault, DefaultHasher};
    let all: Vec<PhotoId> = c.photos().map(|p| p.id).collect();
    let copy = all.clone();
    let t = Instant::now();
    let key = BuildHasherDefault::<DefaultHasher>::default().hash_one(std::hint::black_box(&all));
    let hashed = t.elapsed().as_secs_f64() * 1e3;
    let t = Instant::now();
    let same = std::hint::black_box(&all) == std::hint::black_box(&copy);
    eprintln!("every photo selected: key {hashed:.2} ms, comparison {:.3} ms ({key:x}, {same})", t.elapsed().as_secs_f64() * 1e3);
}

/// What keyword suggestions cost in a library of generated pictures: after an edit of the keywords (cold), and for
/// another selection (warm)
/// (`cargo test --release -p lightcraft-catalog --lib scale_generated_suggestions -- --ignored --nocapture`).
#[test]
#[ignore]
fn scale_generated_suggestions() {
    let mut c = generated(170_000);
    let (mut cold, mut warm) = (Vec::new(), Vec::new());
    let mut offered = Vec::new();
    for round in 0..9u64 {
        let info = Some(crate::keywords::KeywordInfo { include_on_export: round % 2 == 0, ..Default::default() });
        c.apply(Op::SetKeyword { path: "own0".into(), info }).unwrap();
        for (times, id) in [(&mut cold, 1 + round), (&mut warm, 50_001 + round)] {
            let current = c.photo(PhotoId(id)).unwrap().meta.keywords.clone();
            let t = Instant::now();
            offered = c.keyword_suggestions(&current, "", 12);
            times.push(t.elapsed().as_secs_f64() * 1e3);
        }
    }
    for (what, mut times) in [("cold", cold), ("warm", warm)] {
        times.sort_by(f64::total_cmp);
        eprintln!("suggestions, {what}: best {:.1} ms, median {:.1} ms, worst {:.1} ms", times[0], times[4], times[8]);
    }
    eprintln!("  = {offered:?}");
}
