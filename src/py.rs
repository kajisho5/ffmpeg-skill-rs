//! Text the way Python writes it: format(x, "g"), repr() of a string and of a float, and the
//! shell quoting ffmpeg-skill prints its commands with.

pub use crate::py_float;

/// format(x, "g"): six significant digits, trailing zeros dropped, exponent form below 1e-4 and
/// from 1e6 up (1e+06, 2.5e-05).
pub fn g(x: f64) -> String {
    if x.is_nan() {
        return "nan".into();
    }
    if x.is_infinite() {
        return if x > 0.0 { "inf".into() } else { "-inf".into() };
    }
    if x == 0.0 {
        return if x.is_sign_negative() {
            "-0".into()
        } else {
            "0".into()
        };
    }
    let s = format!("{x:.5e}");
    let (m, e) = s.split_once('e').unwrap();
    let exp: i32 = e.parse().unwrap();
    if (-4..6).contains(&exp) {
        let decimals = (5 - exp).max(0) as usize;
        let f = format!("{x:.decimals$}");
        strip_zeros(&f)
    } else {
        let m = strip_zeros(m);
        format!("{m}e{}{:02}", if exp < 0 { '-' } else { '+' }, exp.abs())
    }
}

fn strip_zeros(s: &str) -> String {
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        s.to_string()
    }
}

/// repr() of a str: single quotes unless the text holds one and no double quote.
pub fn repr(s: &str) -> String {
    let q = if s.contains('\'') && !s.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut out = String::new();
    out.push(q);
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c == q => {
                out.push('\\');
                out.push(c);
            }
            c if (c as u32) < 0x20 || (0x7f..0xa0).contains(&(c as u32)) => {
                out.push_str(&format!("\\x{:02x}", c as u32))
            }
            c => out.push(c),
        }
    }
    out.push(q);
    out
}

/// One argument as a POSIX shell word (runner.shell_quote).
pub fn shell_quote(s: &str) -> String {
    let safe = !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || "_@%+=:,./-".contains(c));
    if safe {
        s.to_string()
    } else {
        format!("'{}'", s.replace('\'', "'\\''"))
    }
}

/// " ".join(shell_quote(c) for c in cmd)
pub fn cmdline(cmd: &[String]) -> String {
    cmd.iter()
        .map(|c| shell_quote(c))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Python's round(x) to an integer: halves to even.
pub fn round_int(x: f64) -> i64 {
    x.round_ties_even() as i64
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn g_matches_python() {
        assert_eq!(g(30.0), "30");
        assert_eq!(g(59.94), "59.94");
        assert_eq!(g(1e7), "1e+07");
        assert_eq!(g(-1.0), "-1");
        assert_eq!(g(0.5), "0.5");
        assert_eq!(g(123456.0), "123456");
        assert_eq!(g(1234567.0), "1.23457e+06");
        assert_eq!(g(0.0001), "0.0001");
        assert_eq!(g(0.00001), "1e-05");
        assert_eq!(g(29.97002997002997), "29.97");
    }
    #[test]
    fn repr_matches_python() {
        assert_eq!(repr("a.mp4"), "'a.mp4'");
        assert_eq!(repr("it's"), "\"it's\"");
        assert_eq!(repr("a\nb"), "'a\\nb'");
    }
}

/// str() of a JSON value as Python prints it in an f-string: None, True, 30.0.
pub fn py_str(v: &serde_json::Value) -> String {
    use serde_json::Value;
    match v {
        Value::Null => "None".into(),
        Value::String(s) => s.clone(),
        Value::Number(n) => n
            .as_i64()
            .map(|i| i.to_string())
            .unwrap_or_else(|| py_float(n.as_f64().unwrap_or(0.0))),
        Value::Bool(b) => if *b { "True" } else { "False" }.into(),
        other => other.to_string(),
    }
}

/// The parts of a PurePosixPath: (whether it is absolute, its parts after the root), with empty
/// and "." parts dropped as pathlib drops them.
fn path_parts(p: &str) -> (String, Vec<&str>) {
    let root = if p.starts_with("//") && !p.starts_with("///") {
        "//"
    } else if p.starts_with('/') {
        "/"
    } else {
        ""
    };
    let parts = p
        .split('/')
        .filter(|s| !s.is_empty() && *s != ".")
        .collect();
    (root.to_string(), parts)
}

/// str(Path(p)): the path as pathlib normalises it ("." for an empty one).
pub fn path_str(p: &str) -> String {
    let (root, parts) = path_parts(p);
    let joined = parts.join("/");
    if root.is_empty() && joined.is_empty() {
        ".".into()
    } else {
        format!("{root}{joined}")
    }
}

/// Path(p).name
pub fn path_name(p: &str) -> String {
    path_parts(p)
        .1
        .last()
        .map(|s| s.to_string())
        .unwrap_or_default()
}

/// Path(p).suffix
pub fn path_suffix(p: &str) -> String {
    let name = path_name(p);
    match name.rfind('.') {
        Some(i) if i > 0 && i < name.len() - 1 => name[i..].to_string(),
        _ => String::new(),
    }
}

/// Path(p).stem
pub fn path_stem(p: &str) -> String {
    let name = path_name(p);
    match name.rfind('.') {
        Some(i) if i > 0 && i < name.len() - 1 => name[..i].to_string(),
        _ => name,
    }
}

/// str(Path(p).parent)
pub fn path_parent(p: &str) -> String {
    let (root, mut parts) = path_parts(p);
    parts.pop();
    let joined = parts.join("/");
    if root.is_empty() && joined.is_empty() {
        ".".into()
    } else {
        format!("{root}{joined}")
    }
}

/// os.path.join(a, b) for a relative b.
pub fn path_join(a: &str, b: &str) -> String {
    if b.starts_with('/') {
        return b.to_string();
    }
    if a.is_empty() || a.ends_with('/') {
        format!("{a}{b}")
    } else {
        format!("{a}/{b}")
    }
}

/// int(text) with Python's syntax (sign, underscores between digits, surrounding whitespace),
/// a value past i128 held at +-10^30; None where int() raises ValueError.
pub fn py_int_clamped(text: &str) -> Option<i128> {
    if let Some(v) = crate::state::parse_py_int(text) {
        return Some(v);
    }
    let t = text.trim();
    let (neg, body) = match t.strip_prefix('-') {
        Some(d) => (true, d),
        None => (false, t.strip_prefix('+').unwrap_or(t)),
    };
    let b = body.as_bytes();
    let valid = !b.is_empty()
        && b[0].is_ascii_digit()
        && b[b.len() - 1].is_ascii_digit()
        && b.iter().all(|c| c.is_ascii_digit() || *c == b'_')
        && !body.contains("__");
    valid.then(|| {
        if neg {
            -(10i128.pow(30))
        } else {
            10i128.pow(30)
        }
    })
}

/// escape_drawtext(): a value for a single-quoted drawtext option, the graph's specials escaped,
/// quotes and percent signs dropped.
pub fn escape_drawtext(text: &str) -> String {
    text.chars()
        .filter(|c| !((*c as u32) < 0x20 || *c as u32 == 0x7f))
        .filter(|c| *c != '\'' && *c != '%')
        .map(|c| match c {
            '\\' => "\\\\".to_string(),
            ':' | ',' | '[' | ']' | ';' => format!("\\{c}"),
            c => c.to_string(),
        })
        .collect()
}

/// hashlib.sha256(data).hexdigest()
pub fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let mut msg = data.to_vec();
    let bits = (data.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bits.to_be_bytes());
    for chunk in msg.chunks(64) {
        let mut w = [0u32; 64];
        for (i, word) in chunk.chunks(4).enumerate() {
            w[i] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let mut v = h;
        for i in 0..64 {
            let s1 = v[4].rotate_right(6) ^ v[4].rotate_right(11) ^ v[4].rotate_right(25);
            let ch = (v[4] & v[5]) ^ (!v[4] & v[6]);
            let t1 = v[7]
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = v[0].rotate_right(2) ^ v[0].rotate_right(13) ^ v[0].rotate_right(22);
            let maj = (v[0] & v[1]) ^ (v[0] & v[2]) ^ (v[1] & v[2]);
            let t2 = s0.wrapping_add(maj);
            v = [
                t1.wrapping_add(t2),
                v[0],
                v[1],
                v[2],
                v[3].wrapping_add(t1),
                v[4],
                v[5],
                v[6],
            ];
        }
        for (a, b) in h.iter_mut().zip(v) {
            *a = a.wrapping_add(b);
        }
    }
    h.iter().map(|x| format!("{x:08x}")).collect()
}

/// drawtext_clean(text): the text a drawtext textfile holds.
pub fn drawtext_clean(text: &str) -> String {
    let t = text.replace("\r\n", "\n").replace('\r', "\n");
    let t: String = t
        .chars()
        .map(|c| {
            if matches!(c, '\t' | '\x0b' | '\x0c') {
                ' '
            } else {
                c
            }
        })
        .filter(|c| {
            let u = *c as u32;
            !(u <= 0x08 || (0x0e..=0x1f).contains(&u) || u == 0x7f)
        })
        .collect();
    let stripped = t.trim_end_matches('\n');
    if stripped.is_empty() {
        t.clone()
    } else {
        stripped.to_string()
    }
}

/// wrap.text_width_em(text) for printable ASCII (DejaVu Sans's advances, LATIN_EM); None for any
/// other character (the per-script and emoji tables are not ported).
pub fn text_width_em_ascii(text: &str) -> Option<f64> {
    const LATIN_EM: [f64; 95] = [
        0.32, 0.41, 0.46, 0.84, 0.64, 0.96, 0.78, 0.28, 0.4, 0.4, 0.5, 0.84, 0.32, 0.37, 0.32,
        0.34, 0.64, 0.64, 0.64, 0.64, 0.64, 0.64, 0.64, 0.64, 0.64, 0.64, 0.34, 0.34, 0.84, 0.84,
        0.84, 0.54, 1.0, 0.69, 0.69, 0.7, 0.78, 0.64, 0.58, 0.78, 0.76, 0.3, 0.3, 0.66, 0.56, 0.87,
        0.75, 0.79, 0.61, 0.79, 0.7, 0.64, 0.62, 0.74, 0.69, 0.99, 0.69, 0.62, 0.69, 0.4, 0.34,
        0.4, 0.84, 0.5, 0.5, 0.62, 0.64, 0.55, 0.64, 0.62, 0.36, 0.64, 0.64, 0.28, 0.28, 0.58,
        0.28, 0.98, 0.64, 0.62, 0.64, 0.64, 0.42, 0.53, 0.4, 0.64, 0.6, 0.82, 0.6, 0.6, 0.53, 0.64,
        0.34, 0.64, 0.84,
    ];
    let mut total = 0.0;
    for c in text.chars() {
        let u = c as u32;
        if !(0x20..0x7f).contains(&u) {
            return None;
        }
        total += LATIN_EM[(u - 0x20) as usize];
    }
    Some(total)
}

/// divmod(x, y) of two floats as Python computes it: the remainder takes the divisor's sign.
pub fn py_divmod(x: f64, y: f64) -> (f64, f64) {
    let mut m = x % y;
    let mut div = (x - m) / y;
    if m != 0.0 && ((y < 0.0) != (m < 0.0)) {
        m += y;
        div -= 1.0;
    }
    let mut floordiv = div.floor();
    if div - floordiv > 0.5 {
        floordiv += 1.0;
    }
    (floordiv, m)
}

/// html.escape(s): & < > " ' as entities.
pub fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#x27;")
}

/// str(Path(p).with_suffix(suffix))
pub fn path_with_suffix(p: &str, suffix: &str) -> String {
    let name = path_name(p);
    let old = path_suffix(p);
    let new = format!("{}{suffix}", &name[..name.len() - old.len()]);
    path_with_name(p, &new)
}

/// str(Path(p).with_name(name))
pub fn path_with_name(p: &str, name: &str) -> String {
    let parent = path_parent(p);
    if parent == "." {
        name.to_string()
    } else if parent.ends_with('/') {
        format!("{parent}{name}")
    } else {
        format!("{parent}/{name}")
    }
}
