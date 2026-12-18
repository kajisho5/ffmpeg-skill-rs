//! scenes: a port of ffmpeg-skill's scenes.py. Scene cuts from scdet (a one-frame spike that
//! stands out from its +-12-frame neighbourhood), each scene's audio RMS and peak from a 0.5 s
//! envelope, the loud moments, an audio-only file as one scene; --highlights ranked by audio or
//! duration with --target/--max-scene and the --edl it writes, --shots (static / pan / motion by
//! block matching), --audio-peaks in dBFS, --speech's zero-crossing ratio, and the --sheet contact
//! sheet. tests/compare.py runs both on the same inputs.
//!
//! Not ported yet (refused, exit 2): --beats, --find/--words/--nth, --plan, and the environment
//! variables listed in runner::refuse_env.

use ffskill::analysis::{
    PROBED_VIDEO, decode_gray_frames, decode_pcm_mono, detect_scenes, dry_run_input_pending,
    guard_sidecar, input_length, rms_envelope, seek_args, square_pixels, write_sidecar,
};
use ffskill::args::{Opt, Parsed, Ty, Val, apply_common, choice, common_plain, opt, parse};
use ffskill::decision::{is_rgb, truthy};
use ffskill::emit::{emit_none, print_json};
use ffskill::probe::{Role, probe};
use ffskill::py::g;
use ffskill::round_to;
use ffskill::runner::{ffmpeg_base, ffmpeg_filters, refuse_env, run_ffmpeg, which};
use ffskill::state::{DieOpts, die, die_with, info, not_ported, note, record_fallback, st};
use serde_json::{Value, json};

const TOOL: &str = "scenes";
const SHOT_FPS: f64 = 4.0;
const SHOT_W: usize = 48;
const SHOT_H: usize = 27;
const SPEECH_STEP_S: f64 = 1.0;
const SHEET_SELECT_TERMS: usize = 64;
const MOTION_GRID: usize = 4;
const MOTION_SEARCH: i64 = 3;
const MOTION_STATIC_PX: f64 = 0.35;
const MOTION_PAN_SPREAD: f64 = 0.6;

fn options() -> Vec<Opt> {
    let mut o = vec![
        opt(
            &["--threshold"],
            "threshold",
            Ty::Float,
            "minimum scdet score for a cut, 0..100 (default 8)",
            Val::Float(8.0),
        ),
        opt(
            &["--ratio"],
            "ratio",
            Ty::Float,
            "a cut must exceed this multiple of the neighbouring frames' median score (default 3; lower = more cuts)",
            Val::Float(3.0),
        ),
        opt(
            &["--min-scene"],
            "min_scene",
            Ty::Float,
            "ignore cuts closer than this in seconds (default 1)",
            Val::Float(1.0),
        ),
        opt(
            &["--highlights"],
            "highlights",
            Ty::Int,
            "number of highlight ranges to propose",
            Val::Int(0),
        ),
        choice(&["--rank-by"], "rank_by", &["audio", "duration"], "audio"),
        opt(
            &["--target"],
            "target",
            Ty::Float,
            "with --highlights: total seconds the picks should add up to (trims long scenes)",
            Val::None,
        ),
        opt(
            &["--max-scene"],
            "max_scene",
            Ty::Float,
            "cap a highlight range at this many seconds (default 15)",
            Val::Float(15.0),
        ),
        opt(
            &["--edl"],
            "edl",
            Ty::Str,
            "write highlight ranges as START-END lines (cut.py --segments format)",
            Val::None,
        ),
        opt(&["--beats"], "beats", Ty::Flag, "", Val::Bool(false)),
        opt(
            &["--beat-step"],
            "beat_step",
            Ty::Float,
            "envelope resolution in seconds for the onset pass with --beats (default 0.01)",
            Val::Float(0.01),
        ),
        opt(
            &["--beat-range"],
            "beat_range",
            Ty::Str,
            "tempo search range in BPM for --beats (default 60-200)",
            Val::Str("60-200".into()),
        ),
        opt(
            &["--min-confidence"],
            "min_confidence",
            Ty::Float,
            "with --beats: below this confidence the grid is still reported, marked usable: false (default 0.5)",
            Val::Float(0.5),
        ),
        opt(&["--shots"], "shots", Ty::Flag, "", Val::Bool(false)),
        opt(
            &["--audio-peaks"],
            "audio_peaks",
            Ty::Flag,
            "",
            Val::Bool(false),
        ),
        opt(&["--speech"], "speech", Ty::Flag, "", Val::Bool(false)),
        opt(
            &["--sheet"],
            "sheet",
            Ty::Str,
            "write a contact sheet PNG with the first frame of every scene",
            Val::None,
        ),
        opt(
            &["--find"],
            "find",
            Ty::Str,
            "when a word or phrase is said, from --words; nothing else runs (#692)",
            Val::None,
        ),
        opt(
            &["--words"],
            "words",
            Ty::Str,
            "--find: whisper JSON with word timings, as cut.py --words",
            Val::None,
        ),
        opt(
            &["--nth"],
            "nth",
            Ty::Int,
            "--find: only the N-th time (1 is the first)",
            Val::None,
        ),
        opt(
            &["--no-timecode"],
            "no_timecode",
            Ty::Flag,
            "",
            Val::Bool(false),
        ),
    ];
    o.extend(common_plain());
    o
}

/// runner.refuse_unread(): an option given away from its default that this call does not read.
fn refuse_unread(a: &Parsed, opts: &[Opt], reads: &[(&str, bool, &str)]) {
    for (dest, read, need) in reads {
        let o = opts.iter().find(|o| o.dest == *dest).unwrap();
        let differs = match (a.get(dest), &o.default) {
            (Val::None, Val::None) => false,
            (Val::Float(x), Val::Float(y)) => x != y,
            (Val::Int(x), Val::Int(y)) => x != y,
            (Val::Str(x), Val::Str(y)) => x != y,
            (Val::Bool(x), Val::Bool(y)) => x != y,
            _ => true,
        };
        if !read && differs {
            let flag = o.names.iter().find(|n| n.starts_with("--")).unwrap_or(dest);
            let fix = match need.strip_prefix("with ") {
                Some(rest) => format!("add {rest}, or leave {flag} out"),
                None => format!("leave {flag} out"),
            };
            die_with(
                "input",
                format!("{flag} was given, and it is only read {need}: {fix}"),
                DieOpts {
                    hint: Some(fix.clone()),
                    ..Default::default()
                },
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn block_match(
    prev: &[u8],
    cur: &[u8],
    w: i64,
    h: i64,
    cx: i64,
    cy: i64,
    half: i64,
    search: i64,
) -> (f64, f64) {
    let x0 = half.max((w - half - 1).min(cx));
    let y0 = half.max((h - half - 1).min(cy));
    let side = 2 * half + 1;
    let mut reference = Vec::with_capacity((side * side) as usize);
    for dy in -half..=half {
        for dx in -half..=half {
            reference.push(prev[((y0 + dy) * w + (x0 + dx)) as usize] as i64);
        }
    }
    let sad_at = |xx: i64, yy: i64| -> Option<i64> {
        if xx - half < 0 || xx + half >= w || yy - half < 0 || yy + half >= h {
            return None;
        }
        let mut sad = 0;
        for dy in -half..=half {
            let row = (yy + dy) * w;
            for dx in -half..=half {
                sad += (reference[((dy + half) * side + (dx + half)) as usize]
                    - cur[(row + xx + dx) as usize] as i64)
                    .abs();
            }
        }
        Some(sad)
    };
    let mut best_sad = sad_at(x0, y0).map(|s| s as f64).unwrap_or(f64::INFINITY);
    let mut best = (0.0, 0.0);
    for sy in -search..=search {
        for sx in -search..=search {
            if sx == 0 && sy == 0 {
                continue;
            }
            if let Some(sad) = sad_at(x0 + sx, y0 + sy)
                && (sad as f64) < best_sad
            {
                best_sad = sad as f64;
                best = (sx as f64, sy as f64);
            }
        }
    }
    best
}

/// decision.frame_flow(): (magnitude, agreement) between two grey frames.
fn frame_flow(prev: &[u8], cur: &[u8], w: usize, h: usize) -> (f64, f64) {
    let grid = MOTION_GRID;
    let half = (w.min(h) / (grid * 3)).max(1) as i64;
    let mut vecs = vec![];
    for gy in 0..grid {
        for gx in 0..grid {
            let cx = ((gx as f64 + 0.5) * w as f64 / grid as f64) as i64;
            let cy = ((gy as f64 + 0.5) * h as f64 / grid as f64) as i64;
            vecs.push(block_match(
                prev,
                cur,
                w as i64,
                h as i64,
                cx,
                cy,
                half,
                MOTION_SEARCH,
            ));
        }
    }
    let n = vecs.len() as f64;
    let mdx = vecs.iter().fold(0.0, |s, v| s + v.0) / n;
    let mdy = vecs.iter().fold(0.0, |s, v| s + v.1) / n;
    let magnitude = mdx.hypot(mdy);
    let mean_len = vecs.iter().fold(0.0, |s, v| s + v.0.hypot(v.1)) / n;
    let agreement = if mean_len > 1e-6 {
        magnitude / mean_len
    } else {
        1.0
    };
    (magnitude, agreement.min(1.0))
}

fn shot_flow_label(path: &str, start: f64, end: f64) -> Value {
    let frames = decode_gray_frames(
        path,
        SHOT_FPS,
        SHOT_W,
        SHOT_H,
        start,
        Some((end - start).max(0.0)),
    );
    let flows: Vec<(f64, f64)> = frames
        .windows(2)
        .map(|f| frame_flow(&f[0], &f[1], SHOT_W, SHOT_H))
        .collect();
    let (label, mag) = if flows.is_empty() {
        ("static", 0.0)
    } else {
        let n = flows.len() as f64;
        let magnitude = flows.iter().fold(0.0, |s, f| s + f.0) / n;
        let agreement = flows.iter().fold(0.0, |s, f| s + f.1) / n;
        let label = if magnitude < MOTION_STATIC_PX {
            "static"
        } else if agreement >= MOTION_PAN_SPREAD {
            "pan"
        } else {
            "motion"
        };
        (label, round_to(magnitude, 3))
    };
    json!({"start": round_to(start, 3), "end": round_to(end, 3), "label": label, "flow_magnitude": mag})
}

fn audio_peaks_db(samples: &[f64], rate: i64, step_s: f64) -> Vec<Value> {
    let env = rms_envelope(samples, (rate as f64 * step_s) as usize);
    let mut peaks = vec![];
    for (i, &val) in env.iter().enumerate() {
        if val <= 1e-6 {
            continue;
        }
        if (i == 0 || env[i - 1] <= val) && (i == env.len() - 1 || env[i + 1] <= val) {
            let level = round_to(20.0 * val.log10(), 1);
            peaks.push(json!({"time": round_to(i as f64 * step_s, 2), "level": level}));
        }
    }
    peaks
}

fn speech_music_ratio(samples: &[f64], rate: i64, step_s: f64) -> Vec<Value> {
    let step = ((rate as f64 * step_s) as usize).max(1);
    let mut zcrs = vec![];
    let mut i = 0;
    while samples.len() >= step && i + step <= samples.len() {
        let block = &samples[i..i + step];
        let crossings = block
            .windows(2)
            .filter(|p| (p[0] >= 0.0) != (p[1] >= 0.0))
            .count();
        zcrs.push(crossings as f64 / (block.len().saturating_sub(1)).max(1) as f64);
        i += step;
    }
    if zcrs.is_empty() {
        return vec![];
    }
    let mut sorted = zcrs.clone();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let mut med = sorted[sorted.len() / 2];
    if med == 0.0 {
        med = 1e-9;
    }
    zcrs.iter()
        .enumerate()
        .map(|(i, z)| json!({"time": round_to(i as f64 * step_s, 2), "speech_music_ratio": round_to(z / med, 3)}))
        .collect()
}

fn first_at(t: f64) -> String {
    let a = format!("{:.4}", (t - 0.0006).max(0.0));
    format!("gte(t\\,{a})*(isnan(prev_t)+lt(prev_t\\,{a}))")
}

fn balanced_sum(terms: &[String]) -> String {
    if terms.len() == 1 {
        return terms[0].clone();
    }
    let mid = terms.len() / 2;
    format!(
        "({}+{})",
        balanced_sum(&terms[..mid]),
        balanced_sum(&terms[mid..])
    )
}

fn sheet_graph(starts: &[f64], src: &str, thumb: &str, tile: &str) -> String {
    let starts: Vec<f64> = if starts.is_empty() {
        vec![0.0]
    } else {
        starts.to_vec()
    };
    let k = starts.len().div_ceil(SHEET_SELECT_TERMS).max(1);
    if k == 1 {
        let terms: Vec<String> = starts.iter().map(|t| first_at(*t)).collect();
        return format!(
            "{src}select='{}',{thumb},{tile}[sheet]",
            balanced_sum(&terms)
        );
    }
    let mut parts = vec![format!(
        "{src}split={k}{}",
        (0..k).map(|j| format!("[s{j}]")).collect::<String>()
    )];
    for j in 0..k {
        let terms: Vec<String> = starts
            .iter()
            .skip(j)
            .step_by(k)
            .map(|t| first_at(*t))
            .collect();
        parts.push(format!(
            "[s{j}]select='{}',{thumb}[t{j}]",
            balanced_sum(&terms)
        ));
    }
    parts.push(format!(
        "{}interleave=nb_inputs={k},{tile}[sheet]",
        (0..k).map(|j| format!("[t{j}]")).collect::<String>()
    ));
    parts.join(";")
}

/// fonts.default_font_file() off Windows: the file fc-match resolves the family to.
fn default_font_file(name: &str) -> Option<String> {
    let exe = which("fc-match")?;
    let out = std::process::Command::new(exe)
        .args(["--format=%{file}\n%{family}\n", name])
        .stdin(std::process::Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    let path = text.lines().next().unwrap_or("").trim().to_string();
    (!path.is_empty() && std::path::Path::new(&path).exists()).then_some(path)
}

/// decision.escape_filter_path() on POSIX.
fn escape_filter_path(path: &str) -> String {
    // str(Path(path)): repeated and trailing slashes and "." parts dropped
    let mut p = {
        let abs = path.starts_with('/');
        let lead2 = path.starts_with("//") && !path.starts_with("///");
        let parts: Vec<&str> = path
            .split('/')
            .filter(|s| !s.is_empty() && *s != ".")
            .collect();
        let body = parts.join("/");
        if lead2 {
            format!("//{body}")
        } else if abs {
            format!("/{body}")
        } else if body.is_empty() {
            ".".into()
        } else {
            body
        }
    };
    p = p.replace('\\', "\\\\\\\\");
    if p.split('/').next().unwrap_or("").contains(':') && !p.starts_with('/') {
        p = format!("./{p}");
    }
    p = p.replace(':', "\\\\:");
    p = p.replace('\'', "\\\\\\'");
    for ch in [',', ';', '[', ']'] {
        p = p.replace(ch, &format!("\\{ch}"));
    }
    let lead = p.len() - p.trim_start().len();
    let trail = p.len() - p.trim_end().len();
    if lead > 0 || trail > 0 {
        let body = &p[lead..p.len() - trail];
        let pre: String = p[..lead].chars().map(|c| format!("\\\\{c}")).collect();
        let post: String = p[p.len() - trail..]
            .chars()
            .map(|c| format!("\\\\{c}"))
            .collect();
        p = format!("{pre}{body}{post}");
    }
    p
}

fn bt709_label_filter(meta: &Value) -> Option<String> {
    let v = &meta["video"];
    let cs = v["color_space"]
        .as_str()
        .filter(|s| !s.is_empty())
        .unwrap_or("unknown");
    if !truthy(&v["pix_fmt"])
        || truthy(&v["bt2020_or_hdr"])
        || is_rgb(meta)
        || !["unknown", "unspecified"].contains(&cs)
    {
        return None;
    }
    Some(format!(
        "setparams=colorspace=bt709{}",
        if v["color_range"] == "pc" {
            ""
        } else {
            ":range=tv"
        }
    ))
}

fn main() {
    refuse_env(TOOL);
    let opts = options();
    let mut a = parse(TOOL, &opts);
    apply_common(TOOL, &opts, &mut a);
    let input = a.input.clone();
    if a.str("find").is_some()
        || a.str("words").is_some_and(|w| !w.is_empty())
        || a.int("nth").is_some()
    {
        not_ported(TOOL, "--find (with --words, --nth)");
    }
    let highlights = a.int("highlights").unwrap_or(0);
    let sheet = a.str("sheet").filter(|s| !s.is_empty());
    let beats = a.flag("beats");
    refuse_unread(
        &a,
        &opts,
        &[
            ("beat_step", beats, "with --beats"),
            ("min_confidence", beats, "with --beats"),
            ("beat_range", beats, "with --beats"),
            ("no_timecode", sheet.is_some(), "with --sheet"),
            ("rank_by", highlights != 0, "with --highlights N"),
            ("edl", highlights != 0, "with --highlights N"),
            ("target", highlights != 0, "with --highlights N"),
            ("max_scene", highlights != 0, "with --highlights N"),
        ],
    );
    if beats {
        not_ported(TOOL, "--beats");
    }
    let target = a.float("target");
    let max_scene = a.float("max_scene").unwrap_or(15.0);
    if highlights < 0 {
        die(format!(
            "--highlights must be 0 or more (the number of ranges to propose), got {highlights}"
        ));
    }
    if let Some(t) = target
        && t <= 0.0
    {
        die(format!(
            "--target must be more than 0 seconds, got {}",
            g(t)
        ));
    }
    if max_scene <= 0.0 {
        die(format!(
            "--max-scene must be more than 0 seconds, got {}",
            g(max_scene)
        ));
    }
    let edl = a.str("edl");
    if highlights != 0 {
        guard_sidecar(
            edl.as_deref().unwrap_or(""),
            &[&input],
            &[sheet.as_deref().unwrap_or("")],
        );
    }
    let meta = probe(&input, Role::Input);
    let pending = dry_run_input_pending(&input);
    let audio_only = !truthy(&meta["video"]);
    let shots_on = a.flag("shots");
    if audio_only {
        if !truthy(&meta["audio"]) {
            die("input has no video or audio stream");
        }
        let picture: Vec<&str> = [("--sheet", sheet.is_some()), ("--shots", shots_on)]
            .iter()
            .filter(|x| x.1)
            .map(|x| x.0)
            .collect();
        if !picture.is_empty() {
            die(format!(
                "{} need{} a video stream; this file is audio-only (input has no video stream). --beats, --audio-peaks, --speech and --highlights measure the sound alone.",
                picture.join(" and "),
                if picture.len() == 1 { "s" } else { "" }
            ));
        }
    }
    let dur = input_length(&meta, &input);
    let cuts = if audio_only || pending {
        vec![0.0]
    } else {
        detect_scenes(
            &input,
            a.float("threshold").unwrap_or(8.0),
            a.float("min_scene").unwrap_or(1.0),
            dur,
            a.float("ratio").unwrap_or(3.0),
        )
    };
    let has_audio = truthy(&meta["audio"]) && !pending;
    let mut bounds = cuts.clone();
    bounds.push(dur);
    let step_s = 0.5;
    let peaks_db = a.flag("audio_peaks");
    let speech = a.flag("speech");
    let need_fine = peaks_db || speech;
    let fine: Option<Vec<f64>> = (need_fine && has_audio).then(|| decode_pcm_mono(&input, 22050));
    let env = match &fine {
        Some(s) => rms_envelope(s, (22050.0 * step_s) as usize),
        None if has_audio => {
            rms_envelope(&decode_pcm_mono(&input, 8000), (8000.0 * step_s) as usize)
        }
        None => vec![],
    };

    let mut scenes: Vec<Value> = vec![];
    for w in bounds.windows(2) {
        let (s, e) = (w[0], w[1]);
        if e - s <= 0.05 {
            continue;
        }
        let seg: &[f64] = if env.is_empty() {
            &[]
        } else {
            let lo = (s / step_s) as usize;
            let hi = (lo + 1).max((e / step_s) as usize);
            let (lo, hi) = (lo.min(env.len()), hi.min(env.len()));
            if lo < hi { &env[lo..hi] } else { &[] }
        };
        let energy = if seg.is_empty() {
            0.0
        } else {
            seg.iter().fold(0.0, |x, y| x + y) / seg.len() as f64
        };
        let peak = seg
            .iter()
            .copied()
            .fold(None, |m: Option<f64>, x| {
                Some(m.map_or(x, |m| if x > m { x } else { m }))
            })
            .unwrap_or(0.0);
        scenes.push(
            json!({"index": scenes.len(), "start": round_to(s, 3), "end": round_to(e, 3),
                           "duration": round_to(e - s, 3), "audio_rms": round_to(energy, 4),
                           "audio_peak": round_to(peak, 4)}),
        );
    }
    let mut peaks: Vec<(f64, f64)> = vec![];
    if !env.is_empty() {
        let thr = if env.len() > 10 {
            let mut sorted = env.clone();
            sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            sorted[(env.len() as f64 * 0.9) as usize]
        } else {
            env.iter()
                .copied()
                .fold(env[0], |m, x| if x > m { x } else { m })
        };
        for (i, &val) in env.iter().enumerate() {
            if val >= thr
                && val > 0.02
                && (i == 0 || env[i - 1] < val)
                && (i == env.len() - 1 || env[i + 1] <= val)
            {
                peaks.push((round_to(i as f64 * step_s, 2), round_to(val, 4)));
            }
        }
        peaks.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        peaks.truncate(20);
        peaks.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    }
    let mut result: Vec<(String, Value)> = vec![
        ("file".into(), json!(input)),
        ("duration".into(), json!(round_to(dur, 3))),
        ("scene_count".into(), json!(scenes.len())),
        ("scenes".into(), json!(scenes)),
        (
            "audio_peaks".into(),
            json!(
                peaks
                    .iter()
                    .map(|(t, r)| json!({"time": t, "rms": r}))
                    .collect::<Vec<_>>()
            ),
        ),
    ];
    if audio_only {
        result.push(("audio_only".into(), json!(true)));
    }
    info(&format!(
        "{} scenes, {} audio peaks over {:.1}s",
        scenes.len(),
        peaks.len(),
        dur
    ));

    if shots_on {
        let shots: Vec<Value> = bounds
            .windows(2)
            .filter(|w| w[1] - w[0] > 0.05)
            .map(|w| shot_flow_label(&input, w[0], w[1]))
            .collect();
        let mut counts: Vec<(String, usize)> = vec![];
        for sh in &shots {
            let l = sh["label"].as_str().unwrap().to_string();
            match counts.iter_mut().find(|c| c.0 == l) {
                Some(c) => c.1 += 1,
                None => counts.push((l, 1)),
            }
        }
        counts.sort();
        info(&format!(
            "--shots: {} shots ({})",
            shots.len(),
            counts
                .iter()
                .map(|(k, v)| format!("{v} {k}"))
                .collect::<Vec<_>>()
                .join(", ")
        ));
        result.push(("shots".into(), json!(shots)));
    }

    let fine_or_decode = |fine: &Option<Vec<f64>>| -> Vec<f64> {
        match fine {
            Some(s) => s.clone(),
            None => decode_pcm_mono(&input, 22050),
        }
    };
    if peaks_db {
        if !has_audio {
            result.push(("audio_peaks_db".into(), json!([])));
            info("--audio-peaks: no audio stream, nothing to measure");
        } else {
            let p = audio_peaks_db(&fine_or_decode(&fine), 22050, 0.25);
            info(&format!("--audio-peaks: {} peaks", p.len()));
            result.push(("audio_peaks_db".into(), json!(p)));
        }
    }
    if speech {
        if !has_audio {
            result.push(("speech".into(), json!([])));
            info("--speech: no audio stream, nothing to measure");
        } else {
            let s = speech_music_ratio(&fine_or_decode(&fine), 22050, SPEECH_STEP_S);
            info(&format!("--speech: {} one-second windows", s.len()));
            result.push(("speech".into(), json!(s)));
        }
    }

    let mut picks: Vec<(f64, f64)> = vec![];
    if highlights != 0 {
        let rank_by = a.str("rank_by").unwrap_or("audio".into());
        let mut ranked: Vec<&Value> = scenes.iter().collect();
        let key = |sc: &Value| -> f64 {
            if rank_by == "duration" {
                sc["duration"].as_f64().unwrap()
            } else {
                sc["audio_rms"].as_f64().unwrap()
            }
        };
        ranked.sort_by(|x, y| {
            key(y)
                .partial_cmp(&key(x))
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(
                    x["start"]
                        .as_f64()
                        .unwrap()
                        .partial_cmp(&y["start"].as_f64().unwrap())
                        .unwrap_or(std::cmp::Ordering::Equal),
                )
        });
        ranked.truncate(highlights.max(0) as usize);
        let mut empty: Vec<(f64, f64)> = vec![];
        let per = match target {
            Some(t) => t / ranked.len().max(1) as f64,
            None => max_scene,
        };
        for sc in &ranked {
            let (start, end, duration) = (
                sc["start"].as_f64().unwrap(),
                sc["end"].as_f64().unwrap(),
                sc["duration"].as_f64().unwrap(),
            );
            let length = duration.min(per).min(max_scene);
            let mut best_s = start;
            if !env.is_empty() && length < duration {
                let mut best = -1.0;
                let win = ((length / step_s) as usize).max(1);
                let latest = end - length;
                let mut starts = vec![start];
                let lo = (start / step_s - 1e-9).ceil() as i64;
                let hi = (latest / step_s + 1e-9).floor() as i64;
                for i in lo..=hi {
                    let t = i as f64 * step_s;
                    if start < t && t <= latest {
                        starts.push(t);
                    }
                }
                for t in starts {
                    let i = (t / step_s + 1e-9) as usize;
                    let val = if i < env.len() {
                        env[i..(i + win).min(env.len())]
                            .iter()
                            .fold(0.0, |s, x| s + x)
                    } else {
                        0.0
                    };
                    if val > best {
                        best = val;
                        best_s = t;
                    }
                }
            }
            let pick_s = (best_s * 100.0 - 1e-6).ceil() as i64 as f64 / 100.0;
            let pick_e = (end.min(pick_s + length) * 100.0 + 1e-6).floor() as i64 as f64 / 100.0;
            if pick_e <= pick_s {
                empty.push((start, end));
                continue;
            }
            picks.push((pick_s, pick_e));
        }
        if !empty.is_empty() && picks.is_empty() {
            die_with(
                "input",
                format!(
                    "--highlights found no range of at least 0.01 s, the precision the ranges are written in (each pick is at most {} s, or its scene is shorter)",
                    g(per.min(max_scene))
                ),
                DieOpts {
                    hint: Some("raise --target (or drop it), or lower --highlights".into()),
                    ..Default::default()
                },
            );
        }
        for (s, e) in &empty {
            note(format!(
                "--highlights: the scene {s:.3}-{e:.3}s holds no range of at least 0.01 s and has no pick"
            ));
        }
        picks.sort_by(|x, y| x.partial_cmp(y).unwrap_or(std::cmp::Ordering::Equal));
        let total = round_to(picks.iter().fold(0.0, |s, (a, b)| s + (b - a)), 2);
        result.push((
            "highlights".into(),
            json!(
                picks
                    .iter()
                    .map(|(s, e)| json!({"start": s, "end": e, "duration": round_to(e - s, 2)}))
                    .collect::<Vec<_>>()
            ),
        ));
        result.push(("highlights_total".into(), json!(total)));
        result.push(("highlights_rank_by".into(), json!(rank_by)));
        info(&format!(
            "proposed {} highlight ranges totalling {total:.1}s",
            picks.len()
        ));
    }

    if let Some(sheet) = &sheet {
        let n = scenes.len();
        let cols = 4.min(n.max(1));
        let rows = n.div_ceil(cols).max(1);
        let tile_w = 1280 / cols / 2 * 2;
        let mut no_timecode = a.flag("no_timecode");
        let filters = ffmpeg_filters();
        if !no_timecode && !filters.is_empty() && !filters.contains("drawtext") {
            no_timecode = true;
            record_fallback(
                "this ffmpeg build has no drawtext filter, so the --sheet has no timecode stamps (the same as --no-timecode)",
                "scenes_sheet_no_drawtext",
                vec![],
            );
            note(
                "--sheet without timecode stamps: this ffmpeg build has no drawtext filter (this ffmpeg build has no drawtext filter: `python3 scripts/_contract.py doctor` lists what it has and how to get a fuller build)",
            );
        }
        let mut stamp = String::new();
        if !no_timecode {
            let font_prefix = default_font_file("DejaVu Sans")
                .map(|f| format!("fontfile={}:", escape_filter_path(&f)))
                .unwrap_or_default();
            stamp = format!(
                ",drawtext=text='%{{pts\\:hms}}':{font_prefix}fontcolor=white:fontsize=h/14:box=1:boxcolor=black@0.55:boxborderw=4:x=6:y=6"
            );
        }
        let lab = bt709_label_filter(&meta)
            .map(|l| format!("{l},"))
            .unwrap_or_default();
        let square = square_pixels(&meta["video"]);
        let square = if square.is_empty() {
            square
        } else {
            format!("{square},")
        };
        let thumb = format!("{lab}{square}scale={tile_w}:-2{stamp}");
        let (pre, head) = seek_args(&input, 0.0, None);
        let starts: Vec<f64> = scenes
            .iter()
            .map(|s| s["start"].as_f64().unwrap())
            .collect();
        let graph = sheet_graph(
            &starts,
            &format!("[0:{PROBED_VIDEO}]{head}"),
            &thumb,
            &format!("tile={cols}x{rows}:padding=2:margin=2:color=0x202020"),
        );
        let mut cmd = ffmpeg_base();
        cmd.extend(pre);
        cmd.extend(
            [
                "-i",
                &input,
                "-filter_complex",
                &graph,
                "-map",
                "[sheet]",
                "-an",
                "-frames:v",
                "1",
                "-fps_mode",
                "vfr",
                "-update",
                "1",
                sheet,
            ]
            .iter()
            .map(|s| s.to_string()),
        );
        run_ffmpeg(cmd, true);
        info(&format!("wrote {sheet}"));
        result.push(("sheet".into(), json!(sheet)));
    }

    if highlights != 0
        && let Some(edl) = &edl
    {
        if !st().dry_run {
            let text: String = picks
                .iter()
                .map(|(s, e)| format!("{s:.2}-{e:.2}\n"))
                .collect();
            write_sidecar(edl, &text);
        }
        info(&format!("wrote {edl}"));
    }

    if st().json {
        emit_none(result);
    } else {
        print_json(&Value::Object(result.into_iter().collect()));
    }
}
