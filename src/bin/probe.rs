//! probe: a port of ffmpeg-skill's probe.py. One media file (or several) described as JSON: the
//! container, the picture, the sound, subtitles, chapters, tags and timecode, read with one
//! ffprobe call, plus the reads probe.py adds where they apply (an HDR10 stream's first frame, a
//! still's EXIF rotation, the packet ends of NUT, FLV and MPEG-TS). --field prints one value,
//! --compact one line per file. tests/compare.py checks it against probe.py.
//!
//! Not ported yet: --analyze and --keyframes-near (both refused as not ported).

use ffskill::{Failure, compact, did_you_mean, pretty, py_float, usage};
use serde_json::Value;

const USAGE: &str = "usage: probe [-h] [--compact] [--field FIELD] [--keyframe-window S] [--dry-run] [--json] inputs [inputs ...]";
const FLAGS: [&str; 13] = [
    "--compact",
    "--field",
    "--analyze",
    "--keyframes-near",
    "--keyframe-window",
    "--dry-run",
    "--json",
    "--json-brief",
    "--progress",
    "--fast",
    "--timeout",
    "--overwrite",
    "--plan",
];

struct Args {
    inputs: Vec<String>,
    compact: bool,
    field: Option<String>,
    keyframe_window: Option<String>,
    dry_run: bool,
    json: bool,
}

fn parse_args() -> Args {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let mut a = Args {
        inputs: vec![],
        compact: false,
        field: None,
        keyframe_window: None,
        dry_run: false,
        json: false,
    };
    let mut unknown: Vec<String> = vec![];
    let mut i = 0;
    while i < argv.len() {
        let s = argv[i].as_str();
        let mut value = |name: &str| -> String {
            i += 1;
            argv.get(i).cloned().unwrap_or_else(|| {
                usage(
                    "probe",
                    USAGE,
                    &format!("argument {name}: expected one argument"),
                )
            })
        };
        match s {
            "--compact" => a.compact = true,
            "--field" => a.field = Some(value(s)),
            "--keyframe-window" => a.keyframe_window = Some(value(s)),
            "--dry-run" => a.dry_run = true,
            "--json" | "--json-brief" => a.json = true,
            "--progress" | "--fast" | "--overwrite" => {}
            "--timeout" => {
                value(s);
            }
            "--analyze" | "--keyframes-near" | "--plan" => {
                usage("probe", USAGE, &format!("{s} is not ported to Rust yet"))
            }
            "-h" | "--help" => {
                println!("{USAGE}");
                std::process::exit(0)
            }
            _ if s.starts_with('-') && s.len() > 1 => {
                unknown.push(s.to_string());
                if argv.get(i + 1).is_some_and(|n| !n.starts_with('-')) && s.starts_with("--") {
                    i += 1;
                    unknown.push(argv[i].clone());
                }
            }
            _ => a.inputs.push(s.to_string()),
        }
        i += 1;
    }
    if !unknown.is_empty() {
        let mut msg = format!("unrecognized arguments: {}", unknown.join(" "));
        if let Some(k) = did_you_mean(&unknown[0], &FLAGS) {
            msg.push_str(&format!(
                "\n{} is not an option of this tool; did you mean {k}?",
                unknown[0]
            ));
        }
        usage("probe", USAGE, &msg);
    }
    if a.inputs.is_empty() {
        usage(
            "probe",
            USAGE,
            "the following arguments are required: inputs",
        );
    }
    a
}

/// probe.py's probe(): the shared probe, a pending input's stub published as "not measured".
fn probe(path: &str) -> Value {
    let mut r = ffskill::probe::probe(path, ffskill::probe::Role::Input);
    if r["dry_run"] == true {
        for key in [
            "duration",
            "size_bytes",
            "video",
            "audio",
            "subtitle_streams",
            "data_streams",
        ] {
            r[key] = Value::Null;
        }
    }
    r
}

fn compact_line(r: &Value) -> String {
    let file = r["file"].as_str().unwrap_or("");
    if r["dry_run"] == true {
        return format!("{file}: not measured (pending input)");
    }
    let s = |v: &Value| match v {
        Value::Null => "None".to_string(),
        Value::String(s) => s.clone(),
        Value::Number(n) => n
            .as_i64()
            .map(|i| i.to_string())
            .unwrap_or_else(|| py_float(n.as_f64().unwrap_or(0.0))),
        Value::Bool(b) => {
            if *b {
                "True".into()
            } else {
                "False".into()
            }
        }
        other => other.to_string(),
    };
    let mut line = match r["duration"].as_f64() {
        Some(d) => format!("{file}: {d:.3}s"),
        None => format!("{file}: ?s"),
    };
    let v = &r["video"];
    if v.is_object() {
        line += &format!(
            " | {}x{} @ {}fps {} {}",
            s(&v["width"]),
            s(&v["height"]),
            s(&v["fps"]),
            s(&v["codec"]),
            s(&v["pix_fmt"])
        );
        if v["variable_frame_rate_suspected"] == true {
            line += " (VFR?)";
        }
        if v["bt2020_or_hdr"] == true {
            line += &format!(" [{}]", s(&v["hdr_format"]));
        }
    } else {
        line += " | no video";
    }
    let au = &r["audio"];
    if au.is_object() {
        line += &format!(
            " | audio {} {}ch {}Hz",
            s(&au["codec"]),
            s(&au["channels"]),
            s(&au["sample_rate"])
        );
    } else {
        line += " | no audio";
    }
    line
}

fn main() {
    let a = parse_args();
    if let Some(w) = &a.keyframe_window {
        match ffskill::state::parse_py_float(w) {
            None => usage(
                "probe",
                USAGE,
                &format!("argument --keyframe-window: invalid float value: '{w}'"),
            ),
            // runner.finite_float(): a --json caller gets a failure document for it
            Some(v) if !v.is_finite() => {
                let msg = format!(
                    "--keyframe-window: {} is not a finite number",
                    ffskill::py::repr(w)
                );
                if a.json {
                    Failure {
                        kind: "input",
                        message: msg,
                        hint: None,
                        reason: None,
                        details: None,
                    }
                    .exit(true);
                }
                usage("probe", USAGE, &format!("argument {msg}"))
            }
            Some(_) => {}
        }
    }
    // apply_common(): an option typed with nothing in it is refused, then a number outside its range
    if a.field.as_deref().is_some_and(|f| f.trim().is_empty()) {
        Failure {
            kind: "input",
            message: "--field is empty; give it a value, or leave the option out".into(),
            hint: Some(
                "print only this top-level field (e.g. duration) or dotted path (video.fps)".into(),
            ),
            reason: None,
            details: None,
        }
        .exit(a.json);
    }
    if let Some(v) = a
        .keyframe_window
        .as_deref()
        .and_then(ffskill::state::parse_py_float)
        && v != 5.0
        && (v < 0.0 || v > 1e6)
    {
        Failure {
            kind: "input",
            message: format!(
                "--keyframe-window {} is outside what this option takes",
                ffskill::py::g(v)
            ),
            hint: Some(
                "--keyframes-near: seconds either side of each time to read (default 5)".into(),
            ),
            reason: None,
            details: None,
        }
        .exit(a.json);
    }
    if a.keyframe_window.is_some() {
        // read only with --keyframes-near, which is not ported: given alone it is refused, as probe.py does
        Failure { kind: "input",
                  message: "--keyframe-window was given, and it is only read with --keyframes-near: add --keyframes-near, or leave --keyframe-window out".into(),
                  hint: Some("add --keyframes-near, or leave --keyframe-window out".into()), reason: None, details: None }.exit(a.json);
    }
    {
        let mut s = ffskill::state::st();
        s.json = a.json;
        s.dry_run = a.dry_run;
    }
    let results: Vec<Value> = a.inputs.iter().map(|p| probe(p)).collect();
    if let Some(field) = &a.field {
        for r in &results {
            let mut cur = r;
            let null = Value::Null;
            for key in field.split('.') {
                cur = cur.as_object().and_then(|o| o.get(key)).unwrap_or(&null);
            }
            match cur {
                Value::String(s) if !a.json => println!("{s}"),
                Value::Null if !a.json => println!(),
                other => println!("{}", compact(other)),
            }
        }
        return;
    }
    if a.compact {
        for r in &results {
            println!("{}", compact_line(r));
        }
        return;
    }
    let doc = if results.len() == 1 {
        results[0].clone()
    } else {
        Value::Array(results)
    };
    println!("{}", pretty(&doc));
}
