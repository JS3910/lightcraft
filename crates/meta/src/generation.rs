//! Which run of an image generator a picture file came from, read from the parameters the generator embedded.
//!
//! SwarmUI writes a JSON object into every image: in a JPEG's or WebP's Exif `UserComment`, and in a PNG text chunk
//! with the keyword `parameters`. Its `sui_image_params` member holds every setting of the run (prompt, seed, model,
//! sizes, …), so all the files one run wrote (the base image, the upscaled one, each refined segment and the final)
//! carry the same object; `sui_extra_data` says which of them are intermediates and when in the run each was made.
//! [`generation`] reduces that to what grouping the files needs. Nothing else of the parameters is kept.
//!
//! Only this one format is read. A compressed PNG text chunk (`zTXt`, or `iTXt` with its compression flag set) is
//! not: SwarmUI does not write one.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

/// What a generated picture's embedded parameters say about the run it came from.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Generation {
    /// A fingerprint of the run's parameters: files with the same key were written by runs with identical settings.
    pub key: String,
    /// The generator marked the file as an intermediate (not the run's final image).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub intermediate: bool,
    /// How far into the run the file was made, in seconds: later stages have greater values.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seconds: Option<f64>,
}

/// Embedded parameters longer than this are not read (SwarmUI's are a few kilobytes).
const MAX_TEXT: usize = 4 << 20;
const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";
pub(crate) const MARKER: &str = "sui_image_params";

/// The generation a JPEG, PNG or WebP file's embedded SwarmUI parameters describe. `None` for any other file, a file
/// without the parameters, and parameters that cannot be read.
pub fn generation(bytes: &[u8]) -> Option<Generation> {
    from_json(&parameters(bytes, |t| t.contains(MARKER))?)
}

/// The text an image generator embedded in a JPEG, PNG or WebP file, when it `is` one the caller reads.
pub(crate) fn parameters(bytes: &[u8], is: impl Fn(&str) -> bool) -> Option<String> {
    if bytes.starts_with(PNG_SIGNATURE) {
        png_parameters(bytes, &is).or_else(|| user_comment(bytes, &is))
    } else if bytes.starts_with(&[0xff, 0xd8]) || (bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP")) {
        user_comment(bytes, &is)
    } else {
        None
    }
}

/// The generation a SwarmUI parameters text describes: a JSON object, possibly after other text.
fn from_json(text: &str) -> Option<Generation> {
    let json = text.get(text.find('{')?..)?;
    // (text after the object is ignored; nesting deeper than serde_json's limit is refused, not followed)
    let root = serde_json::Deserializer::from_str(json).into_iter::<Value>().next()?.ok()?;
    let params = root.get(MARKER)?.as_object().filter(|p| !p.is_empty())?;
    let mut hash = Sha256::new();
    for (name, value) in sorted(params) {
        canonical(&Value::String(name.clone()), &mut hash);
        canonical(value, &mut hash);
    }
    let key = hash.finalize().iter().take(16).map(|b| format!("{b:02x}")).collect();
    let extra = root.get("sui_extra_data");
    let intermediate = extra.and_then(|e| e.get("intermediate")).is_some_and(|v| !matches!(v, Value::Null | Value::Bool(false)));
    let seconds = extra.and_then(|e| e.get("generation_time")).and_then(duration);
    Some(Generation { key, intermediate, seconds })
}

fn sorted(map: &serde_json::Map<String, Value>) -> Vec<(&String, &Value)> {
    let mut members: Vec<_> = map.iter().collect();
    members.sort_by(|a, b| a.0.cmp(b.0));
    members
}

/// Feed `v` to `hash` in a form that does not depend on the order of an object's members or on white space.
fn canonical(v: &Value, hash: &mut Sha256) {
    match v {
        Value::Null => hash.update(b"n"),
        Value::Bool(b) => hash.update(if *b { b"t" } else { b"f" }),
        Value::Number(n) => {
            hash.update(b"#");
            hash.update(n.to_string().as_bytes());
            hash.update(b";");
        }
        Value::String(s) => {
            hash.update(b"\"");
            hash.update((s.len() as u64).to_le_bytes());
            hash.update(s.as_bytes());
        }
        Value::Array(items) => {
            hash.update(b"[");
            items.iter().for_each(|item| canonical(item, hash));
            hash.update(b"]");
        }
        Value::Object(map) => {
            hash.update(b"{");
            for (name, value) in sorted(map) {
                canonical(&Value::String(name.clone()), hash);
                canonical(value, hash);
            }
            hash.update(b"}");
        }
    }
}

/// Seconds from SwarmUI's `"9.22 sec"`, `"2.10 min"` or `"1.20 hr"`, or from a bare number of seconds.
fn duration(v: &Value) -> Option<f64> {
    let seconds = match v {
        Value::Number(n) => n.as_f64()?,
        Value::String(s) => {
            let mut words = s.split_whitespace();
            let amount: f64 = words.next()?.parse().ok()?;
            let unit = match words.next().map(str::to_ascii_lowercase).as_deref() {
                None | Some("s" | "sec" | "secs" | "second" | "seconds") => 1.0,
                Some("min" | "mins" | "minute" | "minutes") => 60.0,
                Some("hr" | "hrs" | "hour" | "hours") => 3600.0,
                Some(_) => return None,
            };
            amount * unit
        }
        _ => return None,
    };
    (seconds.is_finite() && seconds >= 0.0).then_some(seconds)
}

/// The text of the file's Exif `UserComment`, when it `is` a generator's parameters.
fn user_comment(bytes: &[u8], is: &dyn Fn(&str) -> bool) -> Option<String> {
    let exif = crate::embedded(bytes).exif?;
    let tiff = craft_tiff::Tiff::parse(crate::strip_exif_header(&exif)).ok()?;
    let raw = tiff.exif()?.bytes(craft_tiff::tags::USER_COMMENT)?;
    if raw.len() > MAX_TEXT {
        return None;
    }
    // Exif: eight bytes naming the character code, then the text. "UNICODE" is UTF-16 in an order writers disagree
    // on, so each reading is tried and the one that shows the parameters is taken.
    let (code, text) = raw.split_at_checked(8).unwrap_or((&[], raw));
    let utf16 = |big: bool| {
        // (an odd last byte is no character)
        let (pairs, _) = text.as_chunks::<2>();
        let units: Vec<u16> = pairs.iter().map(|c| if big { u16::from_be_bytes(*c) } else { u16::from_le_bytes(*c) }).collect();
        String::from_utf16_lossy(&units)
    };
    let readings = if code == b"UNICODE\0" {
        vec![utf16(false), utf16(true)]
    } else {
        vec![String::from_utf8_lossy(text).into_owned(), String::from_utf8_lossy(raw).into_owned(), utf16(false), utf16(true)]
    };
    readings.into_iter().find(|t| is(t))
}

/// The text of a PNG's `parameters` text chunk (`tEXt`, or an uncompressed `iTXt`), when it `is` a generator's.
fn png_parameters(bytes: &[u8], is: &dyn Fn(&str) -> bool) -> Option<String> {
    let mut at = PNG_SIGNATURE.len();
    loop {
        let header = bytes.get(at..at.checked_add(8)?)?;
        let len = u32::from_be_bytes([header[0], header[1], header[2], header[3]]) as usize;
        let data_at = at + 8;
        let data = bytes.get(data_at..data_at.checked_add(len)?)?;
        match &header[4..8] {
            b"IEND" => return None,
            kind @ (b"tEXt" | b"iTXt") if len <= MAX_TEXT => {
                if let Some(rest) = data.strip_prefix(b"parameters\0") {
                    let text = if kind == b"tEXt" {
                        Some(rest)
                    } else {
                        // compression flag, compression method, language\0, translated keyword\0, text
                        rest.split_first_chunk::<2>().filter(|(flags, _)| flags[0] == 0).and_then(|(_, rest)| rest.splitn(3, |b| *b == 0).nth(2))
                    };
                    if let Some(text) = text {
                        // (tEXt is Latin-1 by the specification; generators write UTF-8 into it)
                        let text = String::from_utf8(text.to_vec()).unwrap_or_else(|_| text.iter().map(|b| char::from(*b)).collect());
                        if is(&text) {
                            return Some(text);
                        }
                    }
                }
            }
            _ => {}
        }
        // the chunk's data and its CRC
        at = data_at.checked_add(len)?.checked_add(4)?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PARAMS: &str = r#"{"sui_image_params": {"prompt": "a lighthouse at dusk", "seed": 7, "model": "m/one", "width": 64, "height": 48},
        "sui_extra_data": {"date": "2026-04-02", "generation_time": "9.22 sec"}}"#;

    /// A JPEG with nothing but an Exif block whose UserComment is `comment` (the eight code bytes included).
    fn jpeg(comment: &[u8]) -> Vec<u8> {
        let mut exif = craft_tiff::IfdBuilder::new();
        exif.set(craft_tiff::tags::USER_COMMENT, craft_tiff::Value::Undefined(comment.to_vec()));
        let mut ifd0 = craft_tiff::IfdBuilder::new();
        ifd0.set_child(craft_tiff::tags::EXIF_IFD, exif);
        let tiff = craft_tiff::TiffWriter::new(craft_tiff::ByteOrder::Little, false).write(&[ifd0]).unwrap();
        let payload = [b"Exif\0\0".as_slice(), &tiff].concat();
        let mut j = vec![0xff, 0xd8, 0xff, 0xe1];
        j.extend(u16::try_from(payload.len() + 2).unwrap().to_be_bytes());
        j.extend(payload);
        j.extend([0xff, 0xd9]);
        j
    }

    fn unicode(text: &str, big: bool) -> Vec<u8> {
        let mut c = b"UNICODE\0".to_vec();
        c.extend(text.encode_utf16().flat_map(|u| if big { u.to_be_bytes() } else { u.to_le_bytes() }));
        c
    }

    fn png(chunks: &[(&[u8; 4], Vec<u8>)]) -> Vec<u8> {
        let mut p = PNG_SIGNATURE.to_vec();
        for (kind, data) in chunks.iter().chain(&[(b"IEND", Vec::new())]) {
            p.extend(u32::try_from(data.len()).unwrap().to_be_bytes());
            p.extend(*kind);
            p.extend(data);
            p.extend([0; 4]);
        }
        p
    }

    #[test]
    fn the_same_parameters_are_found_however_the_file_carries_them() {
        let want = from_json(PARAMS).unwrap();
        assert!(!want.intermediate);
        assert!(want.seconds.is_some_and(|s| s > 9.0 && s < 10.0));
        let itxt = [b"parameters\0\0\0\0\0".as_slice(), PARAMS.as_bytes()].concat();
        let text = [b"parameters\0".as_slice(), PARAMS.as_bytes()].concat();
        for (how, file) in [
            ("UTF-16, low byte first", jpeg(&unicode(PARAMS, false))),
            ("UTF-16, high byte first", jpeg(&unicode(PARAMS, true))),
            ("ASCII", jpeg(&[b"ASCII\0\0\0".as_slice(), PARAMS.as_bytes()].concat())),
            ("PNG iTXt", png(&[(b"IHDR", vec![0; 13]), (b"iTXt", itxt)])),
            ("PNG tEXt after another text chunk", png(&[(b"tEXt", b"Software\0x".to_vec()), (b"tEXt", text)])),
        ] {
            assert_eq!(generation(&file), Some(want.clone()), "{how}");
        }
    }

    #[test]
    fn the_key_follows_the_settings_and_nothing_else() {
        let key = |json: &str| from_json(json).map(|g| g.key);
        let base = key(PARAMS).unwrap();
        // another member order, other white space, another stage of the same run
        let again = r#"{"sui_extra_data":{"intermediate":"intermediate output","generation_time":"0.5 min"},
            "sui_image_params":{"height":48,"width":64,"model":"m/one","seed":7,"prompt":"a lighthouse at dusk"}}"#;
        assert_eq!(key(again).as_ref(), Some(&base));
        let stage = from_json(again).unwrap();
        assert!(stage.intermediate);
        assert!(stage.seconds > from_json(PARAMS).unwrap().seconds, "half a minute is later than nine seconds");
        // any setting that differs is another run; a number is not the text of that number
        for other in [PARAMS.replace("\"seed\": 7", "\"seed\": 8"), PARAMS.replace("\"seed\": 7", "\"seed\": \"7\""), PARAMS.replace("dusk", "dawn")]
        {
            assert!(key(&other).is_some_and(|k| k != base), "{other}");
        }
    }

    #[test]
    fn files_without_readable_parameters_have_no_generation() {
        let deep = format!("{{\"sui_image_params\": {}1{}}}", "[".repeat(2_000), "]".repeat(2_000));
        for (why, file) in [
            ("no Exif", vec![0xff, 0xd8, 0xff, 0xd9]),
            ("another program's comment", jpeg(&unicode("{\"prompt\": \"x\"}", false))),
            ("no settings", jpeg(&unicode("{\"sui_image_params\": {}}", false))),
            ("settings that are not an object", jpeg(&unicode("{\"sui_image_params\": [1, 2]}", false))),
            ("cut short", jpeg(&unicode(&PARAMS[..60], false))),
            ("nested without end", jpeg(&[b"ASCII\0\0\0".as_slice(), deep.as_bytes()].concat())),
            ("a compressed text chunk", png(&[(b"iTXt", [b"parameters\0\x01\0\0\0".as_slice(), PARAMS.as_bytes()].concat())])),
            ("a chunk longer than the file", [PNG_SIGNATURE, &[0xff, 0xff, 0xff, 0xff], b"tEXtparameters\0"].concat()),
            ("not a picture", PARAMS.as_bytes().to_vec()),
        ] {
            assert_eq!(generation(&file), None, "{why}");
        }
        // a time that says nothing is left out; the settings still count
        let odd = PARAMS.replace("9.22 sec", "soon");
        assert_eq!(from_json(&odd).map(|g| g.seconds), Some(None));
    }

    proptest::proptest! {
        /// Whatever bytes follow a picture's first ones, reading them ends without a panic.
        #[test]
        fn any_bytes_are_read_without_a_panic(tail in proptest::collection::vec(proptest::num::u8::ANY, 0..600), kind in 0..3usize) {
            let head: &[u8] = [PNG_SIGNATURE, &[0xff, 0xd8, 0xff, 0xe1], b"RIFF\0\0\0\0WEBP"][kind];
            let _ = generation(&[head, &tail].concat());
            let _ = from_json(&String::from_utf8_lossy(&tail));
        }
    }
}
