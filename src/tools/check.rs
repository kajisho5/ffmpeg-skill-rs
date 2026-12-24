//! check: a port of ffmpeg-skill's check.py. The delivery rows (duration, aspect, resolution,
//! fps, vfr, video codec, pixel format, colour, file size, audio, sample rate, loudness and true
//! peak, a silent track, podcast channels and chapters, subtitles) against one platform's spec from
//! the shared table, judgement rows WARN without a named --platform, upload limits as guidance,
//! --content (contentcheck.rs), --compare with --expect-changed, --expect-audio-changed,
//! --expect-removed, --change-grid and --change-floor (changecheck.rs), --expect-identity, the PASS/WARN/FAIL table without --json and the result or failure document
//! with it. tests/compare.py runs both on the same inputs.
//!
//! --levels counts the luma and chroma outside a broadcaster's legal range (levels.rs).
//!
//! Not ported yet (refused, exit 2): --plan, and the environment variables listed in
//! runner::refuse_env.

use crate::analysis::{display_size, dry_run_input_pending, own_length, run_analysis};
use crate::args::{Opt, Ty, Val, apply_common, common_plain, opt, parse};
use crate::changecheck::{self, Asked};
use crate::contentcheck;
use crate::decision::truthy;
use crate::emit::emit_none;
use crate::levels::{component_depth, measure_signal_range};
use crate::probe::{Role, probe};
use crate::py::{g, py_str, repr};
use crate::runner::{file_identity, refuse_env, require_tool};
use crate::state::{DieOpts, die, die_with, parse_py_float, parse_py_int, st};
use serde_json::{Value, json};

const TOOL: &str = "check";
const SILENT_PEAK_DBFS: f64 = -50.0;
const TP_TOLERANCE_DB: f64 = 0.1;
const UPLOAD_LIMITS_AS_OF: &str = "2026-10-30";

const PLATFORM_CHOICES: [&str; 17] = [
    "broadcast",
    "custom",
    "facebook",
    "fb",
    "ig",
    "instagram",
    "linkedin",
    "podcast",
    "reels",
    "shorts",
    "tiktok",
    "twitter",
    "x",
    "youtube",
    "youtube-shorts",
    "yt",
    "yt-shorts",
];

#[derive(Clone)]
struct Spec {
    max_duration: Option<f64>,
    aspects: Option<Vec<String>>,
    min_height: i64,
    fps_max: Option<i64>,
    codecs: Option<Vec<&'static str>>,
    max_bytes: Option<i64>,
    lufs: Option<f64>,
    lufs_tol: f64,
    tp: f64,
    sdr_only: bool,
    preset: Option<&'static str>,
}

const GIB: i64 = 1024 * 1024 * 1024;

/// One platform's row of the table: max_duration, aspects, min_height, fps_max, codecs,
/// max_bytes, lufs, lufs_tol, sdr_only, the export preset.
type Row = (
    Option<f64>,
    Option<Vec<String>>,
    i64,
    Option<i64>,
    Option<Vec<&'static str>>,
    Option<i64>,
    Option<f64>,
    f64,
    bool,
    Option<&'static str>,
);

fn spec_of(name: &str) -> Spec {
    let s = |v: &[&str]| Some(v.iter().map(|x| x.to_string()).collect::<Vec<_>>());
    let (md, asp, mh, fm, co, mb, lufs, tol, sdr, preset): Row = match name {
        "tiktok" => (
            Some(600.0),
            s(&["9:16", "1:1"]),
            1080,
            Some(60),
            Some(vec!["h264", "hevc"]),
            Some(4 * GIB),
            Some(-14.0),
            2.0,
            true,
            Some("tiktok"),
        ),
        "reels" => (
            Some(90.0),
            s(&["9:16", "4:5", "1:1"]),
            1080,
            Some(60),
            Some(vec!["h264", "hevc"]),
            Some(4 * GIB),
            Some(-14.0),
            2.0,
            true,
            Some("reels"),
        ),
        "shorts" => (
            Some(180.0),
            s(&["9:16", "1:1"]),
            1080,
            Some(60),
            Some(vec!["h264", "hevc"]),
            Some(256 * GIB),
            Some(-14.0),
            2.0,
            false,
            Some("shorts"),
        ),
        "youtube" => (
            Some(43200.0),
            s(&["16:9", "9:16", "1:1", "4:3"]),
            720,
            Some(60),
            Some(vec!["h264", "hevc", "prores", "av1", "vp9"]),
            Some(256 * GIB),
            Some(-14.0),
            2.0,
            false,
            Some("youtube"),
        ),
        "x" => (
            Some(140.0),
            s(&["16:9", "1:1", "9:16"]),
            720,
            Some(60),
            Some(vec!["h264"]),
            Some(512 * 1024 * 1024),
            Some(-14.0),
            3.0,
            true,
            Some("x"),
        ),
        "linkedin" => (
            Some(600.0),
            s(&["16:9", "1:1", "9:16", "4:5"]),
            720,
            Some(60),
            Some(vec!["h264"]),
            Some(5 * GIB),
            Some(-14.0),
            3.0,
            true,
            Some("linkedin"),
        ),
        "facebook" => (
            Some(14400.0),
            s(&["16:9", "1:1", "9:16", "4:5"]),
            720,
            Some(60),
            Some(vec!["h264", "hevc"]),
            Some(4 * GIB),
            Some(-14.0),
            3.0,
            true,
            Some("facebook"),
        ),
        "podcast" => (
            None,
            None,
            0,
            None,
            None,
            None,
            Some(-16.0),
            1.0,
            false,
            None,
        ),
        "broadcast" => (
            None,
            s(&["16:9"]),
            1080,
            Some(60),
            Some(vec!["prores", "dnxhd", "h264", "hevc", "mpeg2video"]),
            None,
            Some(-23.0),
            1.0,
            false,
            Some("prores"),
        ),
        _ => (None, None, 0, None, None, None, None, 2.0, false, None),
    };
    Spec {
        max_duration: md,
        aspects: asp,
        min_height: mh,
        fps_max: fm,
        codecs: co,
        max_bytes: mb,
        lufs,
        lufs_tol: tol,
        tp: -1.0,
        sdr_only: sdr,
        preset,
    }
}

fn resolve(name: &str) -> String {
    let key = name.trim().to_lowercase();
    match key.as_str() {
        "youtube-shorts" | "yt-shorts" => "shorts".into(),
        "yt" => "youtube".into(),
        "instagram" | "ig" => "reels".into(),
        "twitter" => "x".into(),
        "fb" => "facebook".into(),
        _ => key,
    }
}

fn upload_limit_note(platform: &str) -> String {
    format!(
        "the limit is this tool's table for {platform} as of {UPLOAD_LIMITS_AS_OF}; platforms change upload limits, so whoever uploads checks the current one"
    )
}

fn options() -> Vec<Opt> {
    let mut o = vec![
        Opt {
            choices: Some(PLATFORM_CHOICES.to_vec()),
            ..opt(&["--platform"], "platform", Ty::Str, "", Val::None)
        },
        opt(
            &["--max-duration"],
            "max_duration",
            Ty::Float,
            "the caller's own maximum length in seconds: over it FAILs when a --platform is named, WARNs with none (the platform table's limit is guidance, WARN)",
            Val::None,
        ),
        opt(
            &["--aspect"],
            "aspect",
            Ty::Str,
            "override allowed aspect (e.g. 9:16 or 16:9,1:1)",
            Val::None,
        ),
        opt(
            &["--lufs"],
            "lufs",
            Ty::Float,
            "override loudness target, in LUFS (-14 for most platforms)",
            Val::None,
        ),
        opt(
            &["--tp"],
            "tp",
            Ty::Float,
            "override true-peak ceiling, in dBTP (-1 for most platforms)",
            Val::None,
        ),
        opt(
            &["--max-mb"],
            "max_mb",
            Ty::Float,
            "the caller's own maximum file size in MB: over it FAILs (the platform table's limit is guidance, WARN)",
            Val::None,
        ),
        opt(
            &["--no-loudness"],
            "no_loudness",
            Ty::Flag,
            "",
            Val::Bool(false),
        ),
        opt(&["--content"], "content", Ty::Flag, "", Val::Bool(false)),
        Opt {
            choices: Some(vec!["bt709", "ebu-r103"]),
            ..opt(&["--levels"], "levels", Ty::Str, "", Val::None)
        },
        opt(
            &["--levels-window"],
            "levels_window",
            Ty::Float,
            "--levels: report the shares for every window of this many seconds too (default 10; 0 = the whole clip only)",
            Val::Float(10.0),
        ),
        opt(
            &["--levels-tolerance"],
            "levels_tolerance",
            Ty::Float,
            "--levels: the legal levels row FAILs when one frame has more than this percentage of its luma or of its chroma samples out of range (default %(default)g; 0 = any sample)",
            Val::Float(1.0),
        ),
        opt(&["--compare"], "compare", Ty::Str, "", Val::None),
        opt(
            &["--expect-changed"],
            "expect_changed",
            Ty::Append,
            "",
            Val::None,
        ),
        opt(
            &["--expect-audio-changed"],
            "expect_audio_changed",
            Ty::Append,
            "",
            Val::None,
        ),
        opt(
            &["--expect-removed"],
            "expect_removed",
            Ty::Append,
            "",
            Val::None,
        ),
        opt(
            &["--change-grid"],
            "change_grid",
            Ty::Int,
            "--expect-changed: the frame in N tiles across and N*9/16 down, 32, 64, 96 (default 32; 64 needs 1920 px across, 96 needs 2880): a finer grid finds a smaller change",
            Val::None,
        ),
        opt(
            &["--change-floor"],
            "change_floor",
            Ty::Int,
            "--expect-changed: a tile counts as changed when its largest channel difference is above N of 255 (default per --change-grid: 32: 24, 64: 32, 96: 48)",
            Val::None,
        ),
        opt(
            &["--expect-identity"],
            "expect_identity",
            Ty::Str,
            "",
            Val::None,
        ),
    ];
    o.extend(common_plain());
    o
}

fn gcd(a: i64, b: i64) -> i64 {
    if b == 0 { a.abs() } else { gcd(b, a % b) }
}

fn aspect_name(w: i64, h: i64) -> String {
    let d = gcd(w, h).max(1);
    let (n, m) = if h < 0 {
        (-w / d, -h / d)
    } else {
        (w / d, h / d)
    };
    let f = n as f64 / m as f64;
    for (name, tn, td) in [
        ("16:9", 16, 9),
        ("9:16", 9, 16),
        ("1:1", 1, 1),
        ("4:5", 4, 5),
        ("4:3", 4, 3),
        ("21:9", 7, 3),
    ] {
        if (f - tn as f64 / td as f64).abs() < 0.02 {
            return name.into();
        }
    }
    format!("{n}:{m}")
}

/// check.measure_loudness(): loudnorm's measurement of the first audio track, recorded.
fn measure_loudness(path: &str) -> Option<(f64, f64)> {
    if dry_run_input_pending(path) {
        return None;
    }
    let ffmpeg = require_tool("ffmpeg");
    let cmd: Vec<String> = [
        ffmpeg.as_str(),
        "-hide_banner",
        "-nostdin",
        "-i",
        path,
        "-map",
        "0:a:0",
        "-vn",
        "-af",
        "loudnorm=I=-14:TP=-1:LRA=11:print_format=json",
        "-f",
        "null",
        "-",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let out = run_analysis(cmd, false, true);
    let se = &out.stderr;
    // re.search(r"\{[^{}]*\"input_i\"[^{}]*\}", stderr, re.S)
    let mut found = None;
    for (i, _) in se.match_indices('{') {
        let rest = &se[i + 1..];
        let Some(end) = rest.find(['{', '}']) else {
            break;
        };
        if rest.as_bytes()[end] == b'}' && rest[..end].contains("\"input_i\"") {
            found = Some(&se[i..i + 1 + end + 1]);
            break;
        }
    }
    let d: Value = serde_json::from_str(found?).ok()?;
    let f = |k: &str| -> Option<f64> {
        match &d[k] {
            Value::String(s) => parse_py_float(s),
            Value::Number(n) => n.as_f64(),
            _ => None,
        }
    };
    let (lufs, tp, _lra) = (f("input_i")?, f("input_tp")?, f("input_lra")?);
    Some((lufs, tp))
}

fn measured_peak_dbfs(path: &str) -> Option<f64> {
    crate::analysis::measured_peak_dbfs(path, 0)
}

struct Rows {
    rows: Vec<Value>,
    named: bool,
    guidance: Vec<&'static str>,
    platform: String,
}

const JUDGEMENT: [&str; 8] = [
    "duration",
    "aspect",
    "loudness",
    "true peak",
    "fps",
    "resolution",
    "first frame",
    "flashes",
];

impl Rows {
    fn row(
        &mut self,
        name: &str,
        status: &str,
        value: Value,
        expect: &str,
        fix: &str,
        reason: &str,
    ) {
        let mut status = status.to_string();
        let mut reason = reason.to_string();
        if status == "FAIL" && !self.named && JUDGEMENT.contains(&name) {
            status = "WARN".into();
        }
        let guidance = self.guidance.contains(&name);
        if guidance && status != "PASS" {
            status = "WARN".into();
            reason = if reason.is_empty() {
                upload_limit_note(&self.platform)
            } else {
                format!("{reason}; {}", upload_limit_note(&self.platform))
            };
        }
        self.rows.push(json!({
            "check": name, "status": status, "value": value, "expected": expect, "fix": fix,
            "reason": if status != "PASS" { reason } else { String::new() },
            "kind": if JUDGEMENT.contains(&name) { "judgement" } else { "format" },
            "basis": if guidance { "guidance" } else { "requirement" },
        }));
    }
}

const YUV_PREFIXES: [&str; 12] = [
    "yuv", "yuvj", "nv", "p01", "p21", "p41", "y21", "uyvy", "yuyv", "ayuv", "vuya", "xv",
];

/// levels_row(): the share of luma and chroma outside the standard's legal range, in every picture.
fn levels_row(
    input: &str,
    v: &Value,
    (standard, window, tolerance): (&str, f64, f64),
    notes: &mut Vec<String>,
    row: &mut impl FnMut(&str, &str, Value, &str, &str, &str),
) -> Option<Value> {
    if !truthy(v) {
        return None;
    }
    let expect = format!(
        "every frame <= {}% of luma and of chroma samples outside {standard}",
        g(tolerance)
    );
    let pix = v["pix_fmt"].as_str().unwrap_or("");
    if !YUV_PREFIXES.iter().any(|p| pix.starts_with(p)) {
        row(
            "legal levels",
            "WARN",
            json!(format!(
                "not measured: {} is not a Y'CbCr picture",
                if pix.is_empty() { "unknown" } else { pix }
            )),
            &expect,
            "legal levels are measured on the Y'CbCr file a broadcaster receives: check the encoded delivery, not an RGB master",
            "an RGB or grey picture has no luma and chroma codes to count",
        );
        return None;
    }
    let depth = component_depth(pix);
    let Some(doc) = measure_signal_range(input, standard, window, depth) else {
        row(
            "legal levels",
            "WARN",
            json!("could not measure"),
            &expect,
            "re-run ffmpeg-skill check --levels, or ffmpeg-skill look the picture",
            "the decode failed or stopped part-way, so the signal range of the whole file is unknown",
        );
        return None;
    };
    let f = |v: &Value| v.as_f64().unwrap_or(0.0);
    let (share, worst) = (&doc["out_of_range_pct"], &doc["worst_frame"]);
    let over = f(&worst["y_pct"]) > tolerance || f(&worst["chroma_pct"]) > tolerance;
    let at = worst["time"].as_f64();
    let at = at.map_or(String::new(), |t| format!(" at {t:.2}s"));
    let span = |p: &str| format!("{}-{}", py_str(&doc["min"][p]), py_str(&doc["max"][p]));
    let value = format!(
        "luma {:.3}%, chroma {:.3}% out of range (worst frame{at}: luma {:.3}%, chroma {:.3}%); Y {}, U {}, V {}",
        f(&share["y"]),
        f(&share["chroma"]),
        f(&worst["y_pct"]),
        f(&worst["chroma_pct"]),
        span("y"),
        span("u"),
        span("v")
    );
    if v["color_range"] == "pc" || pix.starts_with("yuvj") {
        notes.push("--levels: the picture is tagged full range (0-255 codes by design), so it was counted against the limited-range limits a broadcast file uses; convert it to limited range before judging the row".into());
    }
    let fix = format!(
        "ffmpeg-skill color {input} --legalize {standard} (clamps after the 4:2:0 conversion and measures the result), or pull the highlights and shadows in with a soft clip in the grade and check again"
    );
    let (status, fix, why) = match over {
        true => (
            "FAIL",
            fix.as_str(),
            "a broadcaster's QC rejects or clips a picture whose levels leave the legal range",
        ),
        false => ("PASS", "", ""),
    };
    row("legal levels", status, json!(value), &expect, fix, why);
    Some(doc)
}

pub fn main() {
    refuse_env(TOOL);
    let opts = options();
    let mut a = parse(TOOL, &opts);
    apply_common(TOOL, &opts, &mut a);
    let input = a.input.clone();
    let named = a.str("platform").is_some();
    let platform = a
        .str("platform")
        .map(|p| resolve(&p))
        .filter(|p| !p.is_empty())
        .unwrap_or("youtube".into());
    let mut spec = spec_of(&platform);
    let max_duration_arg = a.float("max_duration");
    let max_mb_arg = a.float("max_mb");
    if let Some(m) = max_duration_arg {
        spec.max_duration = Some(m);
    }
    if let Some(asp) = a.str("aspect").filter(|s| !s.is_empty()) {
        spec.aspects = Some(asp.split(',').map(|x| x.trim().to_string()).collect());
    }
    if let Some(l) = a.float("lufs") {
        spec.lufs = Some(l);
    }
    let tp_arg = a.float("tp");
    if let Some(t) = tp_arg {
        spec.tp = t;
    }
    if let Some(m) = max_mb_arg {
        spec.max_bytes = Some((m * 1024.0 * 1024.0) as i64);
    }
    let levels_window = a.float("levels_window").unwrap_or(10.0);
    let levels_tolerance = a.float("levels_tolerance").unwrap_or(1.0);
    if levels_window < 0.0 {
        die(format!(
            "--levels-window {}: a window is 0 (the whole clip only) or a number of seconds",
            g(levels_window)
        ));
    }
    if !(0.0..=100.0).contains(&levels_tolerance) {
        die(format!(
            "--levels-tolerance {} is outside 0..100 (percent of a frame's samples)",
            g(levels_tolerance)
        ));
    }
    let ask = Asked::read(
        a.str("compare"),
        &a.list("expect_changed"),
        &a.list("expect_audio_changed"),
        &a.list("expect_removed"),
        a.int("change_grid"),
        a.int("change_floor"),
    );
    let mut expected_identity: Option<(i128, i128)> = None;
    if let Some(e) = a.str("expect_identity") {
        let parts: Vec<&str> = e.split(':').collect();
        let parsed = (parts.len() == 2)
            .then(|| Some((parse_py_int(parts[0])?, parse_py_int(parts[1])?)))
            .flatten();
        match parsed {
            Some(p) => expected_identity = Some(p),
            None => die(format!(
                "--expect-identity takes SIZE:MTIME_NS from a tool's output_identity, got {}",
                repr(&e)
            )),
        }
    }

    let identity_before = if dry_run_input_pending(&input) {
        None
    } else {
        file_identity(&input)
    };
    if identity_before.is_none() && st().dry_run && !std::path::Path::new(&input).exists() {
        emit_none(vec![
            ("platform".into(), json!(platform)),
            ("checks".into(), json!([])),
            ("failed".into(), json!(0)),
            ("warnings".into(), json!(0)),
            ("ok".into(), json!(false)),
            (
                "notes".into(),
                json!([format!(
                    "[dry-run] {input} does not exist yet, so nothing was checked"
                )]),
            ),
        ]);
        return;
    }
    let meta = probe(&input, Role::Input);
    crate::probe::advise_if_interlaced(&input, &meta);
    let v = if truthy(&meta["video"]) {
        meta["video"].clone()
    } else {
        json!({})
    };
    let au = if truthy(&meta["audio"]) {
        meta["audio"].clone()
    } else {
        json!({})
    };
    let has_v = truthy(&v);
    let has_a = truthy(&au);
    let truthy_f = |x: Option<f64>| x.filter(|y| *y != 0.0);
    let mut guidance = vec![];
    if max_duration_arg.is_none() && truthy_f(spec.max_duration).is_some() {
        guidance.push("duration");
    }
    if max_mb_arg.is_none() && spec.max_bytes.is_some_and(|b| b != 0) {
        guidance.push("file size");
    }
    let mut r = Rows {
        rows: vec![],
        named,
        guidance,
        platform: platform.clone(),
    };

    let dur_read = meta["duration"].as_f64();
    let dur = dur_read.unwrap_or(0.0);
    let max_dur = truthy_f(spec.max_duration);
    if dur_read.is_none() {
        r.row(
            "duration",
            if max_dur.is_some() { "FAIL" } else { "WARN" },
            json!("could not measure"),
            &max_dur.map(|m| format!("<= {}s", g(m))).unwrap_or("any".into()),
            "remux the file (ffmpeg-skill export --preset copy) so the container states its length, then check again",
            "the file does not state its length, so whether it is within the limit is unknown",
        );
    } else if let Some(m) = max_dur {
        r.row(
            "duration",
            if dur <= m { "PASS" } else { "FAIL" },
            json!(format!("{dur:.2}s")),
            &format!("<= {}s", g(m)),
            "choose what to keep with ffmpeg-skill cut, or explicitly retime with ffmpeg-skill fit --duration N --method speed",
            "",
        );
    } else {
        r.row(
            "duration",
            "PASS",
            json!(format!("{dur:.2}s")),
            "any",
            "",
            "",
        );
    }

    if has_v {
        let (mut w, mut h) = (
            v["width"].as_i64().unwrap_or(0),
            v["height"].as_i64().unwrap_or(0),
        );
        if v["rotation"]
            .as_f64()
            .is_some_and(|x| [90.0, -90.0, 270.0, -270.0].contains(&x))
        {
            (w, h) = (h, w);
        }
        let shown = display_size(&v);
        let asp = if shown.0 != 0 && shown.1 != 0 {
            aspect_name(shown.0, shown.1)
        } else {
            aspect_name(w, h)
        };
        match spec.aspects.as_ref().filter(|x| !x.is_empty()) {
            Some(list) => r.row(
                "aspect",
                if list.contains(&asp) { "PASS" } else { "FAIL" },
                json!(asp),
                &list.join("/"),
                &format!("ffmpeg-skill fit --aspect {} --fit pad (keeps everything, adds bars) or crop (fills the frame, loses the edges: check the subject with ffmpeg-skill look)", list[0]),
                "",
            ),
            None => r.row("aspect", "PASS", json!(asp), "any", "", ""),
        }
        let short = w.min(h);
        if spec.min_height != 0 {
            r.row(
                "resolution",
                if short >= spec.min_height {
                    "PASS"
                } else {
                    "WARN"
                },
                json!(if shown == (w, h) {
                    format!("{w}x{h}")
                } else {
                    format!("{w}x{h} ({}x{} as displayed)", shown.0, shown.1)
                }),
                &format!("short side >= {}", spec.min_height),
                "upscaling will not add detail; re-export from the master",
                "",
            );
        }
        let fps = v["fps"].as_f64().unwrap_or(0.0);
        if let Some(fm) = spec.fps_max.filter(|x| *x != 0) {
            if fps == 0.0 {
                r.row(
                    "fps",
                    "WARN",
                    json!("could not measure"),
                    &format!("<= {fm}"),
                    "re-encode at a fixed rate (ffmpeg-skill fit --fps N)",
                    "the stream states no frame rate, so whether it is within the limit is unknown",
                );
            } else {
                r.row("fps", if fps <= fm as f64 + 0.01 { "PASS" } else { "FAIL" }, json!(g(fps)), &format!("<= {fm}"),
                      "ffmpeg-skill fit --fps 30 (drops half the frames of 60 fps motion; fine for talking heads, visible on sports/gaming)", "");
            }
        }
        let vfr = truthy(&v["variable_frame_rate_suspected"]);
        r.row(
            "vfr",
            if vfr { "WARN" } else { "PASS" },
            json!(if vfr { "variable" } else { "constant" }),
            "constant",
            "ffmpeg-skill fit --fps N (any re-encode conforms it)",
            "",
        );
        if let Some(codecs) = spec.codecs.as_ref().filter(|c| !c.is_empty()) {
            let ok = v["codec"].as_str().is_some_and(|c| codecs.contains(&c));
            r.row(
                "video codec",
                if ok { "PASS" } else { "FAIL" },
                v["codec"].clone(),
                &codecs.join("/"),
                &format!(
                    "ffmpeg-skill export --preset {}",
                    spec.preset.unwrap_or("youtube")
                ),
                "the platform's player may refuse to decode this codec at all, not just look worse",
            );
        }
        let pf = v["pix_fmt"].as_str().unwrap_or("").to_string();
        if ["reels", "tiktok", "x", "linkedin", "facebook"].contains(&platform.as_str()) {
            r.row(
                "pixel format",
                if pf == "yuv420p" { "PASS" } else { "FAIL" },
                json!(pf),
                "yuv420p (8-bit 4:2:0)",
                "export preset re-encodes to yuv420p",
                "QuickTime and iOS commonly reject video that isn't 8-bit 4:2:0",
            );
        }
        let hdr = truthy(&v["bt2020_or_hdr"]);
        if spec.sdr_only && hdr {
            r.row("colour", "FAIL", v["hdr_format"].clone(), "SDR BT.709", "ffmpeg-skill color --to-sdr",
                  "a platform or player without HDR support will show this washed-out, too dark, or with wrong colours -- not a rendering glitch, a colour space mismatch");
        } else {
            let (p0, t0) = (&v["color_primaries"], &v["color_transfer"]);
            let untagged = !truthy(p0) && !truthy(t0);
            let matrix = &v["color_space"];
            let matrix_709 = matrix.is_null() || matrix == "bt709";
            let pair = format!("{}/{}", py_str(p0), py_str(t0));
            let shown = if untagged && truthy(matrix) {
                format!("{} matrix, primaries/transfer untagged", py_str(matrix))
            } else if matrix.is_null() || matrix == p0 {
                pair.clone()
            } else {
                format!("{pair}, {} matrix", py_str(matrix))
            };
            let expect = "bt709/bt709 tagged (or HDR)";
            let bit_depth = v["bit_depth"].as_i64().filter(|d| *d != 0).unwrap_or(8);
            if hdr
                || (p0 == "bt709" && t0 == "bt709" && matrix_709)
                || ["podcast", "custom"].contains(&platform.as_str())
            {
                let value = if hdr {
                    format!("{pair} ({})", py_str(&v["hdr_format"]))
                } else {
                    pair
                };
                r.row("colour", "PASS", json!(value), expect, "", "");
            } else if untagged && matrix_709 && bit_depth == 8 {
                let value = if truthy(matrix) {
                    format!("{shown} (players assume bt709)")
                } else {
                    "untagged (players assume bt709)".into()
                };
                r.row("colour", "PASS", json!(value), expect, "", "");
            } else if matrix == "smpte170m" || matrix == "bt470bg" {
                r.row("colour", "WARN", json!(shown), expect,
                      "ffmpeg-skill export (any re-encode here converts the BT.601 matrix to BT.709); ffmpeg-skill color --retag bt709 only relabels it: right only if the pixels really are BT.709",
                      "a player that honours the BT.601 tag and one that ignores it on HD video (decoding it as BT.709) show different colours");
            } else {
                r.row("colour", "WARN", json!(shown), expect,
                      "ffmpeg-skill color --retag bt709 when the picture really is 709; ffmpeg-skill color --to-sdr when it is HDR", "");
            }
        }
    } else if !["podcast", "custom"].contains(&platform.as_str()) {
        r.row("video", "FAIL", json!("none"), "video stream", "", "");
    }

    let size_read = meta["size_bytes"].as_i64();
    let size = size_read.unwrap_or(0);
    if let Some(mb) = spec.max_bytes.filter(|b| *b != 0) {
        let expect = format!("<= {:.0} MB", mb as f64 / 1024.0 / 1024.0);
        if size_read.is_none() {
            r.row(
                "file size",
                "FAIL",
                json!("could not measure"),
                &expect,
                "",
                "the file's size could not be read, so whether it is within the limit is unknown",
            );
        } else {
            r.row(
                "file size",
                if size <= mb { "PASS" } else { "FAIL" },
                json!(format!("{:.1} MB", size as f64 / 1024.0 / 1024.0)),
                &expect,
                "ffmpeg-skill export --crf 24 or lower resolution",
                "",
            );
        }
    }

    if has_a {
        r.row(
            "audio",
            "PASS",
            json!(format!(
                "{} {}ch {}Hz",
                py_str(&au["codec"]),
                py_str(&au["channels"]),
                py_str(&au["sample_rate"])
            )),
            "present",
            "",
            "",
        );
        if platform == "podcast" {
            let ch = au["channels"].as_i64().unwrap_or(0);
            r.row("channels", if ch == 1 || ch == 2 { "PASS" } else { "WARN" }, json!(format!("{ch}ch")), "1 (mono) or 2 (stereo)",
                  "ffmpeg-skill audio --downmix (5.1/7.1 to stereo with the ITU-R BS.775 weights) or ffmpeg-skill audio --mono",
                  "podcast players downmix 5.1 unpredictably");
        }
    }
    if platform == "podcast" {
        let n = meta["chapters"].as_array().map(Vec::len).unwrap_or(0);
        r.row("chapters", if n > 0 { "PASS" } else { "WARN" }, json!(if n > 0 { n.to_string() } else { "none".into() }), ">= 1 chapter marker",
              "ffmpeg-skill metadata episode.m4a --chapters chapters.txt (`TIME TITLE` per line; streams copied)",
              "chapter markers are optional, but a podcast app shows them as the episode's seekable table of contents");
    }
    let subs: Vec<Value> = meta["subtitle_stream_details"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    if subs.is_empty() {
        r.row("subtitles", "WARN", json!("none"), ">= 1 language-tagged subtitle track",
              "ffmpeg-skill caption video.mp4 --mode mux --srt subs.srt:en -o video_subs.mkv (streams are copied)",
              "subtitles are optional, but they are the cheapest accessibility win a delivery has");
    } else {
        let untagged: Vec<String> = subs
            .iter()
            .filter(|s| !truthy(&s["language"]))
            .map(|s| py_str(&s["index"]))
            .collect();
        let listed: Vec<String> = subs
            .iter()
            .map(|s| {
                if truthy(&s["language"]) {
                    py_str(&s["language"])
                } else {
                    "untagged".into()
                }
            })
            .collect();
        let bad = !untagged.is_empty();
        r.row("subtitles", if bad { "WARN" } else { "PASS" }, json!(format!("{} ({})", subs.len(), listed.join(", "))),
              "every track tagged with its language",
              if bad { "ffmpeg-skill caption video.mp4 --mode mux --srt subs.srt:en -o video_subs.mkv, or re-mux with `--srt file:lang` per track" } else { "" },
              &if bad { format!("stream(s) {} carry no language tag: a player lists them by number and the viewer has to guess", untagged.join(", ")) } else { String::new() });
    }

    if has_a {
        let audio_idx = r.rows.iter().position(|x| x["check"] == "audio").unwrap();
        let lufs_target = spec.lufs;
        let silent_audio = |rows: &mut Vec<Value>, peak: f64| {
            let row = &mut rows[audio_idx];
            row["status"] = json!(if lufs_target.is_some() {
                "FAIL"
            } else {
                "WARN"
            });
            row["value"] = json!(format!(
                "{}, silent (peak {peak:.1} dB)",
                row["value"].as_str().unwrap_or("")
            ));
            row["expected"] = json!(format!("present, peak above {} dBFS", g(SILENT_PEAK_DBFS)));
            row["fix"] = json!(
                "ffmpeg-skill audio --replace with the real track, or re-export from the master"
            );
            row["reason"] =
                json!("the audio track exists but carries no sound: viewers hear nothing");
        };
        let mut loudness_ran = false;
        if let Some(sr) = au["sample_rate"].as_i64().filter(|x| *x != 0)
            && sr != 44100
            && sr != 48000
        {
            r.row(
                "sample rate",
                "WARN",
                json!(sr),
                "44100 or 48000",
                "ffmpeg-skill loudness --sample-rate 48000",
                "",
            );
        }
        let tp_only = spec.lufs.is_none() && tp_arg.is_some();
        let tp = spec.tp;
        let tp_row = |r: &mut Rows, m: f64| {
            r.row(
                "true peak",
                if m <= tp + TP_TOLERANCE_DB {
                    "PASS"
                } else {
                    "FAIL"
                },
                json!(format!("{m:.1} dBTP")),
                &format!("<= {} dBTP (+{} dB tolerance)", g(tp), g(TP_TOLERANCE_DB)),
                &format!("ffmpeg-skill loudness --tp {}", g(tp)),
                "",
            );
        };
        if !a.flag("no_loudness") && (spec.lufs.is_some() || tp_only) {
            let lm = measure_loudness(&input);
            loudness_ran = lm.is_some();
            if let Some((_, m)) = lm
                && m <= SILENT_PEAK_DBFS
            {
                silent_audio(&mut r.rows, m);
            }
            match lm {
                Some((_, m)) if tp_only => tp_row(&mut r, m),
                None if tp_only => r.row("true peak", "WARN", json!("could not measure"), &format!("<= {} dBTP", g(tp)),
                                         "re-run ffmpeg-skill check, or verify true peak manually",
                                         "ffmpeg's loudness measurement didn't produce a readable result -- this was not actually checked"),
                Some((l, m)) if l == f64::NEG_INFINITY && m > SILENT_PEAK_DBFS
                    && own_length(&au).or(dur_read).is_some_and(|x| 0.0 < x && x < 0.4) => {
                    let target = spec.lufs.unwrap();
                    r.row("loudness", "WARN", json!("could not measure (shorter than one 400 ms loudness block)"),
                          &format!("{} ± {} LUFS", g(target), g(spec.lufs_tol)), "",
                          "integrated loudness is gated over 400 ms blocks; a clip this short has none");
                    tp_row(&mut r, m);
                }
                Some((l, m)) => {
                    let target = spec.lufs.unwrap();
                    let diff = (l - target).abs();
                    r.row("loudness", if diff <= spec.lufs_tol { "PASS" } else { "FAIL" }, json!(format!("{l:.1} LUFS")),
                          &format!("{} ± {} LUFS", g(target), g(spec.lufs_tol)),
                          &format!("ffmpeg-skill loudness -I {} for speech or music; leave ambience/near-silence (<= -40 LUFS) alone and say so", g(target)),
                          "the platform will auto-normalise it to its own target anyway, which can pump or duck the mix in ways you did not choose");
                    tp_row(&mut r, m);
                }
                None => {
                    let target = spec.lufs.unwrap();
                    r.row("loudness", "WARN", json!("could not measure"), &format!("{} ± {} LUFS", g(target), g(spec.lufs_tol)),
                          "re-run ffmpeg-skill check, or verify loudness manually",
                          "ffmpeg's loudness measurement didn't produce a readable result -- this was not actually checked");
                    r.row("true peak", "WARN", json!("could not measure"), &format!("<= {} dBTP", g(tp)),
                          "re-run ffmpeg-skill check, or verify true peak manually", "");
                }
            }
        }
        if !loudness_ran
            && !dry_run_input_pending(&input)
            && let Some(peak) = measured_peak_dbfs(&input)
            && peak <= SILENT_PEAK_DBFS
        {
            silent_audio(&mut r.rows, peak);
        }
    } else if platform == "podcast" {
        r.row(
            "audio",
            "FAIL",
            json!("none"),
            "audio stream",
            "ffmpeg-skill audio --replace",
            "",
        );
    } else {
        r.row(
            "audio",
            "WARN",
            json!("none"),
            "audio stream",
            "ffmpeg-skill audio --replace (silent uploads are often rejected)",
            "",
        );
    }

    let mut notes: Vec<String> = vec![];
    let mut row = |name: &str, status: &str, value: Value, expect: &str, fix: &str, why: &str| {
        r.row(name, status, value, expect, fix, why)
    };
    if a.flag("content") {
        contentcheck::rows(&input, &meta, dur, &mut row);
    }
    let mut levels = None;
    if let Some(standard) = a.str("levels").filter(|_| !dry_run_input_pending(&input)) {
        let ask = (standard.as_str(), levels_window, levels_tolerance);
        levels = levels_row(&input, &meta["video"], ask, &mut notes, &mut row);
    }
    // each asks for itself, so a dry run's skipped measurement is said once a row
    let there = |asked: bool| asked && !dry_run_input_pending(&ask.reference);
    let (mut scope, mut audio_scope) = (None, None);
    if there(!ask.reference.is_empty()) {
        changecheck::similarity(&input, &ask.reference, &meta, &mut notes, &mut row);
    }
    if there(ask.picture.is_some()) {
        scope = changecheck::picture_scope(&input, &ask, &meta, &mut notes, &mut row);
    }
    if there(ask.sound.is_some()) {
        audio_scope = changecheck::sound_scope(&input, &ask, &meta, &mut notes, &mut row);
    }

    let pending = dry_run_input_pending(&input);
    let identity = if pending { None } else { file_identity(&input) };
    if identity.is_some() && identity != identity_before && expected_identity.is_none() {
        notes.push("the file changed while it was being checked: input_identity is the file as it was at the end, and the rows may describe an earlier one; check it again".into());
    }
    if let Some((size, mtime_ns)) = expected_identity {
        let expect = format!("{size}:{mtime_ns}");
        let fix = "re-run the tool that writes this file and check what it reports, not what the path holds";
        if let Some(id) = &identity {
            let changed = Some(id) != identity_before.as_ref();
            let same = id["size"].as_i64().map(i128::from) == Some(size)
                && id["mtime_ns"].as_i64().map(i128::from) == Some(mtime_ns)
                && !changed;
            r.row(
                "identity",
                if same { "PASS" } else { "FAIL" },
                json!(format!("{}:{}", id["size"], id["mtime_ns"])),
                &expect,
                if same { "" } else { fix },
                if same {
                    ""
                } else if changed {
                    "the file changed while it was being checked"
                } else {
                    "the file at this path is not the one the run being checked wrote"
                },
            );
        } else if !pending {
            r.row(
                "identity",
                "FAIL",
                json!("no regular file at this path"),
                &expect,
                fix,
                "the file at this path is not the one the run being checked wrote",
            );
        }
    }
    let rows = r.rows;
    let failed: Vec<&Value> = rows.iter().filter(|x| x["status"] == "FAIL").collect();
    let warned = rows.iter().filter(|x| x["status"] == "WARN").count();
    let mut all_notes: Vec<String> = vec![];
    if !named {
        all_notes.push("no --platform given: youtube's spec was assumed, so judgement rows (duration, aspect, fps, resolution, loudness, true peak) are WARN, not FAIL; name a platform to enforce them".into());
    }
    all_notes.extend(notes);
    let as_json = st().json;
    if !as_json {
        let width = rows
            .iter()
            .map(|x| x["check"].as_str().unwrap().chars().count())
            .max()
            .unwrap_or(0);
        println!(
            "{input} — {platform}{}",
            if named { "" } else { " (assumed)" }
        );
        for x in &rows {
            let status = x["status"].as_str().unwrap();
            let pass = status == "PASS";
            let mut line = format!(
                "  {status:<4} {:<width$}  {}  (expected {})",
                x["check"].as_str().unwrap(),
                py_str(&x["value"]),
                py_str(&x["expected"])
            );
            if !pass && x["kind"] == "judgement" {
                line.push_str("  [judgement]");
            }
            if !pass && x["basis"] == "guidance" {
                line.push_str("  [guidance]");
            }
            if !pass && truthy(&x["reason"]) {
                line.push_str(&format!("  ({})", py_str(&x["reason"])));
            }
            if !pass && truthy(&x["fix"]) {
                line.push_str(&format!("  -> {}", py_str(&x["fix"])));
            }
            println!("{line}");
        }
        println!(
            "  {} checks, {} failed, {warned} warnings",
            rows.len(),
            failed.len()
        );
        for n in &all_notes {
            println!("  note: {n}");
        }
    }
    let mut extra: Vec<(String, Value)> = vec![];
    if !all_notes.is_empty() {
        extra.push(("notes".into(), json!(all_notes)));
    }
    for (key, doc) in [
        ("levels", levels),
        ("change_scope", scope),
        ("audio_change_scope", audio_scope),
    ] {
        if let Some(d) = doc {
            extra.push((key.into(), d));
        }
    }
    if let Some(id) = &identity {
        extra.push(("input_identity".into(), id.clone()));
    }
    let nfail = failed.len();
    if nfail > 0 {
        let names: Vec<&str> = failed
            .iter()
            .map(|x| x["check"].as_str().unwrap())
            .collect();
        let dry = st().dry_run;
        let mut top: Vec<(String, Value)> = vec![
            ("output".into(), Value::Null),
            ("dry_run".into(), json!(dry)),
            ("platform".into(), json!(platform)),
            ("checks".into(), json!(rows)),
            ("failed".into(), json!(nfail)),
            ("warnings".into(), json!(warned)),
            ("ok".into(), json!(false)),
        ];
        top.extend(extra);
        die_with(
            "verification",
            format!(
                "{nfail} of {} {platform} checks failed: {}",
                rows.len(),
                names.join(", ")
            ),
            DieOpts {
                extra: top,
                ..Default::default()
            },
        );
    }
    let mut doc: Vec<(String, Value)> = vec![
        ("platform".into(), json!(platform)),
        ("checks".into(), json!(rows)),
        ("failed".into(), json!(0)),
        ("warnings".into(), json!(warned)),
        ("ok".into(), json!(true)),
    ];
    doc.extend(extra);
    emit_none(doc);
}
