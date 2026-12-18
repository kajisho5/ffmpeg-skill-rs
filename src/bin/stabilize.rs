//! stabilize: a port of ffmpeg-skill's stabilize.py. vid.stab in two passes: vidstabdetect
//! writes the camera's motion to a transforms file in a private temp directory (a measurement, run
//! under --dry-run too), vidstabtransform smooths it and re-renders the frames (optzoom off, so
//! --zoom is the only zoom). Both passes see an even frame (an odd one scaled, recorded as a
//! fallback) and YUV (an RGB source converted with the encoder line's matrix, or to yuv444p).
//! tests/compare.py runs both on the same inputs and compares the results.
//!
//! Not ported yet (refused, exit 2): --plan, --hw, and the environment variables listed in
//! runner::refuse_env.

use ffskill::analysis::{PROBED_VIDEO, dry_run_input_pending, run_analysis};
use ffskill::args::{Opt, Ty, Val, apply_common, choice, common, opt, parse};
use ffskill::decision::{
    X264_PRESETS, aac_args, cfr_args, default_output, escape_filter_path, fmt_secs, is_rgb,
    line_matrix_filter, truthy, video_args, with_cfr,
};
use ffskill::emit::{emit, result_video};
use ffskill::probe::{Role, probe};
use ffskill::py::{g, py_str};
use ffskill::runner::{
    classify_ffmpeg_failure, ffmpeg_base, make_temp_dir, probed_maps, refuse_env, remove_temp_dir,
    require_filter, require_tool, run_keeping_subtitles,
};
use ffskill::state::{DieOpts, die, die_with, info, note, record_fallback};
use serde_json::json;

const TOOL: &str = "stabilize";
const EVEN_SCALE: &str = "scale=trunc(iw/2)*2:trunc(ih/2)*2";

fn options() -> Vec<Opt> {
    let mut o = vec![
        opt(&["-o", "--output"], "output", Ty::Str, "", Val::None),
        opt(
            &["--strength", "--shakiness"],
            "shakiness",
            Ty::Int,
            "the amount of shake to correct, the strength: 1 (barely shaky) .. 10 (very shaky), default 5",
            Val::Int(5),
        ),
        opt(
            &["--smoothing"],
            "smoothing",
            Ty::Int,
            "frames of camera-path smoothing on each side, default 15",
            Val::Int(15),
        ),
        opt(
            &["--zoom"],
            "zoom",
            Ty::Float,
            "percent to zoom in to hide stabilization edges, 0..100 (default 0)",
            Val::Float(0.0),
        ),
        choice(&["--crop"], "crop", &["keep", "black"], "keep"),
        opt(&["--tripod"], "tripod", Ty::Flag, "", Val::Bool(false)),
        choice(&["--preset"], "preset", &X264_PRESETS, "medium"),
    ];
    o.extend(common(18));
    o
}

fn main() {
    refuse_env(TOOL);
    let opts = options();
    let mut a = parse(TOOL, &opts);
    a.vals.insert("crf", Val::Int(18));
    apply_common(TOOL, &opts, &mut a);
    let crf = a.int("crf").unwrap_or(18) as i64;
    let preset = a.str("preset").unwrap();
    let shakiness = a.int("shakiness").unwrap_or(5);
    let smoothing = a.int("smoothing").unwrap_or(15);
    let zoom = a.float("zoom").unwrap_or(0.0);
    let tripod = a.flag("tripod");

    if !(1..=10).contains(&shakiness) {
        die(format!("--shakiness must be 1..10, got {shakiness}"));
    }
    if !(0..=1000).contains(&smoothing) {
        die(format!("--smoothing must be 0..1000, got {smoothing}"));
    }

    let meta = probe(&a.input, Role::Input);
    if !truthy(&meta["video"]) {
        die("input has no video stream");
    }
    for name in ["vidstabdetect", "vidstabtransform"] {
        require_filter(name, "stabilizing (vid.stab)");
    }
    let has_audio = truthy(&meta["audio"]);
    let output = a
        .str("output")
        .filter(|o| !o.is_empty())
        .unwrap_or_else(|| default_output(&a.input, "stab"));

    let tmp = make_temp_dir("ffmpeg-skill-vidstab-");
    let trf = format!("{tmp}/transforms.trf");
    let trf_arg = escape_filter_path(&trf);
    let ffmpeg = require_tool("ffmpeg");
    let v = &meta["video"];
    let (mut w, mut h) = (
        v["width"].as_i64().unwrap_or(0),
        v["height"].as_i64().unwrap_or(0),
    );
    if (v["rotation"].as_f64().unwrap_or(0.0) as i64).rem_euclid(180) == 90 {
        (w, h) = (h, w);
    }
    let even = if w % 2 != 0 || h % 2 != 0 {
        format!("{EVEN_SCALE},")
    } else {
        String::new()
    };
    if !even.is_empty() {
        record_fallback(
            "source has odd dimensions; scaling to even before stabilizing (vid.stab needs it)",
            "odd_dimensions_scaled_even",
            vec![("output", json!(output)), ("scale", json!(EVEN_SCALE))],
        );
    }
    let (mut to_yuv, mut to_yuv_pass2) = (String::new(), String::new());
    if is_rgb(&meta) {
        let conv = line_matrix_filter(&meta);
        to_yuv = format!(
            "{},",
            conv.clone().unwrap_or_else(|| "format=yuv444p".into())
        );
        to_yuv_pass2 = if conv.is_some() {
            String::new()
        } else {
            to_yuv.clone()
        };
        note(format!(
            "the source is RGB ({}), which vid.stab does not take: both passes stabilize a YUV 4:4:4 copy of it, and the output's pixel format is the encoder line's (probe.video.pix_fmt)",
            py_str(&v["pix_fmt"])
        ));
    }
    let mut detect_vf =
        format!("{to_yuv}{even}vidstabdetect=shakiness={shakiness}:result={trf_arg}");
    if tripod {
        detect_vf += ":tripod=1";
    }
    let detect_cmd: Vec<String> = [
        ffmpeg.as_str(),
        "-hide_banner",
        "-loglevel",
        "error",
        "-nostdin",
        "-y",
        "-i",
        &a.input,
        "-map",
        &format!("0:{PROBED_VIDEO}"),
        "-vf",
        &detect_vf,
        "-f",
        "null",
        "-",
    ]
    .map(String::from)
    .to_vec();
    if !dry_run_input_pending(&a.input) {
        let proc = run_analysis(detect_cmd, false, true);
        if proc.code != 0 {
            let err = proc.stderr.trim();
            let n = err.chars().count();
            let tail: String = err.chars().skip(n.saturating_sub(1500)).collect();
            let mut opts = DieOpts::default();
            if let Some((reason, hint, details)) = classify_ffmpeg_failure(&proc.stderr) {
                opts.hint = Some(hint);
                opts.reason = Some(reason);
                opts.details = Some(details);
            }
            die_with(
                "ffmpeg",
                format!("stabilization analysis (pass 1) failed:\n{tail}"),
                opts,
            );
        }
    }

    let crop_mode = if a.str("crop").as_deref() == Some("black") {
        1
    } else {
        0
    };
    let mut transform_vf = format!(
        "{to_yuv_pass2}{even}vidstabtransform=input={trf_arg}:smoothing={smoothing}:crop={crop_mode}:zoom={}:optzoom=0",
        g(zoom)
    );
    if tripod {
        transform_vf += ":tripod=1";
    }
    let mut cmd = ffmpeg_base();
    cmd.extend(["-i".into(), a.input.clone()]);
    cmd.extend(probed_maps(&meta));
    cmd.extend(["-vf".into(), with_cfr(&transform_vf, &meta, None)]);
    cmd.extend(video_args(&meta, crf, &preset));
    cmd.extend(cfr_args(&meta, None));
    if has_audio {
        cmd.extend(aac_args());
    } else {
        cmd.push("-an".into());
    }
    let dropped = run_keeping_subtitles(cmd, &output);
    remove_temp_dir(&tmp);

    let result = probe(&output, Role::Output);
    let v = result_video(&result);
    info(&format!(
        "wrote {output} ({}, {}x{})",
        fmt_secs(result["duration"].as_f64()),
        py_str(&v["width"]),
        py_str(&v["height"])
    ));
    emit(
        &output,
        vec![("dropped_non_av_streams".into(), json!(dropped))],
    );
}
