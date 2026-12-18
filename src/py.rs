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
