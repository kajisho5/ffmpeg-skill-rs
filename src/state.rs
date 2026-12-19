//! What one run of a tool remembers between its steps (ffmpeg-skill's runner.STATE): the shared
//! flags, the commands it ran, what it wrote, and the collector (notes, warnings, fallbacks,
//! skipped) that every result and failure document carries. Plus die()/refuse(), which end a run
//! with the failure document, and info()/note()/warn().

use crate::pretty;
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};
use std::sync::{LazyLock, Mutex, MutexGuard};

#[derive(Clone, Debug, Default)]
pub struct FirstInput {
    pub path: String,
    pub audio_tracks: usize,
    pub hdr10_static: Value,
    pub bit_depth: Option<i64>,
}

#[derive(Debug)]
pub struct State {
    pub json: bool,
    pub json_brief: bool,
    pub dry_run: bool,
    pub progress: bool,
    pub fast: bool,
    pub overwrite: bool,
    /// seconds per ffmpeg run, 0 = none
    pub timeout: f64,
    pub codec: Option<String>,
    pub commands: Vec<String>,
    pub notes: Vec<String>,
    pub warnings: Vec<Value>,
    pub fallbacks: Vec<Value>,
    pub skipped: Vec<Value>,
    /// real paths this run wrote itself
    pub written: HashSet<String>,
    /// real path -> (size, mtime_ns) of a file that was at an output before the run
    pub preexisting: HashMap<String, (u64, i128)>,
    pub first_input: Option<FirstInput>,
    pub video_inputs: HashSet<String>,
    pub audio_inputs: HashSet<String>,
    /// real path -> what probe() read off it besides picture and sound (emit's source_carry)
    pub carry: HashMap<String, Value>,
    /// (real path, inode, size, mtime_ns) -> ffprobe's JSON for it
    pub probe_reads: HashMap<(String, u64, u64, i128), String>,
    pub duration_hint: Option<f64>,
    /// the start timecode a tool wrote (None: the source's own is expected)
    pub expected_timecode: Option<String>,
    pub ffmpeg_version: Option<((i64, i64), bool)>,
    pub encoders: Option<HashSet<String>>,
    pub filters: Option<HashSet<String>>,
    pub muxer_exts: Option<Option<HashSet<String>>>,
    /// output path -> it was written by a stream copy only
    pub stream_copy_outputs: HashSet<String>,
    pub encoded_media: bool,
    pub locks: Vec<String>,
    /// how a tool that changed the output's length moved its chapters (declare_time_map)
    pub time_mapped: Option<String>,
    /// (path, body) of a side file a command reads, written when that command runs
    pub pending_files: Vec<(String, String)>,
    /// the private directory those files go in, removed when the run ends
    pub text_tmpdir: Option<String>,
    /// folders this run made that are removed at exit if they are still empty (verify's new --out)
    pub rmdirs: Vec<String>,
    /// files a run made for itself (a temporary list), removed at its end
    pub temp_files: Vec<String>,
    /// the long spellings of each parser option that has several (typed_spellings)
    pub long_aliases: Vec<Vec<String>>,
    /// temp directories a tool made for itself (tempfile.TemporaryDirectory), removed at the end
    pub temp_dirs: Vec<String>,
    /// (start timecode, duration) of the first input probed that carries one (time_arg's hint)
    pub source_timecode: Option<(String, Option<f64>)>,
    /// what die() says when an hh:mm:ss:ff flag read past the end looks like a source timecode
    pub smpte_hint: Option<String>,
}

impl Default for State {
    fn default() -> Self {
        State {
            json: false,
            json_brief: false,
            dry_run: false,
            progress: false,
            fast: false,
            overwrite: false,
            timeout: env_timeout().0,
            codec: None,
            commands: vec![],
            notes: vec![],
            warnings: vec![],
            fallbacks: vec![],
            skipped: vec![],
            written: HashSet::new(),
            preexisting: HashMap::new(),
            first_input: None,
            video_inputs: HashSet::new(),
            audio_inputs: HashSet::new(),
            carry: HashMap::new(),
            probe_reads: HashMap::new(),
            duration_hint: None,
            expected_timecode: None,
            ffmpeg_version: None,
            encoders: None,
            filters: None,
            muxer_exts: None,
            stream_copy_outputs: HashSet::new(),
            encoded_media: false,
            locks: vec![],
            time_mapped: None,
            pending_files: vec![],
            text_tmpdir: None,
            rmdirs: vec![],
            temp_files: vec![],
            long_aliases: vec![],
            temp_dirs: vec![],
            source_timecode: None,
            smpte_hint: None,
        }
    }
}

pub const DEFAULT_TIMEOUT: f64 = 1800.0;
pub const MAX_TIMEOUT: f64 = 500000.0;
pub const PROBE_TIMEOUT: f64 = 120.0;

/// (the limit FFMPEG_SKILL_TIMEOUT sets, why its value was not taken as written)
pub fn env_timeout() -> (f64, Option<String>) {
    let Ok(raw) = std::env::var("FFMPEG_SKILL_TIMEOUT") else {
        return (DEFAULT_TIMEOUT, None);
    };
    if raw.trim().is_empty() {
        return (DEFAULT_TIMEOUT, None);
    }
    let r = crate::py::repr(&raw);
    match parse_py_float(&raw) {
        Some(v) if !v.is_nan() => {
            if v < 0.0 {
                (
                    0.0,
                    Some(format!(
                        "FFMPEG_SKILL_TIMEOUT={r} is negative; read as 0, which means no time limit"
                    )),
                )
            } else if v > MAX_TIMEOUT {
                (
                    0.0,
                    Some(format!(
                        "FFMPEG_SKILL_TIMEOUT={r} is longer than a run can wait for here ({MAX_TIMEOUT:.0} s); read as 0, which means no time limit"
                    )),
                )
            } else {
                (v, None)
            }
        }
        _ => (
            DEFAULT_TIMEOUT,
            Some(format!(
                "FFMPEG_SKILL_TIMEOUT={r} is not a number of seconds; using the default {} s",
                crate::py::g(DEFAULT_TIMEOUT)
            )),
        ),
    }
}

/// float(text) as Python reads it: surrounding whitespace, underscores between digits, inf/nan.
pub fn parse_py_float(text: &str) -> Option<f64> {
    let t = text.trim();
    if t.is_empty() {
        return None;
    }
    let lower = t.to_lowercase();
    let unsigned = lower.trim_start_matches(['+', '-']);
    if matches!(unsigned, "inf" | "infinity" | "nan") {
        let neg = lower.starts_with('-');
        return Some(match unsigned {
            "nan" => f64::NAN,
            _ if neg => f64::NEG_INFINITY,
            _ => f64::INFINITY,
        });
    }
    // underscores only between digits
    let b = t.as_bytes();
    for (i, c) in b.iter().enumerate() {
        if *c == b'_'
            && !(i > 0 && b[i - 1].is_ascii_digit() && b.get(i + 1).is_some_and(u8::is_ascii_digit))
        {
            return None;
        }
    }
    let clean = t.replace('_', "");
    if clean
        .chars()
        .any(|c| !(c.is_ascii_digit() || "+-.eE".contains(c)))
    {
        return None;
    }
    clean.parse::<f64>().ok()
}

/// int(text) as Python reads it (whitespace, a sign, underscores between digits).
pub fn parse_py_int(text: &str) -> Option<i128> {
    let t = text.trim();
    let b = t.as_bytes();
    for (i, c) in b.iter().enumerate() {
        if *c == b'_'
            && !(i > 0 && b[i - 1].is_ascii_digit() && b.get(i + 1).is_some_and(u8::is_ascii_digit))
        {
            return None;
        }
    }
    let clean = t.replace('_', "");
    let digits = clean.trim_start_matches(['+', '-']);
    if digits.is_empty()
        || !digits.chars().all(|c| c.is_ascii_digit())
        || clean.len() - digits.len() > 1
    {
        return None;
    }
    clean.parse::<i128>().ok()
}

static STATE: LazyLock<Mutex<State>> = LazyLock::new(|| Mutex::new(State::default()));

/// The run's state. Never hold it across a call that may end the run (die() takes it too).
pub fn st() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// error.code for each kind (runner.ERROR_CODE).
pub fn error_code(kind: &str) -> &'static str {
    match kind {
        "input" => "INPUT_INVALID",
        "missing_tool" => "DEPENDENCY_MISSING",
        "ffmpeg" => "FFMPEG_EXECUTION_FAILED",
        "output" => "OUTPUT_INVALID",
        "timeout" => "TIMEOUT",
        "verification" => "VERIFICATION_FAILED",
        "interrupted" => "INTERRUPTED",
        _ => "INTERNAL_ERROR",
    }
}

/// What a die() adds besides its message: the hint, error.reason and error.details, keys at the
/// top of the document (`extra`), and the exit code.
#[derive(Default)]
pub struct DieOpts {
    pub hint: Option<String>,
    pub reason: Option<String>,
    pub details: Option<Value>,
    pub extra: Vec<(String, Value)>,
    pub code: Option<i32>,
}

/// The collector into a document: notes (once each), then diagnostics when one list has entries.
pub fn merge_collector(doc: &mut Map<String, Value>) {
    let s = st();
    let mut notes: Vec<Value> = doc
        .get("notes")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    for n in &s.notes {
        if !notes.iter().any(|x| x == n) {
            notes.push(json!(n));
        }
    }
    if !notes.is_empty() {
        doc.insert("notes".into(), Value::Array(notes));
    }
    let mut diag = Map::new();
    for (k, v) in [
        ("warnings", &s.warnings),
        ("fallbacks", &s.fallbacks),
        ("skipped", &s.skipped),
    ] {
        if !v.is_empty() {
            diag.insert(k.into(), Value::Array(v.clone()));
        }
    }
    if !diag.is_empty() {
        doc.insert("diagnostics".into(), Value::Object(diag));
    }
}

/// End the run (emit.die): "error: ..." and "hint: ..." on stderr, under --json the failure
/// document on stdout, exit code 1 unless `opts.code` says otherwise.
pub fn die_with(kind: &str, msg: impl Into<String>, mut opts: DieOpts) -> ! {
    if opts.hint.is_none() && kind == "input" {
        // an hh:mm:ss:ff flag read past a timecoded source's end (#411)
        opts.hint = st().smpte_hint.clone();
    }
    let msg = typed_spellings(&msg.into());
    opts.hint = opts.hint.map(|h| typed_spellings(&h));
    let code = opts.code.unwrap_or(1);
    eprintln!("error: {msg}");
    if let Some(h) = &opts.hint {
        eprintln!("hint: {h}");
    }
    let (as_json, commands) = {
        let s = st();
        (s.json, s.commands.clone())
    };
    if as_json {
        let mut error = Map::new();
        error.insert("kind".into(), json!(kind));
        error.insert("message".into(), json!(msg));
        error.insert("code".into(), json!(error_code(kind)));
        error.insert("retryable".into(), json!(false));
        if let Some(h) = opts.hint {
            error.insert("hint".into(), json!(h));
        }
        if let Some(r) = opts.reason {
            error.insert("reason".into(), json!(r));
        }
        if let Some(d) = opts.details {
            error.insert("details".into(), d);
        }
        let mut doc = Map::new();
        doc.insert("status".into(), json!("failed"));
        doc.insert("exit_code".into(), json!(code));
        doc.insert("error".into(), Value::Object(error));
        doc.insert("commands".into(), json!(commands));
        for (k, v) in opts.extra {
            doc.insert(k, v);
        }
        for key in ["verified", "lossless"] {
            if doc.contains_key(key) {
                doc.insert(key.into(), json!(false));
            }
        }
        merge_collector(&mut doc);
        println!("{}", pretty(&Value::Object(doc)));
    }
    remove_temp_dirs();
    crate::runner::release_locks();
    std::process::exit(code)
}

pub fn die(msg: impl Into<String>) -> ! {
    die_with("input", msg, DieOpts::default())
}

pub fn die_hint(msg: impl Into<String>, hint: impl Into<String>) -> ! {
    die_with(
        "input",
        msg,
        DieOpts {
            hint: Some(hint.into()),
            ..Default::default()
        },
    )
}

/// emit.refuse: die() with error.reason and error.details.
pub fn refuse(
    kind: &str,
    reason: &str,
    msg: impl Into<String>,
    hint: Option<String>,
    details: Value,
) -> ! {
    die_with(
        kind,
        msg,
        DieOpts {
            hint,
            reason: Some(reason.into()),
            details: Some(details),
            ..Default::default()
        },
    )
}

/// A plain notes line, also on stderr.
pub fn note(msg: impl Into<String>) {
    let msg = msg.into();
    let mut s = st();
    if !s.notes.contains(&msg) {
        s.notes.push(msg.clone());
    }
    eprintln!("{msg}");
}

fn record(bucket: &str, msg: &str, code: &str, data: Vec<(&str, Value)>, prefix: &str) -> Value {
    let mut entry = Map::new();
    entry.insert("code".into(), json!(code));
    entry.insert("message".into(), json!(msg));
    for (k, v) in data {
        entry.insert(k.into(), v);
    }
    let entry = Value::Object(entry);
    {
        let mut s = st();
        let list = match bucket {
            "warnings" => &mut s.warnings,
            "fallbacks" => &mut s.fallbacks,
            _ => &mut s.skipped,
        };
        if !list.contains(&entry) {
            list.push(entry.clone());
        }
    }
    eprintln!("{prefix}{msg}");
    entry
}

pub fn warn(msg: &str, code: &str, data: Vec<(&str, Value)>) -> Value {
    record("warnings", msg, code, data, "warning: ")
}

pub fn record_fallback(msg: &str, code: &str, data: Vec<(&str, Value)>) -> Value {
    record("fallbacks", msg, code, data, "")
}

/// A step that was asked for, or would normally run, did not (`diagnostics.skipped`).
pub fn record_skip(msg: &str, code: &str, data: Vec<(&str, Value)>) -> Value {
    record("skipped", msg, code, data, "")
}

/// A line on stderr; under --dry-run a "wrote ..." line says what would be written.
pub fn info(msg: &str) {
    let dry = st().dry_run;
    if let Some(rest) = msg.strip_prefix("wrote ")
        && dry
    {
        eprintln!("[dry-run] would write {rest}");
    } else {
        eprintln!("{msg}");
    }
}

/// Remove the run's private temp directory (Python removes it at exit).
pub fn remove_temp_dirs() {
    let dir = st().text_tmpdir.take();
    if let Some(d) = dir {
        let _ = std::fs::remove_dir_all(d);
    }
    let dirs = std::mem::take(&mut st().temp_dirs);
    for d in dirs {
        let _ = std::fs::remove_dir_all(d);
    }
    let files = std::mem::take(&mut st().temp_files);
    for f in files {
        let _ = std::fs::remove_file(f);
    }
    let made = std::mem::take(&mut st().rmdirs);
    for d in made {
        let _ = std::fs::remove_dir(d);
    }
}

/// A behaviour this port does not have yet: refused (exit 2), never ignored.
pub fn not_ported(tool: &str, what: &str) -> ! {
    remove_temp_dirs();
    eprintln!("usage: {tool} [options] input");
    eprintln!("{tool}: error: {what} is not ported to Rust yet");
    std::process::exit(2)
}

fn is_word_or_dash(c: Option<char>) -> bool {
    c.is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '-')
}

/// emit.typed_spellings(): an option with several long spellings is named, in a message, the way
/// the caller typed it (every other spelling of it, as a whole word, replaced by the typed one).
pub fn typed_spellings(text: &str) -> String {
    let aliases = st().long_aliases.clone();
    let argv: Vec<String> = std::env::args()
        .skip(1)
        .map(|x| x.split('=').next().unwrap_or("").to_string())
        .collect();
    let mut text = text.to_string();
    for longs in aliases {
        let Some(typed) = longs.iter().find(|o| argv.contains(o)) else {
            continue;
        };
        let others: Vec<&String> = longs.iter().filter(|o| *o != typed).collect();
        let mut out = String::new();
        let mut i = 0;
        let mut prev: Option<char> = None;
        while i < text.len() {
            let rest = &text[i..];
            let hit = if is_word_or_dash(prev) {
                None
            } else {
                others.iter().find(|o| {
                    rest.starts_with(o.as_str()) && !is_word_or_dash(rest[o.len()..].chars().next())
                })
            };
            match hit {
                Some(o) => {
                    out.push_str(typed);
                    i += o.len();
                    prev = o.chars().last();
                }
                None => {
                    let c = rest.chars().next().unwrap();
                    out.push(c);
                    i += c.len_utf8();
                    prev = Some(c);
                }
            }
        }
        text = out;
    }
    text
}

/// An uncaught Python exception in the reference (a quirk the port keeps): the traceback's last
/// line on stderr, no document, exit 1.
pub fn py_crash(exception: &str) -> ! {
    eprintln!("Traceback (most recent call last):");
    eprintln!("{exception}");
    remove_temp_dirs();
    crate::runner::release_locks();
    std::process::exit(1)
}
