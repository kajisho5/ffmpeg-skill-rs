//! What the ported tools share: the error document and its exit, usage errors, running a
//! child process, and JSON written the way Python's json module writes it. The modules hold the
//! shared core of the writing tools: the run's state and failure document (`state`), the command
//! line (`args`), probe (`probe`), running ffmpeg (`runner`), the encoder decisions (`decision`)
//! and the result document (`emit`).

use serde_json::{Map, Value};
use std::process::{Command, exit};

pub mod alpha;
pub mod analysis;
pub mod args;
pub mod audition;
pub mod bands;
pub mod batch;
pub mod beats;
pub mod bounds;
pub mod brand;
pub mod cache;
pub mod captions;
pub mod changecheck;
pub mod chars;
pub mod color;
pub mod contentcheck;
pub mod cuetimes;
pub mod cutting;
pub mod decision;
pub mod emit;
pub mod emoji;
pub mod eq;
pub mod fitting;
pub mod fonts;
pub mod heard;
pub mod helps;
pub mod layers;
pub mod levels;
pub mod listen;
pub mod lock;
pub mod longfilter;
pub mod mixing;
pub mod os;
pub mod planrun;
pub mod platforms;
pub mod probe;
pub mod project;
pub mod projectdiff;
pub mod py;
pub mod pyjson;
pub mod runner;
pub mod see;
pub mod signals;
pub mod smart;
pub mod stage;
pub mod stagecache;
pub mod state;
pub mod teach;
pub mod text;
pub mod text_tables;
pub mod timeline;
pub mod tools;
pub mod usage;
pub mod words;
pub mod xcorr;

/// A refusal or failure, as ffmpeg-skill's die()/refuse() report it: "error: ..." and "hint: ..."
/// on stderr, and under --json the failed document on stdout. Exit code 1.
pub struct Failure<'a> {
    pub kind: &'a str,
    pub message: String,
    pub hint: Option<String>,
    pub reason: Option<&'a str>,
    pub details: Option<Map<String, Value>>,
}

impl Failure<'_> {
    pub fn exit(self, as_json: bool) -> ! {
        state::st().json = as_json;
        state::die_with(
            self.kind,
            self.message,
            state::DieOpts {
                hint: self.hint,
                reason: self.reason.map(str::to_string),
                details: self.details.map(Value::Object),
                ..Default::default()
            },
        )
    }
}

pub fn fail(kind: &str, message: impl Into<String>) -> Failure<'_> {
    Failure {
        kind,
        message: message.into(),
        hint: None,
        reason: None,
        details: None,
    }
}

/// A call probe's parser cannot read: exit 2, the usage and the message on stderr, and under
/// --json the failure document.
pub fn usage(tool: &str, usage_line: &str, msg: &str) -> ! {
    let argv = args::argv();
    // a corrected line is offered when it names only options of this tool, each with its value
    let parses = |words: &[String]| {
        words
            .iter()
            .filter(|w| w.starts_with("--"))
            .all(|w| helps::options(tool).contains(&w.split('=').next().unwrap_or("")))
    };
    let taught = if msg.ends_with("is not ported to Rust yet") {
        String::new()
    } else {
        teach::teach(tool, &argv, msg, &parses)
    };
    if !msg.ends_with("is not ported to Rust yet") {
        let hint = Some(taught.trim().to_string()).filter(|h| !h.is_empty());
        state::usage_document(msg, hint);
    }
    eprintln!("{usage_line}");
    eprintln!("{tool}: error: {msg}{taught}");
    exit(2)
}

/// Run a child to the end: (succeeded, stdout, stderr), both decoded as UTF-8 with replacement.
pub fn run(cmd: &[&str]) -> (bool, String, String) {
    match Command::new(cmd[0]).args(&cmd[1..]).output() {
        Ok(out) => (
            out.status.success(),
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        ),
        Err(e) => fail("missing_tool", format!("{}: {e}", cmd[0])).exit(false),
    }
}

/// A float as Python's str() writes it: 30.0 not 30, 29.97, 1e-07.
pub fn py_float(f: f64) -> String {
    if f.is_nan() {
        return "nan".into();
    }
    if f.is_infinite() {
        return if f > 0.0 { "inf".into() } else { "-inf".into() };
    }
    let a = f.abs();
    if a != 0.0 && !(1e-4..1e16).contains(&a) {
        // Python switches to exponent form here: 1e-05, 1e+16
        let s = format!("{f:e}");
        let (m, e) = s.split_once('e').unwrap();
        let e: i32 = e.parse().unwrap();
        return format!("{m}e{}{:02}", if e < 0 { '-' } else { '+' }, e.abs());
    }
    let s = format!("{f}");
    if s.contains('.') { s } else { format!("{s}.0") }
}

/// Round as Python's round(x, n): correctly rounded from the binary value.
pub fn round_to(x: f64, n: usize) -> f64 {
    format!("{x:.n$}").parse().unwrap_or(x)
}

fn write(v: &Value, out: &mut String, indent: Option<usize>, level: usize) {
    let nl = |out: &mut String, level: usize| {
        if let Some(i) = indent {
            out.push('\n');
            out.push_str(&" ".repeat(i * level));
        }
    };
    let sep = if indent.is_some() { "," } else { ", " };
    match v {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Number(n) => match (n.as_i64(), n.as_u64(), n.as_f64()) {
            (Some(i), _, _) => out.push_str(&i.to_string()),
            (_, Some(u), _) => out.push_str(&u.to_string()),
            (_, _, Some(f)) => out.push_str(&py_float(f)),
            _ => out.push_str("null"),
        },
        Value::String(s) => out.push_str(&serde_json::to_string(s).unwrap()),
        Value::Array(a) if a.is_empty() => out.push_str("[]"),
        Value::Object(o) if o.is_empty() => out.push_str("{}"),
        Value::Array(a) => {
            out.push('[');
            for (i, x) in a.iter().enumerate() {
                if i > 0 {
                    out.push_str(sep);
                }
                nl(out, level + 1);
                write(x, out, indent, level + 1);
            }
            nl(out, level);
            out.push(']');
        }
        Value::Object(o) => {
            out.push('{');
            for (i, (k, x)) in o.iter().enumerate() {
                if i > 0 {
                    out.push_str(sep);
                }
                nl(out, level + 1);
                out.push_str(&serde_json::to_string(k).unwrap());
                out.push_str(": ");
                write(x, out, indent, level + 1);
            }
            nl(out, level);
            out.push('}');
        }
    }
}

/// json.dumps(v, indent=2, ensure_ascii=False): ffmpeg-skill's print_json().
pub fn pretty(v: &Value) -> String {
    indented(v, 2)
}

/// json.dumps(v, indent=N, ensure_ascii=False)
pub fn indented(v: &Value, indent: usize) -> String {
    let mut s = String::new();
    write(v, &mut s, Some(indent), 0);
    s
}

/// json.dumps(v, ensure_ascii=False): one line, ", " and ": " between items.
pub fn compact(v: &Value) -> String {
    let mut s = String::new();
    write(v, &mut s, None, 0);
    s
}

/// Bytes as text: for a page, a report, an MCP answer.
pub fn base64(bytes: &[u8]) -> String {
    const SIGNS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = c
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, b)| n | (*b as u32) << (16 - 8 * i));
        for i in 0..4 {
            let sign = SIGNS[(n >> (18 - 6 * i)) as usize & 63] as char;
            out.push(if i <= c.len() { sign } else { '=' });
        }
    }
    out
}
