//! What the tools that draw a layer over a picture share (graphics, overlay): where the layer
//! landed, measured from the run's own graph (_common.placement); the source's alpha, measured
//! and checked after a run that does not keep it (_common.alpha, without --keep-alpha's alpha
//! lines); a VP9 layer's alpha decoder; the platform safe margins in pixels; the base chain a
//! converted layer is overlaid on; and the AAC copy a drawing stage keeps.

use crate::decision::{aac_args, cfr_filter, truthy};
use crate::probe::{Role, probe};
use crate::runner::{capture_plain, guard_input_names, limit_for, refuse_url_media, require_tool};
use crate::state::{DieOpts, die_with, note, st, warn};
use serde_json::{Map, Value, json};

fn video(meta: &Value) -> &Value {
    &meta["video"]
}

/// layer_base_chain(meta): an untagged picture's BT.709 label and limited range, for a picture
/// that converted RGB layers are overlaid on.
pub fn layer_base_chain(meta: &Value) -> String {
    if crate::color::rgb_chain_to_bt709(meta, "yuva420p").is_empty() {
        return String::new();
    }
    crate::color::label_chain(meta, meta) + &crate::color::range_chain(meta, meta)
}

/// kept_audio_args(meta, output, stream): AAC copied into a container that holds it.
pub fn kept_audio_args(meta: &Value, output: &str, stream: i128) -> Vec<String> {
    let tracks: Vec<Value> = match meta["audio_streams"].as_array() {
        Some(a) if !a.is_empty() => a.clone(),
        _ => vec![if meta["audio"].is_object() {
            meta["audio"].clone()
        } else {
            json!({})
        }],
    };
    let track = if 0 <= stream && (stream as usize) < tracks.len() {
        tracks[stream as usize].clone()
    } else {
        json!({})
    };
    let ext = crate::runner::ext_of(output).to_lowercase();
    if track["codec"] == "aac" && [".mp4", ".mov", ".m4v", ".mkv"].contains(&ext.as_str()) {
        vec!["-c:a".into(), "copy".into()]
    } else {
        aac_args()
    }
}

/// _platforms.safe_margins_px(name, w, h): (top, bottom, left, right) in whole pixels.
pub fn safe_margins_px(name: &str, w: i64, h: i64) -> (i64, i64, i64, i64) {
    let (_, s) = crate::platforms::frame_and_safe(name).unwrap();
    let r = |f: f64, n: i64| (f * n as f64).round_ties_even() as i64;
    (r(s.top, h), r(s.bottom, h), r(s.left, w), r(s.right, w))
}

// ---- placement (#547) -------------------------------------------------------------------------

const SLACK: u8 = 8;

fn render(
    rest: &[String],
    colour: &str,
    w: usize,
    h: usize,
    pix: Option<&str>,
    times: &[f64],
) -> Option<Vec<u8>> {
    let mut when = String::new();
    for (k, t) in times.iter().enumerate() {
        when += &format!("if(eq(N,{k}),{t:.6},");
    }
    when += "0";
    when += &")".repeat(times.len());
    let src = format!(
        "color=c={colour}:s={w}x{h}:r=1:d={}{},settb=AVTB,setpts='({when})/TB'",
        times.len(),
        pix.map(|p| format!(",format={p}")).unwrap_or_default()
    );
    let mut cmd: Vec<String> = vec![
        require_tool("ffmpeg"),
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
        "-nostdin".into(),
        "-filter_threads".into(),
        "1".into(),
        "-copyts".into(),
        "-f".into(),
        "lavfi".into(),
        "-i".into(),
        src,
    ];
    cmd.extend(rest.iter().cloned());
    refuse_url_media(&cmd);
    let cmd = guard_input_names(cmd);
    let limit = limit_for(&cmd);
    let Some(out) = capture_plain(&cmd, limit, false) else {
        crate::runner::timed_out(&cmd, limit.unwrap_or(0.0))
    };
    (out.code == 0 && out.raw.len() == times.len() * w * h).then_some(out.raw)
}

fn bbox(drawn: &[bool], w: usize, h: usize) -> Option<(usize, usize, usize, usize)> {
    let (mut left, mut right, mut top, mut bottom) = (w, None::<usize>, None::<usize>, 0);
    for r in 0..h {
        let row = &drawn[r * w..(r + 1) * w];
        if let Some(first) = row.iter().position(|d| *d) {
            let last = row.iter().rposition(|d| *d).unwrap();
            left = left.min(first);
            right = Some(right.map_or(last, |x| x.max(last)));
            top.get_or_insert(r);
            bottom = r;
        }
    }
    let top = top?;
    let right = right?;
    Some((left, top, right - left + 1, bottom - top + 1))
}

/// measure_placement(cmd, meta, out_video, times): the box of what `cmd` drew.
pub fn measure_placement(cmd: &[String], meta: &Value, out_video: &Value, times: &[f64]) -> Value {
    let w = out_video["width"].as_i64().unwrap_or(0).max(0) as usize;
    let h = out_video["height"].as_i64().unwrap_or(0).max(0) as usize;
    let mut ts: Vec<f64> = times.iter().map(|t| crate::round_to(*t, 6)).collect();
    ts.sort_by(|a, b| a.partial_cmp(b).unwrap());
    ts.dedup();
    let graph_at = cmd
        .iter()
        .position(|a| a == "-filter_complex" || a == "-vf")
        .unwrap_or(0);
    let mut reason = "no frame size, instant or filter graph to measure".to_string();
    let mut found = None;
    if w > 0 && h > 0 && !ts.is_empty() && graph_at > 0 && cmd.iter().any(|a| a == "-i") {
        let first = cmd.iter().position(|a| a == "-i").unwrap();
        let last = (0..graph_at).filter(|k| cmd[*k] == "-i").max().unwrap();
        let mut graph = cmd[graph_at + 1].clone();
        let conform = cfr_filter(meta, None);
        if !conform.is_empty() {
            graph = graph
                .replace(&format!("[0:v]{conform}[cfrin];"), "")
                .replace("[cfrin]", "[0:v]")
                .replace(&format!(",{conform}"), "")
                .replace(&format!("{conform},"), "");
        }
        let mapped;
        if cmd[graph_at] == "-filter_complex" {
            let m = (graph_at..cmd.len()).find(|k| cmd[*k] == "-map").unwrap();
            graph = format!("{graph};{}format=gray[mgray]", cmd[m + 1]);
            mapped = "[mgray]".to_string();
        } else {
            graph = format!("{graph},format=gray");
            mapped = "0:v:0".to_string();
        }
        let mut rest: Vec<String> = cmd[first + 2..last + 2].to_vec();
        rest.extend([
            cmd[graph_at].clone(),
            graph,
            "-map".into(),
            mapped,
            "-fps_mode".into(),
            "passthrough".into(),
            "-frames:v".into(),
            ts.len().to_string(),
            "-f".into(),
            "rawvideo".into(),
            "-".into(),
        ]);
        let pix = video(meta)["pix_fmt"].as_str().filter(|p| !p.is_empty());
        let dark = render(&rest, "black", w, h, pix, &ts);
        let light = render(&rest, "white", w, h, pix, &ts);
        reason = format!(
            "ffmpeg did not give {} frame(s) of {w}x{h} from the filter graph",
            ts.len()
        );
        if let (Some(dark), Some(light)) = (dark, light) {
            let lo = dark
                .iter()
                .min()
                .copied()
                .unwrap_or(0)
                .saturating_add(SLACK);
            let hi = light
                .iter()
                .max()
                .copied()
                .unwrap_or(255)
                .saturating_sub(SLACK);
            let size = w * h;
            let mut drawn = vec![false; size];
            for k in 0..ts.len() {
                for p in 0..size {
                    let still = dark[k * size + p] <= lo && light[k * size + p] >= hi;
                    if !still {
                        drawn[p] = true;
                    }
                }
            }
            found = bbox(&drawn, w, h);
            reason = "nothing of the layer is in the frame at the sampled instants".into();
        }
    }
    let Some((x, y, bw, bh)) = found else {
        note(format!("placement: not measured: {reason}"));
        return json!({"measured": false, "reason": reason});
    };
    let mut edges = vec![];
    for (n, on) in [
        ("left", x == 0),
        ("right", x + bw == w),
        ("top", y == 0),
        ("bottom", y + bh == h),
    ] {
        if on {
            edges.push(n);
        }
    }
    json!({"measured": true, "x": x, "y": y, "width": bw, "height": bh, "frame_width": w,
           "frame_height": h, "touches_edge": edges, "samples": ts.len()})
}

// ---- alpha (without --keep-alpha) -------------------------------------------------------------

const ALPHA_TOLERANCE: f64 = 2.0;
const OPAQUE: f64 = 254.5;

fn alpha_pix(pix: &str) -> bool {
    [
        "yuva", "gbrap", "rgba", "bgra", "argb", "abgr", "rgba64", "bgra64",
    ]
    .iter()
    .any(|p| pix.starts_with(p))
        || (pix.starts_with("ya") && pix[2..].starts_with(|c: char| c.is_ascii_digit()))
}

fn ffmpeg_decoders() -> std::collections::HashSet<String> {
    let tool = if st().dry_run { "ffprobe" } else { "ffmpeg" };
    let mut names = std::collections::HashSet::new();
    let Some(exe) = crate::runner::which(tool) else {
        return names;
    };
    let Some(out) = capture_plain(
        &[exe, "-hide_banner".into(), "-decoders".into()],
        Some(crate::runner::probe_limit()),
        false,
    ) else {
        return names;
    };
    for line in out.stdout.lines() {
        let t = line.trim_start();
        let b = t.as_bytes();
        if b.len() > 7
            && b"VAS".contains(&b[0])
            && b[1..6]
                .iter()
                .all(|c| *c == b'.' || c.is_ascii_alphanumeric() || *c == b'_')
            && (b[6] == b' ' || b[6] == b'\t')
            && let Some(name) = t[6..].split_whitespace().next()
        {
            names.insert(name.to_string());
        }
    }
    names
}

fn libvpx_vp9_decoder() -> bool {
    let d = ffmpeg_decoders();
    d.is_empty() || d.contains("libvpx-vp9")
}

fn vp9_alpha_tagged(path: &str) -> bool {
    let cmd = vec![
        require_tool("ffprobe"),
        "-v".into(),
        "error".into(),
        "-select_streams".into(),
        "v:0".into(),
        "-show_entries".into(),
        "stream=codec_name:stream_tags".into(),
        "-of".into(),
        "json".into(),
        path.to_string(),
    ];
    let Some(out) = capture_plain(&cmd, Some(crate::runner::probe_limit()), false) else {
        return false;
    };
    let Ok(doc) = serde_json::from_str::<Value>(if out.stdout.is_empty() {
        "{}"
    } else {
        &out.stdout
    }) else {
        return false;
    };
    let s = &doc["streams"][0];
    s["codec_name"] == "vp9"
        && s["tags"].as_object().is_some_and(|t| {
            t.iter().any(|(k, v)| {
                k.to_lowercase() == "alpha_mode" && crate::py::py_str(v).trim() == "1"
            })
        })
}

/// alpha.has_alpha_plane(meta, path)
pub fn has_alpha_plane(meta: &Value, path: &str) -> bool {
    let v = video(meta);
    let pix = v["pix_fmt"].as_str().unwrap_or("");
    alpha_pix(pix) || pix == "pal8" || (v["codec"] == "vp9" && vp9_alpha_tagged(path))
}

fn no_vp9_decoder(path: &str) -> ! {
    die_with(
        "missing_tool",
        format!(
            "{path} is VP9 with an alpha layer, and this ffmpeg build has no libvpx-vp9 decoder to read it (FFmpeg's own VP9 decoder drops the alpha)"
        ),
        DieOpts {
            hint: Some(
                "use an ffmpeg built with libvpx, or a ProRes 4444 / qtrle / PNG source".into(),
            ),
            reason: Some("decoder_missing".into()),
            details: Some(json!({"name": "libvpx-vp9"})),
            ..Default::default()
        },
    )
}

/// alpha.decoder_args_for(meta, path): libvpx-vp9 for a VP9 stream with an alpha layer.
pub fn decoder_args_for(meta: &Value, path: &str) -> Vec<String> {
    if video(meta)["codec"] != "vp9" || !vp9_alpha_tagged(path) {
        return vec![];
    }
    if !libvpx_vp9_decoder() {
        no_vp9_decoder(path);
    }
    vec!["-c:v".into(), "libvpx-vp9".into()]
}

/// The alpha of every decoded frame: (mean, min, per_frame), None when no frame decodes.
fn alpha_stats(path: &str, codec: Option<&str>) -> Option<Value> {
    let mut cmd = vec![
        require_tool("ffmpeg"),
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
        "-nostdin".into(),
    ];
    if codec == Some("vp9") && libvpx_vp9_decoder() {
        cmd.extend(["-c:v".into(), "libvpx-vp9".into()]);
    }
    cmd.extend([
        "-i".into(),
        path.to_string(),
        "-map".into(),
        "0:v:0".into(),
        "-vf".into(),
        "format=rgba,alphaextract,scale=64:36:flags=area,format=gray".into(),
        "-f".into(),
        "rawvideo".into(),
        "-".into(),
    ]);
    refuse_url_media(&cmd);
    let cmd = guard_input_names(cmd);
    let limit = limit_for(&cmd);
    let Some(out) = capture_plain(&cmd, limit, false) else {
        crate::runner::timed_out(&cmd, limit.unwrap_or(0.0))
    };
    let size = 64 * 36;
    let frames: Vec<f64> = out
        .raw
        .chunks_exact(size)
        .map(|c| c.iter().map(|b| *b as u64).sum::<u64>() as f64 / size as f64)
        .collect();
    if out.code != 0 || frames.is_empty() {
        return None;
    }
    let mean = frames.iter().sum::<f64>() / frames.len() as f64;
    let min = frames.iter().copied().fold(f64::INFINITY, f64::min);
    Some(json!({"mean": mean, "min": min, "frames": frames.len(), "per_frame": frames}))
}

/// alpha.source_alpha(args, meta, path) without --keep-alpha: the source's alpha measured before
/// the run, when it stores one and this is not a dry run.
pub fn source_alpha(meta: &Value, path: &str) -> Option<Value> {
    if st().dry_run && crate::analysis::dry_run_input_pending(path) {
        return None;
    }
    let plane = has_alpha_plane(meta, path);
    let codec = video(meta)["codec"].as_str().map(str::to_string);
    if plane && codec.as_deref() == Some("vp9") && !libvpx_vp9_decoder() {
        no_vp9_decoder(path);
    }
    if !plane || st().dry_run {
        return None;
    }
    Some(alpha_stats(path, codec.as_deref()).unwrap_or_else(|| json!({"unmeasured": true})))
}

fn sum_f(v: &[f64]) -> f64 {
    v.iter().sum()
}

fn rounded(st: &Value) -> Value {
    if st.is_null() {
        return Value::Null;
    }
    json!({"mean": crate::round_to(st["mean"].as_f64().unwrap(), 2),
           "min": crate::round_to(st["min"].as_f64().unwrap(), 2), "frames": st["frames"]})
}

fn per_frame(st: &Value) -> Vec<f64> {
    st["per_frame"]
        .as_array()
        .map(|a| a.iter().filter_map(Value::as_f64).collect())
        .unwrap_or_default()
}

fn alpha_compare(written: &Value, source: &Value) -> Value {
    if written.is_null() || source.is_null() {
        return json!({"ok": false, "paired": null, "worst_delta": null, "worst_frame": null});
    }
    let (w, s) = (per_frame(written), per_frame(source));
    if !w.is_empty() && w.len() == s.len() {
        let deltas: Vec<f64> = w.iter().zip(&s).map(|(a, b)| (a - b).abs()).collect();
        let mut worst = 0;
        for (i, d) in deltas.iter().enumerate() {
            if *d > deltas[worst] {
                worst = i;
            }
        }
        return json!({"ok": deltas[worst] <= ALPHA_TOLERANCE, "paired": true,
                      "worst_delta": crate::round_to(deltas[worst], 2), "worst_frame": worst});
    }
    let f = |v: &Value, k: &str| v[k].as_f64().unwrap_or(0.0);
    let delta = (f(written, "mean") - f(source, "mean"))
        .abs()
        .max((f(written, "min") - f(source, "min")).abs());
    let _ = sum_f;
    json!({"ok": delta <= ALPHA_TOLERANCE, "paired": false, "worst_delta": crate::round_to(delta, 2), "worst_frame": null})
}

fn uses_alpha(src: &Option<Value>) -> bool {
    match src {
        None => false,
        Some(s) => truthy(&s["unmeasured"]) || s["min"].as_f64().unwrap_or(255.0) < OPAQUE,
    }
}

/// alpha.report(args, None, src, output, extra, composite) of a run without --keep-alpha: the
/// `alpha` step when the source's alpha is used.
pub fn alpha_report(
    drop_alpha: bool,
    src: &Option<Value>,
    output: &str,
    extra: &mut Vec<(String, Value)>,
) {
    if !uses_alpha(src) || output.is_empty() || st().dry_run {
        return;
    }
    if drop_alpha {
        note("the source's alpha channel was dropped (--drop-alpha): the output is opaque");
        extra.push(("alpha_dropped".into(), json!(true)));
        return;
    }
    let source = src.clone().unwrap();
    let unmeasured = truthy(&source["unmeasured"]);
    let source = if unmeasured { Value::Null } else { source };
    let out_meta = probe(output, Role::Output);
    let codec = video(&out_meta)["codec"].clone();
    let plane = has_alpha_plane(&out_meta, output);
    let line = json!({"codec": codec, "pix_fmt": video(&out_meta)["pix_fmt"].clone(), "alpha_plane": plane});
    let written = if plane {
        alpha_stats(output, codec.as_str()).unwrap_or(Value::Null)
    } else {
        Value::Null
    };
    let cmp = if !written.is_null() {
        alpha_compare(&written, &source)
    } else {
        json!({"ok": false, "paired": null, "worst_delta": null, "worst_frame": null})
    };
    let ok = cmp["ok"] == true;
    let mut step = Map::new();
    step.insert("step".into(), json!("alpha"));
    step.insert("property".into(), json!("alpha_mean"));
    step.insert("ok".into(), json!(ok));
    step.insert("comparison".into(), cmp);
    step.insert("tolerance".into(), json!(ALPHA_TOLERANCE));
    step.insert(
        "expected".into(),
        if source.is_null() {
            Value::Null
        } else {
            json!(crate::round_to(source["mean"].as_f64().unwrap(), 2))
        },
    );
    step.insert(
        "measured".into(),
        if written.is_null() {
            json!(255.0)
        } else {
            json!(crate::round_to(written["mean"].as_f64().unwrap(), 2))
        },
    );
    step.insert(
        "frames".into(),
        json!({"expected": rounded(&source), "measured": rounded(&written)}),
    );
    step.insert("written".into(), line);
    step.insert("provenance".into(), json!("input_premeasurement"));
    if !ok {
        step.insert(
            "reason".into(),
            json!(if unmeasured && plane {
                "source_alpha_unmeasured"
            } else {
                "alpha_dropped"
            }),
        );
        step.insert("attribution".into(), json!("artifact"));
        step.insert(
            "hint".into(),
            json!("pass --keep-alpha to write an alpha line, or --drop-alpha when an opaque output is wanted"),
        );
    }
    match extra.iter_mut().find(|(k, _)| k == "verification") {
        Some((_, Value::Array(a))) => a.push(Value::Object(step)),
        _ => extra.push(("verification".into(), json!([Value::Object(step)]))),
    }
    if !ok {
        extra.push(("alpha_dropped".into(), json!(true)));
        warn(
            "the source has an alpha channel and this output does not keep it: pass --keep-alpha to keep it, or --drop-alpha when an opaque output is wanted",
            "alpha_dropped",
            vec![],
        );
    }
}

/// window_expr(start, end, meta, half_open), ending the run as Python does where frame_window()'s
/// math.floor/math.ceil meets a bound past a float (OverflowError: an --end of 1e308 times the
/// frame rate is infinity).
pub fn window_expr_checked(
    start: Option<f64>,
    end: Option<f64>,
    meta: &Value,
    half_open: bool,
) -> String {
    let rate = crate::decision::frame_rate(meta);
    if rate != 0.0 && !truthy(&video(meta)["variable_frame_rate_suspected"]) {
        let v0 = crate::decision::stream_starts(meta).0;
        for t in [start, end].into_iter().flatten() {
            let x = (t - v0) * rate;
            if x.is_nan() {
                crate::state::py_crash("ValueError: cannot convert float NaN to integer");
            }
            if x.is_infinite() {
                crate::state::py_crash("OverflowError: cannot convert float infinity to integer");
            }
        }
    }
    crate::decision::window_expr(start, end, meta, half_open)
}
