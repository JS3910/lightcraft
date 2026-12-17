//! What an image generator made a picture with: the model, the refiner, the LoRAs with their strengths, the embeddings
//! and the main sampler settings, read from the parameters the generator embedded ([`crate::generation`] reads the same
//! text for the run's fingerprint).
//!
//! Two formats are read: SwarmUI's JSON object, and the plain text Automatic1111, Forge and SD.Next write (the prompt, a
//! `Negative prompt:` line, then a line of `Steps: 30, Sampler: …` settings). The prompts themselves are not kept.
//!
//! Names are the file's own name, without its folder and its extension: generators write the same model as
//! `art/dusk_v2`, `favourites/art/dusk_v2` or `dusk_v2.safetensors`, depending on where it was kept that day. The hash
//! written next to a name says which file it was whatever it is called, so a library can follow a renamed model.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// What a generated picture was made with. Fields the file says nothing about are empty.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Recipe {
    /// The (base) model.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub model: String,
    /// Its hash ([`clean_hash`]), and its name in the file where `model` is a later name of it.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub model_hash: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub model_recorded: String,
    /// The refiner's model, when it is another than the base; its hash and its name in the file as the base's.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub refiner: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub refiner_hash: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub refiner_recorded: String,
    /// The share of the steps the refiner did (0…1), and how much it enlarged the picture.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refiner_control: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refiner_upscale: Option<f64>,
    /// In the order the file lists them, without those at strength 0: they add nothing to the model, so the picture is
    /// the one made without them. One used at two strengths (in two parts of the prompt) is there twice.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub loras: Vec<Lora>,
    /// The embeddings (textual inversions) of the prompt, and those of the negative prompt.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub embeddings: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub negative_embeddings: Vec<String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub seed: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub steps: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cfg: Option<f64>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub sampler: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub scheduler: String,
}

/// A LoRA and the strength it was used at (`None`: the file doesn't say).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Lora {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strength: Option<f64>,
    /// Its hash ([`clean_hash`]), and its name in the file where `name` is a later name of it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub hash: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub recorded: String,
}

/// How much of a hash is kept: as much as Automatic1111 writes of a LoRA's. SwarmUI writes the same one whole.
const HASH: usize = 12;

/// A hash as it is compared: lower case, without `0x`, its first digits only. Empty for what is none.
///
/// For a LoRA the generators agree, but for how many digits they write (8 in older files). For a model they hash
/// different things, and the length tells which: 12 digits here are SwarmUI's (the weights), 10 are Automatic1111's
/// (the whole file), 8 are its older versions' (a piece of the file).
fn clean_hash(hash: &str) -> String {
    let hash = hash.trim().to_ascii_lowercase();
    let hash = hash.strip_prefix("0x").unwrap_or(&hash);
    if hash.len() < 8 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        return String::new();
    }
    hash.get(..HASH).unwrap_or(hash).to_string()
}

/// What a JPEG, PNG or WebP file says it was made with. `None` for any other file, and one without a generator's
/// parameters.
pub fn recipe(bytes: &[u8]) -> Option<Recipe> {
    let text = crate::generation::parameters(bytes, |t| t.contains(crate::generation::MARKER) || settings_at(t).is_some())?;
    if text.contains(crate::generation::MARKER) { from_swarm(&text) } else { from_text(&text) }
}

// ---- SwarmUI

fn from_swarm(text: &str) -> Option<Recipe> {
    let json = text.get(text.find('{')?..)?;
    let root = serde_json::Deserializer::from_str(json).into_iter::<Value>().next()?.ok()?;
    let params = root.get(crate::generation::MARKER)?.as_object().filter(|p| !p.is_empty())?;
    let extra = root.get("sui_extra_data");
    let string = |key: &str| params.get(key).map(as_text).unwrap_or_default();
    let number = |key: &str| params.get(key).and_then(as_number);
    // newer versions list every model file they used with its hash
    let files: Vec<(String, String, String)> = root
        .get("sui_models")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|m| {
            let text = |key: &str| m.get(key).map(as_text).unwrap_or_default();
            (text("param"), short_name(&text("name")), clean_hash(&text("hash")))
        })
        .collect();
    let hash = |param: &str, name: &str| files.iter().find(|f| f.0 == param && same(&f.1, name)).map(|f| f.2.clone()).unwrap_or_default();
    let model = short_name(&string("model"));
    let model_hash = hash("model", &model);
    let refiner = short_name(&string("refinermodel"));
    let (refiner, refiner_hash) = other_model((&model, &model_hash), hash("refinermodel", &refiner), refiner);
    let strengths = params.get("loraweights").map(list).unwrap_or_default();
    // the text encoder's own strengths, when they were set apart from the model's
    let encoder = params.get("loratencweights").map(list).unwrap_or_default();
    let at = |list: &[String], i: usize| list.get(i).and_then(|s| finite(s));
    let loras = params
        .get("loras")
        .map(list)
        .unwrap_or_default()
        .iter()
        .enumerate()
        .map(|(i, name)| {
            let name = short_name(name);
            let hash = hash("loras", &name);
            Lora { name, strength: strength(at(&strengths, i), at(&encoder, i)), hash, recorded: String::new() }
        })
        .collect();
    let mut known: Vec<String> = params.get("used_embeddings").or_else(|| extra.and_then(|e| e.get("used_embeddings"))).map(list).unwrap_or_default();
    known.iter_mut().for_each(|n| *n = n.replace('\\', "/"));
    // the longest first: `detail-neg` is not `detail`
    known.sort_by_key(|n| std::cmp::Reverse(n.len()));
    Some(Recipe {
        model,
        model_hash,
        model_recorded: String::new(),
        refiner,
        refiner_hash,
        refiner_recorded: String::new(),
        refiner_control: number("refinercontrolpercentage"),
        refiner_upscale: number("refinerupscale"),
        loras: distinct(loras),
        embeddings: prompt_embeddings(&string("prompt"), &known),
        negative_embeddings: prompt_embeddings(&string("negativeprompt"), &known),
        seed: string("seed"),
        steps: number("steps").and_then(whole),
        cfg: number("cfgscale"),
        sampler: string("sampler"),
        scheduler: string("scheduler"),
    })
}

/// The embeddings a SwarmUI prompt calls: `embedding:folder/name.safetensors` in the text sent to the model, or
/// `<embed:folder/name>` as typed. `known` are the names the file lists, longest first: they say where a name with a
/// space in it ends.
fn prompt_embeddings(prompt: &str, known: &[String]) -> Vec<String> {
    let prompt = prompt.replace('\\', "/");
    let mut out = Vec::new();
    for (call, ends) in [("embedding:", " \t\r\n,<>():"), ("<embed:", ">:")] {
        for (at, _) in prompt.match_indices(call) {
            let rest = prompt.get(at + call.len()..).unwrap_or("");
            let name = match known.iter().find(|k| !k.is_empty() && rest.starts_with(k.as_str())) {
                Some(k) => k.as_str(),
                None => rest.split(|c| ends.contains(c)).next().unwrap_or(""),
            };
            push_name(&mut out, name);
        }
    }
    out
}

fn as_text(v: &Value) -> String {
    match v {
        Value::String(s) => s.trim().to_string(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

fn as_number(v: &Value) -> Option<f64> {
    finite(&as_text(v))
}

/// A list, or the same written as one text with commas (older versions).
fn list(v: &Value) -> Vec<String> {
    match v {
        Value::Array(items) => items.iter().map(as_text).collect(),
        Value::String(s) => s.split(',').map(|x| x.trim().to_string()).collect(),
        Value::Number(n) => vec![n.to_string()],
        _ => Vec::new(),
    }
}

// ---- Automatic1111, Forge, SD.Next

/// Where the settings (`Steps: 30, Sampler: …`) start: the last line that begins with them.
fn settings_at(text: &str) -> Option<usize> {
    let at = text.rfind("\nSteps: ").map(|i| i + 1).or_else(|| text.starts_with("Steps: ").then_some(0))?;
    text.get(at..).is_some_and(|s| s.contains("Seed: ") || s.contains("Sampler: ")).then_some(at)
}

fn from_text(text: &str) -> Option<Recipe> {
    let (head, settings) = text.split_at_checked(settings_at(text)?)?;
    let (prompt, negative) = match head.strip_prefix("Negative prompt:") {
        Some(negative) => ("", negative),
        None => head.split_once("\nNegative prompt:").unwrap_or((head, "")),
    };
    let fields = fields(settings);
    let get = |key: &str| fields.iter().find(|f| f.0 == key).map(|f| f.1.as_str()).unwrap_or_default();
    let model = short_name(get("Model"));
    let model_hash = clean_hash(get("Model hash"));
    let (refiner, hash) = split_hash([get("Refiner"), get("Hires checkpoint")].into_iter().find(|r| !r.is_empty()).unwrap_or(""));
    let (refiner, refiner_hash) = other_model((&model, &model_hash), clean_hash(hash), short_name(refiner));
    let hashes: Vec<(String, String)> = names_and_hashes(get("Lora hashes")).map(|(n, hash)| (short_name(n), clean_hash(hash))).collect();
    let mut loras = prompt_loras(prompt);
    if loras.is_empty() {
        // the prompt was saved without its tags; the hashes still name them
        loras = hashes.iter().map(|(name, _)| Lora { name: name.clone(), ..Lora::default() }).collect();
    }
    for l in &mut loras {
        l.hash = hashes.iter().find(|(name, _)| same(name, &l.name)).map(|(_, hash)| hash.clone()).unwrap_or_default();
    }
    // an embedding is a plain word of the prompt: the lists say which words are, the prompts on which side
    let (mut embeddings, mut negative_embeddings) = (Vec::new(), Vec::new());
    for name in names_and_hashes(get("TI hashes")).map(|(name, _)| name).chain(get("Embeddings").split(',')).map(str::trim).filter(|n| !n.is_empty())
    {
        let (in_prompt, in_negative) = (has_word(prompt, name), has_word(negative, name));
        if in_negative || (!in_prompt && name.to_ascii_lowercase().contains("neg")) {
            push_name(&mut negative_embeddings, name);
        }
        if in_prompt || (!in_negative && !name.to_ascii_lowercase().contains("neg")) {
            push_name(&mut embeddings, name);
        }
    }
    Some(Recipe {
        model,
        model_hash,
        model_recorded: String::new(),
        refiner,
        refiner_hash,
        refiner_recorded: String::new(),
        refiner_control: None,
        refiner_upscale: None,
        loras: distinct(loras),
        embeddings,
        negative_embeddings,
        seed: get("Seed").to_string(),
        steps: finite(get("Steps")).and_then(whole),
        cfg: finite(get("CFG scale")),
        sampler: get("Sampler").to_string(),
        scheduler: get("Schedule type").to_string(),
    })
}

/// `Key: value, Key: "a value, with commas"` as pairs, the quotes taken off.
fn fields(settings: &str) -> Vec<(&str, String)> {
    let (mut quoted, mut escaped) = (false, false);
    settings
        .split(|c| {
            match c {
                _ if escaped => escaped = false,
                '\\' if quoted => escaped = true,
                '"' => quoted = !quoted,
                _ => return c == ',' && !quoted,
            }
            false
        })
        .filter_map(|field| field.split_once(':'))
        .map(|(key, value)| {
            let value = value.trim();
            let value = value.strip_prefix('"').and_then(|v| v.strip_suffix('"')).unwrap_or(value);
            (key.trim(), value.to_string())
        })
        .collect()
}

/// The `<lora:name:strength>` and `<lora:name:text encoder:model>` tags of a prompt (`<lyco:…>` too). Without a strength
/// it is 1.
fn prompt_loras(prompt: &str) -> Vec<Lora> {
    let mut out = Vec::new();
    for (at, _) in prompt.match_indices('<') {
        let Some(tag) = prompt.get(at + 1..).and_then(|t| t.split_once('>')).map(|t| t.0) else { break };
        let mut parts = tag.split(':');
        if !parts.next().is_some_and(|kind| kind.eq_ignore_ascii_case("lora") || kind.eq_ignore_ascii_case("lyco")) {
            continue;
        }
        let name = short_name(parts.next().unwrap_or(""));
        let (mut model, mut encoder, mut given) = (None, None, 0);
        for part in parts {
            match part.split_once('=') {
                Some(("unet", s)) => model = finite(s),
                Some(("te", s)) => encoder = finite(s),
                Some(_) => {}
                None if given == 0 => (encoder, given) = (finite(part), 1),
                None if given == 1 => (model, given) = (finite(part), 2),
                None => {}
            }
        }
        let alone = model.is_none() && encoder.is_none();
        let strength = if alone { Some(1.0) } else { strength(model.or(encoder), encoder) };
        out.push(Lora { name, strength, ..Lora::default() });
    }
    out
}

/// The pairs of `name: hash, name: hash`.
fn names_and_hashes(list: &str) -> impl Iterator<Item = (&str, &str)> {
    list.split(',').filter_map(|part| part.rsplit_once(':')).map(|(name, hash)| (name.trim(), hash.trim()))
}

/// `dusk_v2 [0a1b2c3d]` as the name and the hash.
fn split_hash(name: &str) -> (&str, &str) {
    name.rsplit_once(" [").and_then(|(name, hash)| Some((name, hash.strip_suffix(']')?))).unwrap_or((name, ""))
}

/// A refiner's name and hash, both empty when it is the base `model` (its name and hash) itself.
fn other_model(model: (&str, &str), hash: String, name: String) -> (String, String) {
    if same(&name, model.0) || (!hash.is_empty() && hash == model.1) { Default::default() } else { (name, hash) }
}

/// Whether `word` stands in `text` on its own, whatever its case.
fn has_word(text: &str, word: &str) -> bool {
    let (text, word) = (text.to_lowercase(), word.to_lowercase());
    let inside = |c: char| c.is_alphanumeric() || c == '_' || c == '-';
    text.match_indices(&word).any(|(at, _)| {
        let before = text.get(..at).and_then(|t| t.chars().next_back());
        let after = text.get(at + word.len()..).and_then(|t| t.chars().next());
        !before.is_some_and(inside) && !after.is_some_and(inside)
    })
}

// ---- names and numbers

/// The extensions of model files, as generators write them.
const EXTENSIONS: [&str; 7] = [".safetensors", ".sft", ".ckpt", ".gguf", ".pth", ".pt", ".bin"];

/// A model's name without its folder and extension. Empty for a placeholder such as `(Use Base)`.
fn short_name(path: &str) -> String {
    let path = path.trim();
    if path.starts_with('(') && path.ends_with(')') && !path.contains(['/', '\\']) {
        return String::new();
    }
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    // a prompt wrapped inside a tag: the name is on the first line
    let name = name.lines().next().unwrap_or(name).trim_end();
    let end = EXTENSIONS
        .iter()
        .find_map(|e| name.len().checked_sub(e.len()).filter(|at| name.get(*at..).is_some_and(|tail| tail.eq_ignore_ascii_case(e))))
        .unwrap_or(name.len());
    name.get(..end).unwrap_or(name).trim().to_string()
}

fn same(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// Add the name of `path` unless it is empty or there already.
fn push_name(out: &mut Vec<String>, path: &str) {
    let name = short_name(path);
    if !name.is_empty() && !out.iter().any(|n| same(n, &name)) {
        out.push(name);
    }
}

/// The strength a LoRA is said to have been used at: the model's, or the text encoder's where only that did anything.
fn strength(model: Option<f64>, encoder: Option<f64>) -> Option<f64> {
    if model == Some(0.0) { encoder.or(model) } else { model }
}

/// Each LoRA once per strength, without the nameless and those at strength 0.
fn distinct(loras: Vec<Lora>) -> Vec<Lora> {
    let mut out: Vec<Lora> = Vec::new();
    for l in loras {
        if !l.name.is_empty() && l.strength != Some(0.0) && !out.iter().any(|o| same(&o.name, &l.name) && o.strength == l.strength) {
            out.push(l);
        }
    }
    out
}

fn finite(s: &str) -> Option<f64> {
    s.trim().parse().ok().filter(|n: &f64| n.is_finite())
}

fn whole(n: f64) -> Option<u32> {
    (0.0..=f64::from(u32::MAX)).contains(&n).then_some(n as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SWARM: &str = r#"{"sui_image_params": {
        "prompt": "embedding:style\\Soft Glow.safetensors a lighthouse <embed:style/grain> (embedding:bloom:1.2)",
        "negativeprompt": "embedding:style\\Soft Glow-neg.safetensors fog",
        "model": "favourites/art/Dusk_v2.1", "refinermodel": "art/noon_v1", "refinercontrolpercentage": 0.2, "seed": 7, "steps": 30,
        "loras": ["light/dark", "shape/Waves 2_last", "light/dark", "light/dark", "off"], "loraweights": ["0.25", "-1.5", "0.5", "0.25", "0"]},
        "sui_extra_data": {"used_embeddings": ["style/Soft Glow", "style/Soft Glow-neg"]},
        "sui_models": [{"name": "favourites/art/Dusk_v2.1.safetensors", "param": "model", "hash": "0xAAAAAAAAAAAAAAAA"},
            {"name": "light/dark.safetensors", "param": "loras", "hash": "0x5e6f5e6f5e6f5e6f"}, {"name": "art/noon_v1.safetensors", "param": "refinermodel"}]}"#;

    const TEXT: &str = "a lighthouse, glow <lora:light/dark:0.7> <lora:waves> <lora:off:0.0> <lora:words\nmore:0.4:0>\nNegative prompt: fog, BadFog-neg\n\
        Steps: 25, Sampler: DPM++ 2M, CFG scale: 5.5, Seed: 99, Model hash: 0a1b0a1b0a, Model: dusk_v2, Refiner: noon_v1 [0a1b2c3d4e], \
        Template: \"a, Model: wrong, \\\"b\\\"\", TI hashes: \"glow: 1a2b, BadFog-neg: 3c4d\", Lora hashes: \"dark: 5e6f5e6f5e6f\"";

    fn lora(name: &str, strength: f64) -> Lora {
        // one LoRA of the two files has a hash, the same in both
        let hash = if name == "dark" { "5e6f5e6f5e6f" } else { "" };
        Lora { name: name.into(), strength: Some(strength), hash: hash.into(), ..Lora::default() }
    }

    #[test]
    fn a_swarmui_file_gives_names_without_folders_and_each_strength() {
        let r = from_swarm(SWARM).unwrap();
        assert_eq!((r.model.as_str(), r.refiner.as_str()), ("Dusk_v2.1", "noon_v1"), "a version number is not an extension");
        assert_eq!(r.loras, [lora("dark", 0.25), lora("Waves 2_last", -1.5), lora("dark", 0.5)]);
        // a name with a space is read whole, and one name that starts another is not taken for it
        assert_eq!(r.embeddings, ["Soft Glow", "bloom", "grain"]);
        assert_eq!(r.negative_embeddings, ["Soft Glow-neg"]);
        assert_eq!((r.model_hash.as_str(), r.refiner_hash.as_str()), ("aaaaaaaaaaaa", ""));
        // the base model refining its own picture is no second model, under another name either
        let renamed = SWARM.replace(r#""param": "refinermodel""#, r#""param": "refinermodel", "hash": "0xaaaaaaaaaaaaaaaa""#);
        assert_eq!(from_swarm(&renamed).unwrap().refiner, "");
        for same in ["other/dusk_V2.1.safetensors", "(Use Base)"] {
            assert_eq!(from_swarm(&SWARM.replace("art/noon_v1", same)).unwrap().refiner, "", "{same}");
        }
    }

    #[test]
    fn an_automatic1111_text_gives_the_same_facts() {
        let r = from_text(TEXT).unwrap();
        assert_eq!((r.model.as_str(), r.refiner.as_str(), r.sampler.as_str()), ("dusk_v2", "noon_v1", "DPM++ 2M"));
        assert_eq!((r.model_hash.as_str(), r.refiner_hash.as_str()), ("0a1b0a1b0a", "0a1b2c3d4e"));
        assert_eq!((r.steps, r.cfg, r.seed.as_str()), (Some(25), Some(5.5), "99"));
        assert_eq!(r.loras, [lora("dark", 0.7), lora("waves", 1.0), lora("words", 0.4)], "one at 0 did nothing");
        assert_eq!((r.embeddings, r.negative_embeddings), (vec!["glow".to_string()], vec!["BadFog-neg".to_string()]));
        // without tags in the prompt the hashes name the LoRAs, and no strength is made up
        let untagged = TEXT.replace('<', "[");
        assert_eq!(from_text(&untagged).unwrap().loras, [Lora { strength: None, ..lora("dark", 0.0) }]);
    }

    #[test]
    fn text_that_is_no_generators_has_no_recipe() {
        for text in ["", "Steps: up to the lighthouse", "a walk\nSteps: 400", "{\"sui_image_params\": 1}"] {
            assert!(settings_at(text).is_none() && from_swarm(text).is_none(), "{text}");
        }
    }

    proptest::proptest! {
        #[test]
        fn any_text_is_read_without_a_panic(text in "[<>:,\"\\\\ \\nA-c\u{130}\u{3a3}0-9(){}.]{0,80}") {
            let _ = from_text(&format!("{text}\nNegative prompt:{text}\nSteps: 1, Seed: 2, TI hashes: \"{text}\", {text}"));
            let _ = from_swarm(&serde_json::json!({"sui_image_params": {"prompt": text, "model": text, "loras": text}}).to_string());
        }
    }
}
