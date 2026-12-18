//! cut: a port of ffmpeg-skill's cut.py default path, the lossless stream copy of one --start/--end
//! span. It makes the same ffmpeg command and the same 15 ffmpeg/ffprobe calls as cut.py: the
//! build check, the probe, the file's start time, a frame-rate sample, the keyframe the copy lands
//! on (and the pre-roll an edit list hides), the span's packets, the copy into a staging file,
//! three probes of it, and a decode of the head and the tail of each stream before the rename.
//! tests/compare.py runs both on the same inputs and compares the results.
//!
//! Not ported yet: --duration, --segments, --remove, --smart/--accurate (re-encode), word and
//! beat snapping, --audition, --plan, and the rest of cut.py's options.

use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::{Command, exit};

const KNOWN: [&str; 7] = [
    "-o",
    "--output",
    "--start",
    "--end",
    "--overwrite",
    "--dry-run",
    "--json",
];

fn edit_distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut prev = row[0];
        row[0] = i;
        for j in 1..=b.len() {
            let cur = row[j];
            row[j] = (row[j] + 1)
                .min(row[j - 1] + 1)
                .min(prev + usize::from(a[i - 1] != b[j - 1]));
            prev = cur;
        }
    }
    row[b.len()]
}

/// Extensions a cut writes without asking the build (cut.py's _COMMON_OUTPUT_EXT, video part).
const OUTPUT_EXTS: [&str; 8] = ["mp4", "mov", "m4v", "mkv", "webm", "ts", "mts", "avi"];

struct Args {
    input: String,
    output: String,
    start: f64,
    end: f64,
    overwrite: bool,
    dry_run: bool,
}

/// A call the parser cannot read: exit 2 with the message on stderr and no JSON, as cut.py's
/// argparse does (an unknown or misspelt flag, a flag without its value, an extra argument).
fn usage(msg: &str) -> ! {
    eprintln!(
        "usage: cut [-o OUTPUT] [--start START] [--end END] [--dry-run] [--json] [--overwrite] input"
    );
    eprintln!("cut: error: {msg}");
    exit(2)
}

fn fail(kind: &str, reason: &str, msg: &str) -> ! {
    let doc = json!({"status": "failed", "exit_code": 1,
                     "error": {"kind": kind, "reason": reason, "message": msg}});
    println!("{}", serde_json::to_string_pretty(&doc).unwrap());
    eprintln!("error: {msg}");
    exit(1)
}

/// A time as cut.py takes it: seconds ("12.5") or [[h:]m:]s ("1:02.5"). Finite and >= 0.
fn parse_time(flag: &str, s: &str) -> f64 {
    let mut total = 0.0;
    for part in s.split(':') {
        let v: f64 = part
            .trim()
            .parse()
            .unwrap_or_else(|_| fail("input", "bad_time", &format!("{flag}: not a time: {s:?}")));
        total = total * 60.0 + v;
    }
    if !total.is_finite() || total < 0.0 {
        fail(
            "input",
            "bad_time",
            &format!("{flag}: {s:?} must be a finite time of 0 or more"),
        );
    }
    total
}

fn parse_args() -> Args {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let (mut input, mut output, mut start, mut end) = (None, None, None, None);
    let (mut overwrite, mut dry_run) = (false, false);
    let mut i = 0;
    while i < argv.len() {
        let a = argv[i].as_str();
        let mut value = |name: &str| -> String {
            i += 1;
            argv.get(i)
                .cloned()
                .unwrap_or_else(|| usage(&format!("argument {name}: expected one argument")))
        };
        match a {
            "-o" | "--output" => output = Some(value(a)),
            "--start" => start = Some(value(a)),
            "--end" => end = Some(value(a)),
            "--overwrite" => overwrite = true,
            "--dry-run" => dry_run = true,
            "--json" => {}
            _ if a.starts_with('-') && a != "-" => {
                let near = KNOWN
                    .iter()
                    .min_by_key(|k| edit_distance(a, k))
                    .filter(|k| edit_distance(a, k) <= 2);
                let msg = match near {
                    Some(k) => {
                        let fixed: Vec<String> = std::env::args()
                            .skip(1)
                            .map(|x| if x == a { k.to_string() } else { x })
                            .collect();
                        format!(
                            "{a} is not an option of this tool; did you mean {k}?\ntry: cut {}",
                            fixed.join(" ")
                        )
                    }
                    None => format!("{a} is not an option of this tool"),
                };
                usage(&format!("unrecognized arguments: {a}\n{msg}"))
            }
            _ if input.is_none() => input = Some(a.to_string()),
            _ => usage(&format!("unrecognized arguments: {a}")),
        }
        i += 1;
    }
    let input = input.unwrap_or_else(|| fail("input", "missing_input", "give an input file"));
    let start = parse_time("--start", &start.unwrap_or_else(|| "0".into()));
    let end = parse_time(
        "--end",
        &end.unwrap_or_else(|| fail("input", "missing_end", "give --end")),
    );
    if end <= start {
        fail(
            "input",
            "empty_span",
            &format!("--end {end} is not after --start {start}"),
        );
    }
    let output = output.unwrap_or_else(|| {
        let p = Path::new(&input);
        let stem = p
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let ext = p
            .extension()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "mp4".into());
        p.with_file_name(format!("{stem}_cut.{ext}"))
            .to_string_lossy()
            .into_owned()
    });
    Args {
        input,
        output,
        start,
        end,
        overwrite,
        dry_run,
    }
}

fn run(cmd: &[&str]) -> (bool, String, String) {
    let out = Command::new(cmd[0])
        .args(&cmd[1..])
        .output()
        .unwrap_or_else(|e| fail("missing_tool", "tool_missing", &format!("{}: {e}", cmd[0])));
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// One ffprobe call: format and streams as JSON.
fn probe(path: &str) -> Value {
    let (ok, out, err) = run(&[
        "ffprobe",
        "-v",
        "error",
        "-protocol_whitelist",
        "file",
        "-print_format",
        "json",
        "-show_format",
        "-show_streams",
        path,
    ]);
    if !ok {
        fail(
            "input",
            "unreadable_input",
            &format!("ffprobe cannot read {path}: {}", err.trim()),
        );
    }
    serde_json::from_str(&out)
        .unwrap_or_else(|_| fail("ffmpeg", "probe_unparsed", "ffprobe printed no JSON"))
}

fn num(v: &Value) -> Option<f64> {
    v.as_str()
        .and_then(|s| s.parse().ok())
        .or_else(|| v.as_f64())
}

fn count(meta: &Value, kind: &str) -> usize {
    meta["streams"]
        .as_array()
        .map(|a| a.iter().filter(|s| s["codec_type"] == kind).count())
        .unwrap_or(0)
}

fn real(p: &str) -> PathBuf {
    // resolve what exists; a path not written yet resolves through its folder
    let path = Path::new(p);
    std::fs::canonicalize(path).unwrap_or_else(|_| {
        let parent = path
            .parent()
            .filter(|d| !d.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        std::fs::canonicalize(parent)
            .map(|d| d.join(path.file_name().unwrap_or_default()))
            .unwrap_or_else(|_| path.to_path_buf())
    })
}

/// Decode the first and the last second of one stream: frames decoded in each window.
fn decodes(path: &str, map: &str, dur: f64) -> (usize, usize) {
    let frames = |extra: &[&str]| -> usize {
        let mut cmd = vec![
            "ffmpeg",
            "-hide_banner",
            "-nostdin",
            "-v",
            "error",
            "-protocol_whitelist",
            "file",
        ];
        cmd.extend_from_slice(extra);
        let (_, out, _) = run(&cmd);
        out.lines().filter(|l| !l.starts_with('#')).count()
    };
    let until = format!("{:.5}", dur + 1.0);
    let head = frames(&[
        "-ss", "0.000", "-i", path, "-t", "1", "-map", map, "-f", "framecrc", "-",
    ]);
    let tail = frames(&[
        "-copyts", "-ss", "0.000", "-t", &until, "-i", path, "-map", map, "-f", "framecrc", "-",
    ]);
    (head, tail)
}

fn main() {
    let a = parse_args();
    // output guards, before anything runs
    if !Path::new(&a.input).is_file() {
        fail(
            "input",
            "input_missing",
            &format!("no such file: {}", a.input),
        );
    }
    if Path::new(&a.output).extension().is_none() {
        fail(
            "input",
            "output_no_extension",
            &format!(
                "{}: give the output a container extension (.mp4, .mov, .mkv)",
                a.output
            ),
        );
    }
    let ext = Path::new(&a.output)
        .extension()
        .unwrap()
        .to_string_lossy()
        .to_lowercase();
    if !OUTPUT_EXTS.contains(&ext.as_str()) {
        fail(
            "input",
            "output_extension_unknown",
            &format!(
                "output {:?}: .{ext} is not a container a cut writes; use .mp4, .mov or .mkv",
                a.output
            ),
        );
    }
    if real(&a.output) == real(&a.input) {
        fail(
            "input",
            "output_is_input",
            "the output is the input file; choose another -o",
        );
    }
    if Path::new(&a.output).exists() && !a.overwrite {
        fail(
            "input",
            "output_exists",
            &format!("{} exists; pass --overwrite to replace it", a.output),
        );
    }
    // the build answers before anything runs (cut.py: ffprobe -version)
    let (ok, ver, _) = run(&["ffprobe", "-version"]);
    if !ok || !ver.starts_with("ffprobe version") {
        fail(
            "missing_tool",
            "tool_missing",
            "ffprobe does not answer -version",
        );
    }
    let meta = probe(&a.input);
    // where the file's timeline starts: --start counts from here
    let (_, st, _) = run(&[
        "ffprobe",
        "-v",
        "error",
        "-protocol_whitelist",
        "file",
        "-show_entries",
        "format=start_time",
        "-of",
        "csv=p=0",
        &a.input,
    ]);
    let origin: f64 = st.trim().parse().unwrap_or(0.0);
    // a variable frame rate shows in the first 6 s of packet times
    let (_, pk, _) = run(&[
        "ffprobe",
        "-v",
        "error",
        "-protocol_whitelist",
        "file",
        "-select_streams",
        "V:0",
        "-show_packets",
        "-show_entries",
        "packet=pts,dts,flags:stream=time_base",
        "-of",
        "json",
        "-read_intervals",
        "%6.000",
        &a.input,
    ]);
    let pk: Value = serde_json::from_str(&pk).unwrap_or(json!({}));
    let mut pts: Vec<i64> = pk["packets"]
        .as_array()
        .map(|v| v.iter().filter_map(|p| p["pts"].as_i64()).collect())
        .unwrap_or_default();
    pts.sort_unstable();
    let deltas: Vec<i64> = pts
        .windows(2)
        .map(|w| w[1] - w[0])
        .filter(|d| *d > 0)
        .collect();
    let vfr = match (deltas.iter().min(), deltas.iter().max()) {
        (Some(lo), Some(hi)) => (*hi as f64) > (*lo as f64) * 1.5,
        _ => false,
    };
    let in_dur = num(&meta["format"]["duration"]).unwrap_or(0.0);
    if a.start >= in_dur {
        fail(
            "input",
            "start_past_end",
            &format!(
                "--start {} is at or past the input's end ({in_dur:.3}s)",
                a.start
            ),
        );
    }
    let end = a.end.min(in_dur);
    let span = end - a.start;
    let fps_in = meta["streams"]
        .as_array()
        .and_then(|s| s.iter().find(|s| s["codec_type"] == "video"))
        .and_then(|v| v["avg_frame_rate"].as_str())
        .and_then(|r| r.split_once('/'))
        .and_then(|(n, d)| Some(n.parse::<f64>().ok()? / d.parse::<f64>().ok()?))
        .filter(|f| f.is_finite() && *f > 0.0);
    if let Some(f) = fps_in
        && span < 1.0 / f
    {
        fail(
            "input",
            "span_shorter_than_a_frame",
            &format!(
                "segment {:.3}-{end:.3}s is shorter than one frame ({:.4}s at {f:.0} fps); give every segment at least one frame",
                a.start,
                1.0 / f
            ),
        );
    }
    // where the copy really starts: the keyframe ffmpeg's -ss lands on, measured as ffmpeg seeks
    let (_, bf, _) = run(&[
        "ffprobe",
        "-v",
        "error",
        "-protocol_whitelist",
        "file",
        "-show_entries",
        "format=format_name:stream=has_b_frames",
        "-of",
        "json",
        &a.input,
    ]);
    let bf: Value = serde_json::from_str(&bf).unwrap_or(json!({}));
    let by_pts = bf["format"]["format_name"]
        .as_str()
        .map(|n| n.split(',').any(|x| x == "mov" || x == "mxf"))
        .unwrap_or(false);
    let delay = bf["streams"]
        .as_array()
        .map(|v| {
            v.iter()
                .any(|s| s["has_b_frames"].as_i64().unwrap_or(0) > 0)
        })
        .unwrap_or(false);
    let shift = if by_pts || !delay { 0.0 } else { 3.0 / 23.0 };
    let window = format!(
        "{:.6}%{:.6}",
        origin + a.start - shift,
        origin + a.start + 1.0
    );
    let (_, kf, _) = run(&[
        "ffprobe",
        "-v",
        "error",
        "-protocol_whitelist",
        "file",
        "-select_streams",
        "v:0",
        "-show_entries",
        "packet=pts_time,dts_time,flags",
        "-of",
        "json",
        "-read_intervals",
        &window,
        &a.input,
    ]);
    let kf: Value = serde_json::from_str(&kf).unwrap_or(json!({}));
    let landed = kf["packets"]
        .as_array()
        .and_then(|v| {
            v.iter()
                .find(|p| p["flags"].as_str().unwrap_or("").contains('K'))
        })
        .and_then(|p| num(&p["pts_time"]))
        .map(|t| t - origin);
    let preroll = landed.map(|k| (a.start - k).max(0.0)).unwrap_or(0.0);
    // the packets of the whole span: the last one presented is where a copy can end
    let span_window = format!("{:.6}%{:.6}", origin + a.start, origin + end);
    let (_, sp, _) = run(&[
        "ffprobe",
        "-v",
        "error",
        "-protocol_whitelist",
        "file",
        "-select_streams",
        "v:0",
        "-show_entries",
        "packet=pts_time,dts_time,flags",
        "-of",
        "csv=p=0",
        "-read_intervals",
        &span_window,
        &a.input,
    ]);
    let last_pts = sp
        .lines()
        .filter_map(|l| l.split(',').next()?.parse::<f64>().ok())
        .fold(f64::NAN, f64::max)
        - origin;
    let (start_s, span_s) = (format!("{:.6}", a.start), format!("{:.6}", span));
    let cmd = [
        "ffmpeg",
        "-hide_banner",
        "-loglevel",
        "error",
        "-nostdin",
        "-y",
        "-protocol_whitelist",
        "file",
        "-ss",
        &start_s,
        "-i",
        &a.input,
        "-t",
        &span_s,
        "-c",
        "copy",
        "-movflags",
        "+faststart",
        &a.output,
    ];
    let line = cmd.join(" ");
    eprintln!("$ {line}");
    let mut doc = json!({"output": a.output, "dry_run": a.dry_run, "commands": [line], "requested_start": a.start,
                         "requested_end": end, "expected_duration": span, "encoder": "copy", "mode": "copy"});
    let mut notes: Vec<String> = Vec::new();
    if preroll > 0.0 {
        notes.push(format!("{preroll:.3}s of pre-roll is stored, hidden by the MP4 edit list; a player or tool that ignores edit lists will show it"));
    }
    if !notes.is_empty() {
        doc["notes"] = json!(notes);
    }
    doc["vfr_check"] =
        json!({"measured": if vfr { "vfr" } else { "sampled_cfr" }, "deltas": deltas.len()});
    doc["stored_preroll_seconds"] = json!(preroll);
    doc["span_last_packet"] = json!(if last_pts.is_finite() {
        Some(last_pts)
    } else {
        None
    });
    if a.dry_run {
        doc["status"] = json!("completed");
        doc["verified"] = json!(false);
        println!("{}", serde_json::to_string_pretty(&doc).unwrap());
        return;
    }
    // write beside the output, then rename: a failed copy never leaves a half file under the name
    let out = Path::new(&a.output);
    let staging = out.with_file_name(format!(
        ".{}.part.{}",
        out.file_name().unwrap().to_string_lossy(),
        out.extension().unwrap().to_string_lossy()
    ));
    let staging_s = staging.to_string_lossy().into_owned();
    let mut staged = cmd.to_vec();
    *staged.last_mut().unwrap() = &staging_s;
    let (ok, _, err) = run(&staged);
    if !ok {
        let _ = std::fs::remove_file(&staging);
        fail("ffmpeg", "ffmpeg_failed", err.trim());
    }
    // verify on the staged file, then move it into place
    let got = probe(&staging_s);
    let _ = probe(&staging_s); // stream lengths, read afresh (cut.py's stream_lengths_step)
    let _ = probe(&staging_s); // the inventory, read afresh (cut.py's streams step)
    let out_dur = num(&got["format"]["duration"]).unwrap_or(0.0);
    let fps = meta["streams"]
        .as_array()
        .and_then(|s| s.iter().find(|s| s["codec_type"] == "video"))
        .and_then(|v| v["avg_frame_rate"].as_str())
        .and_then(|r| r.split_once('/'))
        .and_then(|(n, d)| Some(n.parse::<f64>().ok()? / d.parse::<f64>().ok()?))
        .filter(|f| f.is_finite() && *f > 0.0)
        .unwrap_or(30.0);
    // a copy cut starts on a keyframe: it may run up to about a GOP long; 7 frames is cut.py's floor
    let tolerance = (7.0 / fps).max(0.25);
    let delta = out_dur - span;
    let len_ok = delta.abs() <= tolerance.max(span * 0.1);
    let (want_v, want_a) = (count(&meta, "video"), count(&meta, "audio"));
    let (got_v, got_a) = (count(&got, "video"), count(&got, "audio"));
    let streams_ok = (want_v.min(1), want_a.min(1)) == (got_v.min(1), got_a.min(1));
    let mut decode = json!({});
    let mut decode_ok = true;
    for (kind, map, n) in [("video", "0:V:0", got_v), ("audio", "0:a:0", got_a)] {
        if n > 0 {
            let (h, t) = decodes(&staging_s, map, out_dur);
            decode_ok &= h > 0 && t > 0;
            decode[kind] = json!({"head": h, "tail": t});
        }
    }
    let verification = json!([
        {"step": "copy_span", "property": "output_duration", "expected": span, "measured": out_dur,
         "delta": delta, "tolerance": tolerance, "ok": len_ok},
        {"step": "streams", "expected": {"video": want_v > 0, "audio": want_a > 0},
         "measured": {"video": got_v > 0, "audio": got_a > 0}, "ok": streams_ok},
        {"step": "decode", "frames": decode, "window": 1.0, "ok": decode_ok}]);
    let verified = len_ok && streams_ok && decode_ok;
    if !verified {
        let _ = std::fs::remove_file(&staging);
        doc["verification"] = verification;
        fail(
            "verification",
            "output_check_failed",
            "the cut did not pass its checks; nothing was written under the output name",
        );
    }
    std::fs::rename(&staging, out)
        .unwrap_or_else(|e| fail("input", "rename_failed", &e.to_string()));
    doc["status"] = json!("completed");
    doc["verified"] = json!(true);
    doc["lossless"] = json!(true);
    doc["output_duration"] = json!(out_dur);
    doc["duration_delta_seconds"] = json!(delta);
    doc["verification"] = verification;
    eprintln!(
        "wrote {} ({out_dur:.3}s, expected ~{span:.3}s, lossless stream copy)",
        a.output
    );
    println!("{}", serde_json::to_string_pretty(&doc).unwrap());
}
