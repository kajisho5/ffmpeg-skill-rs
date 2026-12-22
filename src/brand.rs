//! brand.json as ffmpeg-skill's decision.load_brand() reads it (the defaults merged under the
//! file's own keys, a key no tool reads refused, `logo`/`font_file` resolved against the file's
//! folder), and the readings graphics and overlay make of it: color_hex(), brand_caption_style()
//! and overlay's layer_defaults().

use crate::py::py_str;
use crate::state::{DieOpts, die, die_with, not_ported, note, py_crash};
use serde_json::{Map, Value, json};
use std::path::Path;

fn input(msg: String, hint: Option<String>) -> ! {
    die_with(
        "input",
        msg,
        DieOpts {
            hint,
            ..Default::default()
        },
    )
}

fn defaults() -> Map<String, Value> {
    let v = json!({
        "font": "DejaVu Sans",
        "font_file": null,
        "colors": {"primary": "FFD200", "text": "FFFFFF", "outline": "000000", "background": "101418", "accent": "1E6F8E"},
        "logo": null,
        "logo_position": "top-right",
        "logo_scale": 160,
        "logo_opacity": 0.9,
        "safe_margin": 48,
        "caption": {"size": 26, "position": "bottom", "animate": "pop", "karaoke": false, "bold": true, "outline": 2},
        "styles": {},
        "lang": null,
        "loudness": {"lufs": -14, "tp": -1},
    });
    v.as_object().unwrap().clone()
}

fn keys(block: &str) -> Vec<&'static str> {
    let mut k: Vec<&str> = match block {
        "" => vec![
            "font",
            "font_file",
            "colors",
            "logo",
            "logo_position",
            "logo_scale",
            "logo_opacity",
            "safe_margin",
            "caption",
            "styles",
            "lang",
            "emoji_assets",
            "loudness",
        ],
        "colors" => vec![
            "primary",
            "text",
            "outline",
            "background",
            "accent",
            "upcoming",
        ],
        "styles" => vec!["caption"],
        _ => vec![
            "size",
            "position",
            "animate",
            "karaoke",
            "bold",
            "outline",
            "box",
            "color",
            "colour",
            "font",
            "emoji_assets",
        ],
    };
    k.sort();
    k
}

/// type(value).__name__ of a JSON value.
pub fn type_name(v: &Value) -> &'static str {
    match v {
        Value::Null => "NoneType",
        Value::Bool(_) => "bool",
        Value::Number(n) if n.is_f64() => "float",
        Value::Number(_) => "int",
        Value::String(_) => "str",
        Value::Array(_) => "list",
        Value::Object(_) => "dict",
    }
}

// ---- difflib.get_close_matches(word, possibilities, n=1) --------------------------------------

fn matching_total(a: &[char], b: &[char]) -> usize {
    // SequenceMatcher(None, a, b).get_matching_blocks(), summed (no junk: b is short)
    fn longest(
        a: &[char],
        b: &[char],
        alo: usize,
        ahi: usize,
        blo: usize,
        bhi: usize,
    ) -> (usize, usize, usize) {
        let (mut besti, mut bestj, mut bestsize) = (alo, blo, 0);
        let mut j2len: std::collections::HashMap<usize, usize> = Default::default();
        for (i, ai) in a.iter().enumerate().take(ahi).skip(alo) {
            let mut newj2len: std::collections::HashMap<usize, usize> = Default::default();
            for (j, bj) in b.iter().enumerate().take(bhi).skip(blo) {
                if bj != ai {
                    continue;
                }
                let k = j
                    .checked_sub(1)
                    .and_then(|p| j2len.get(&p))
                    .copied()
                    .unwrap_or(0)
                    + 1;
                newj2len.insert(j, k);
                if k > bestsize {
                    besti = i + 1 - k;
                    bestj = j + 1 - k;
                    bestsize = k;
                }
            }
            j2len = newj2len;
        }
        while besti > alo && bestj > blo && a[besti - 1] == b[bestj - 1] {
            besti -= 1;
            bestj -= 1;
            bestsize += 1;
        }
        while besti + bestsize < ahi
            && bestj + bestsize < bhi
            && a[besti + bestsize] == b[bestj + bestsize]
        {
            bestsize += 1;
        }
        (besti, bestj, bestsize)
    }
    let mut total = 0;
    let mut queue = vec![(0, a.len(), 0, b.len())];
    while let Some((alo, ahi, blo, bhi)) = queue.pop() {
        let (i, j, k) = longest(a, b, alo, ahi, blo, bhi);
        if k > 0 {
            total += k;
            if alo < i && blo < j {
                queue.push((alo, i, blo, j));
            }
            if i + k < ahi && j + k < bhi {
                queue.push((i + k, ahi, j + k, bhi));
            }
        }
    }
    total
}

/// The closest of `possibilities` to `word` with a ratio of at least 0.6, as difflib picks it.
pub fn close_match(word: &str, possibilities: &[&str]) -> Option<String> {
    let b: Vec<char> = word.chars().collect();
    let mut best: Option<(f64, String)> = None;
    for x in possibilities {
        let a: Vec<char> = x.chars().collect();
        let t = a.len() + b.len();
        let r = if t == 0 {
            1.0
        } else {
            2.0 * matching_total(&a, &b) as f64 / t as f64
        };
        if r >= 0.6 {
            let cand = (r, x.to_string());
            let better = match &best {
                None => true,
                Some((br, bx)) => r > *br || (r == *br && cand.1 > *bx),
            };
            if better {
                best = Some(cand);
            }
        }
    }
    best.map(|b| b.1)
}

fn check_brand_keys(data: &Map<String, Value>, path: &str) {
    let mut blocks: Vec<(&str, &Map<String, Value>)> = vec![("", data)];
    for name in ["colors", "caption", "styles"] {
        if let Some(Value::Object(o)) = data.get(name) {
            blocks.push((name, o));
        }
    }
    if let Some(Value::Object(st)) = data.get("styles")
        && let Some(Value::Object(c)) = st.get("caption")
    {
        blocks.push(("styles.caption", c));
    }
    for (block, obj) in blocks {
        let known = keys(block);
        for key in obj.keys() {
            if known.contains(&key.as_str()) {
                continue;
            }
            let wher = if block.is_empty() {
                key.clone()
            } else {
                format!("{block}.{key}")
            };
            let near = close_match(key, &known);
            input(
                format!(
                    "brand file {path}: unknown key {}{}",
                    serde_json::to_string(&wher).unwrap(),
                    near.map(|n| format!(" (did you mean \"{n}\"?)"))
                        .unwrap_or_default()
                ),
                Some(format!(
                    "the keys read{}: {}",
                    if block.is_empty() {
                        String::new()
                    } else {
                        format!(" in {block}")
                    },
                    known.join(", ")
                )),
            );
        }
    }
    if data.contains_key("loudness") {
        note(format!(
            "brand file {path}: \"loudness\" is read by no tool and was ignored (a target is loudness.py -I, export.py's preset, or a render project's \"loudness\")"
        ));
    }
}

fn depth(v: &Value) -> usize {
    match v {
        Value::Array(a) => 1 + a.iter().map(depth).max().unwrap_or(0),
        Value::Object(o) => 1 + o.values().map(depth).max().unwrap_or(0),
        _ => 0,
    }
}

/// load_brand(path): the brand document (the defaults when no path), with `_stated` (what the file
/// said) and `_path`.
pub fn load_brand(path: Option<&str>) -> Value {
    let mut brand = defaults();
    brand.insert("_stated".into(), json!({}));
    let Some(path) = path.filter(|p| !p.is_empty()) else {
        return Value::Object(brand);
    };
    if !Path::new(path).exists() {
        input(
            format!("brand file {}: {path}", crate::runner::absent_word(path)),
            None,
        );
    }
    crate::bounds::refuse_input_outside(path);
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) => {
            let text = e.to_string();
            let msg = text.split(" (os error").next().unwrap_or(&text).to_string();
            input(format!("brand file {path} cannot be read: {msg}"), None)
        }
    };
    let Ok(text) = String::from_utf8(bytes) else {
        not_ported("ffmpeg-skill", "a brand file that is not UTF-8")
    };
    let text = text.trim_start_matches('\u{feff}');
    let data: Value = match serde_json::from_str(text) {
        Ok(v) => v,
        Err(_) => not_ported("ffmpeg-skill", "a brand file that is not valid JSON"),
    };
    if depth(&data) > 64 {
        not_ported("ffmpeg-skill", "a brand file nested past 64 levels");
    }
    let Value::Object(data) = data else {
        input(
            format!(
                "brand file {path} must be a JSON object {{...}}, got {}",
                type_name(&data)
            ),
            None,
        )
    };
    let styles_caption = match data.get("styles") {
        Some(Value::Object(s)) => s.get("caption").cloned().unwrap_or(Value::Null),
        _ => Value::Null,
    };
    let defaults = defaults();
    let mut items: Vec<(String, Value)> =
        data.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    items.push(("styles.caption".into(), styles_caption));
    for (key, value) in &items {
        if value.is_null() {
            continue;
        }
        if (defaults.get(key).is_some_and(Value::is_object) || key == "styles.caption")
            && !value.is_object()
        {
            input(
                format!(
                    "brand file {path}: \"{key}\" must be an object {{...}}, got {}",
                    type_name(value)
                ),
                None,
            );
        }
        if ["logo", "font_file", "font"].contains(&key.as_str()) && !value.is_string() {
            input(
                format!(
                    "brand file {path}: \"{key}\" must be a string, got {}",
                    type_name(value)
                ),
                None,
            );
        }
    }
    check_brand_keys(&data, path);
    let base = crate::runner::realpath(path);
    let base = crate::runner::dirname(&base);
    for (k, v) in &data {
        if v.is_null() && brand.get(k).is_some_and(Value::is_object) {
            continue;
        }
        if let (Value::Object(new), Some(Value::Object(old))) = (v, brand.get_mut(k)) {
            for (kk, vv) in new {
                old.insert(kk.clone(), vv.clone());
            }
        } else {
            brand.insert(k.clone(), v.clone());
        }
    }
    for key in ["logo", "font_file"] {
        if let Some(Value::String(p)) = brand.get(key)
            && !p.is_empty()
            && !p.starts_with('/')
        {
            let joined = crate::py::path_str(&format!("{base}/{p}"));
            brand.insert(key.into(), json!(joined));
        }
    }
    brand.insert("_path".into(), json!(path));
    brand.insert("_stated".into(), Value::Object(data));
    Value::Object(brand)
}

/// color_hex(value): six hex digits, upper case.
pub fn color_hex(value: &Value) -> String {
    let raw = py_str(value);
    let v = raw.trim().trim_start_matches('#');
    let v = if v.len() >= 2 && v[..2].eq_ignore_ascii_case("0x") {
        &v[2..]
    } else {
        v
    };
    if v.len() != 6 || !v.chars().all(|c| c.is_ascii_hexdigit()) {
        die(format!(
            "colour must be six hex digits RRGGBB (e.g. FFD200 or #ffd200), got '{raw}'; colour names are not accepted here"
        ));
    }
    v.to_uppercase()
}

/// brand_caption_style(brand): `caption` updated with `styles.caption`, `colour` read as `color`.
pub fn brand_caption_style(brand: &Value) -> Map<String, Value> {
    let mut style = brand["caption"].as_object().cloned().unwrap_or_default();
    if let Some(extra) = brand["styles"]["caption"].as_object() {
        for (k, v) in extra {
            style.insert(k.clone(), v.clone());
        }
    }
    if style.contains_key("colour") && !style.contains_key("color") {
        let c = style.remove("colour").unwrap();
        style.insert("color".into(), c);
    }
    style.remove("colour");
    style
}

/// int(value) as Python computes it, or the traceback's last line when it raises.
pub fn py_int(v: &Value) -> i128 {
    match v {
        Value::Bool(b) => i128::from(*b),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                return i128::from(i);
            }
            if let Some(u) = n.as_u64() {
                return i128::from(u);
            }
            let f = n.as_f64().unwrap_or(0.0);
            if f.abs() >= 1e30 {
                not_ported("ffmpeg-skill", "a brand number past 1e30");
            }
            f.trunc() as i128
        }
        Value::String(s) => crate::state::parse_py_int(s).unwrap_or_else(|| {
            py_crash(&format!(
                "ValueError: invalid literal for int() with base 10: {}",
                crate::py::repr(s)
            ))
        }),
        other => py_crash(&format!(
            "TypeError: int() argument must be a string, a bytes-like object or a real number, not '{}'",
            type_name(other)
        )),
    }
}

/// float(value) as Python computes it, or the traceback's last line when it raises.
pub fn py_float_of(v: &Value) -> f64 {
    match v {
        Value::Bool(b) => f64::from(u8::from(*b)),
        Value::Number(n) => n.as_f64().unwrap_or(0.0),
        Value::String(s) => crate::state::parse_py_float(s).unwrap_or_else(|| {
            py_crash(&format!(
                "ValueError: could not convert string to float: {}",
                crate::py::repr(s)
            ))
        }),
        other => py_crash(&format!(
            "TypeError: float() argument must be a string or a real number, not '{}'",
            type_name(other)
        )),
    }
}
