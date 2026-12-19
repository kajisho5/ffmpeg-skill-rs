//! crop: a port of ffmpeg-skill's crop.py, an alias of fit.py --rect: one exact pixel rectangle
//! of the displayed frame (a non-square-pixel source squared first), --width/--height even and the
//! box inside the frame (refused, never rounded), an odd --x/--y taken as given (crop's exact=1),
//! centred when --x/--y are left out; a VFR source (or --fps) conformed, subtitle and data streams
//! kept where the container takes them. tests/compare.py runs both on the same inputs.
//!
//! Not ported yet (refused, exit 2): --plan, --hw, a centred --rect whose width or height has more
//! than 30 digits (Python prints the centred corner as an exact big integer), and the environment
//! variables listed in runner::refuse_env.

use ffskill::analysis::{display_size, square_pixels, square_pixels_note};
use ffskill::args::{Opt, Ty, Val, apply_common, choice, common, opt, parse};
use ffskill::decision::{
    X264_PRESETS, aac_args, cfr_args, default_output, fmt_secs, truthy, video_args, with_cfr,
};
use ffskill::emit::{emit, result_video};
use ffskill::probe::{Role, probe};
use ffskill::py::{py_str, repr};
use ffskill::runner::{ffmpeg_base, probed_maps, refuse_env, run_keeping_subtitles};
use ffskill::state::{die, info, not_ported, note};
use serde_json::json;

const TOOL: &str = "crop";

fn options() -> Vec<Opt> {
    let mut o = vec![
        opt(&["-o", "--output"], "output", Ty::Str, "", Val::None),
        opt(&["--rect"], "rect", Ty::Str, "", Val::None),
        opt(
            &["--x"],
            "x",
            Ty::Int,
            "left edge of the crop rectangle, in source pixels (with --y; both left out: centred)",
            Val::None,
        ),
        opt(
            &["--y"],
            "y",
            Ty::Int,
            "top edge of the crop rectangle, in source pixels",
            Val::None,
        ),
        opt(
            &["--width"],
            "width",
            Ty::Int,
            "crop width in px (must be even); a size WxH is --width W --height H",
            Val::None,
        ),
        opt(
            &["--height"],
            "height",
            Ty::Int,
            "crop height in px (must be even)",
            Val::None,
        ),
        opt(&["--center"], "center", Ty::Flag, "", Val::Bool(false)),
        choice(&["--preset"], "preset", &X264_PRESETS, "medium"),
        opt(
            &["--fps"],
            "fps",
            Ty::Fps,
            "force a constant output frame rate (recommended for VFR sources)",
            Val::None,
        ),
    ];
    o.extend(common(18));
    o
}

/// A whole number as (value, the text Python's int prints): past 30 digits the value is held at
/// 10^30 (keeping its parity), which every comparison with a frame's size reads the same.
type Num = (i128, String);

fn big(digits: &str) -> Num {
    let d = digits.trim_start_matches('0');
    let text = if d.is_empty() { "0" } else { d };
    let v = if text.len() > 30 {
        10i128.pow(30) + i128::from(text.ends_with(['1', '3', '5', '7', '9']))
    } else {
        text.parse().unwrap()
    };
    (v, text.to_string())
}

/// re.fullmatch(r"\d+:\d+(:\d+:\d+)?", s)
fn rect_numbers(s: &str) -> Option<Vec<Num>> {
    let parts: Vec<&str> = s.split(':').collect();
    if !(parts.len() == 2 || parts.len() == 4)
        || parts
            .iter()
            .any(|p| p.is_empty() || !p.chars().all(|c| c.is_ascii_digit()))
    {
        return None;
    }
    Some(parts.iter().map(|p| big(p)).collect())
}

fn shown(v: &Option<Num>) -> String {
    v.as_ref().map(|n| n.1.clone()).unwrap_or("None".into())
}

fn main() {
    refuse_env(TOOL);
    let opts = options();
    let mut a = parse(TOOL, &opts);
    a.vals.insert("crf", Val::Int(18));
    apply_common(TOOL, &opts, &mut a);
    let crf = a.int("crf").unwrap_or(18) as i64;
    let preset = a.str("preset").unwrap();
    let fps = a.rate("fps");
    let num = |d: &str| a.int(d).map(|v| (v, v.to_string()));
    let (mut x, mut y, mut w, mut h) = (num("x"), num("y"), num("width"), num("height"));
    if let Some(rect) = a.str("rect") {
        let nums = rect_numbers(&rect);
        if nums.is_none() || x.is_some() || y.is_some() || w.is_some() || h.is_some() {
            die(format!(
                "give the box as --rect W:H:X:Y or W:H (centred), or as --width --height [--x --y], got {}",
                repr(&rect)
            ));
        }
        let mut it = nums.unwrap().into_iter();
        w = it.next();
        h = it.next();
        x = it.next();
        y = it.next();
    }
    let center = a.flag("center");
    if w.is_none() || h.is_none() || x.is_none() != y.is_none() || (center && x.is_some()) {
        die(
            "give the box as --width W --height H, with --x X --y Y for its corner or neither (centred), or as --rect W:H:X:Y",
        );
    }
    // fit.crop_rect()
    if x.as_ref().map_or(0, |n| n.0) < 0 || y.as_ref().map_or(0, |n| n.0) < 0 {
        die(format!(
            "--x/--y must be >= 0, got x={} y={}",
            shown(&x),
            shown(&y)
        ));
    }
    let ((wv, ws), (hv, hs)) = (w.unwrap(), h.unwrap());
    if wv <= 0 || hv <= 0 {
        die(format!(
            "--width/--height must be > 0, got width={ws} height={hs}"
        ));
    }
    if wv % 2 != 0 || hv % 2 != 0 {
        die(format!(
            "--width/--height must be even (4:2:0 chroma), got width={ws} height={hs}"
        ));
    }
    let meta = probe(&a.input, Role::Input);
    if !truthy(&meta["video"]) {
        die("input has no video stream");
    }
    let (sw, sh) = display_size(&meta["video"]);
    let (sw, sh) = (sw as i128, sh as i128);
    let ((xv, xs), (yv, ys)) = match (x, y) {
        (Some(x), Some(y)) => (x, y),
        _ => {
            if ws.len() > 30 || hs.len() > 30 {
                not_ported(TOOL, "a centred box of more than 30 digits");
            }
            let (cx, cy) = ((sw - wv).div_euclid(2), (sh - hv).div_euclid(2));
            ((cx, cx.to_string()), (cy, cy.to_string()))
        }
    };
    if xv < 0 || yv < 0 || xv + wv > sw || yv + hv > sh {
        die(format!(
            "crop rectangle ({xs},{ys},{ws}x{hs}) exceeds the source frame ({sw}x{sh})"
        ));
    }
    let output = a
        .str("output")
        .filter(|o| !o.is_empty())
        .unwrap_or_else(|| default_output(&a.input, "crop"));
    let mut vf = vec![
        format!("crop={wv}:{hv}:{xv}:{yv}:exact=1"),
        "setsar=1".into(),
    ];
    let square = square_pixels(&meta["video"]);
    if !square.is_empty() {
        vf.insert(0, square);
        if let Some(n) = square_pixels_note(&meta["video"], "the input") {
            note(n);
        }
    }
    let mut cmd = ffmpeg_base();
    cmd.extend(["-i".into(), a.input.clone()]);
    cmd.extend(probed_maps(&meta));
    cmd.extend(["-vf".into(), with_cfr(&vf.join(","), &meta, fps.as_ref())]);
    cmd.extend(video_args(&meta, crf, &preset));
    cmd.extend(cfr_args(&meta, fps.as_ref()));
    if truthy(&meta["audio"]) {
        cmd.extend(aac_args());
    } else {
        cmd.push("-an".into());
    }
    let dropped = run_keeping_subtitles(cmd, &output);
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
