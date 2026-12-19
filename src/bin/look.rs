//! look: a port of ffmpeg-skill's look.py. A contact sheet (tiles sampled mid-slice, each stamped
//! with its time on the file's clock), single frames at --at times, or a --compare pair side by
//! side, as PNG; --safe shades what a platform's own UI covers, --guides outlines broadcast safe
//! areas, --ink measures the non-background pixels of each written picture. HDR and BT.2020 SDR
//! frames are converted for an SDR display, an untagged SDR picture labelled BT.709, a
//! non-square-pixel picture squared first. tests/compare.py runs both on the same inputs.
//!
//! Not ported yet (refused, exit 2): --plan, and the environment variables listed in
//! runner::refuse_env.

use ffskill::analysis::{
    PROBED_VIDEO, default_font_file, display_size, input_length, is_still_input, picture_seek,
    picture_seek_kf, run_analysis, square_pixels, square_pixels_note,
};
use ffskill::args::{Opt, Ty, Val, apply_common, choice, common_plain, opt, parse};
use ffskill::color::{
    bt709_label_filter, bt2020_sdr_to_bt709_chain, hdr_to_sdr_chain, is_bt2020_sdr,
};
use ffskill::decision::{escape_filter_path, time_arg, truthy};
use ffskill::emit::emit;
use ffskill::emit::emit_none;
use ffskill::platforms::{PLATFORM_CHOICES, frame_and_safe, resolve};
use ffskill::probe::{Role, probe};
use ffskill::py::{
    escape_drawtext, g, path_join, path_parent, path_stem, path_suffix, py_divmod, py_int_clamped,
    repr, round_int,
};
use ffskill::round_to;
use ffskill::runner::{
    ffmpeg_base, ffmpeg_filters, refuse_env, require_tool, run_ffmpeg, still_input_args,
};
use ffskill::state::{die, info, note, record_fallback, st};
use serde_json::{Value, json};

const TOOL: &str = "look";
const IMAGE_EXTS: [&str; 4] = [".png", ".jpg", ".jpeg", ".webp"];
const FONT: &str = "fontcolor=white:fontsize=h/18:box=1:boxcolor=black@0.55:boxborderw=6:x=8:y=8";

fn options() -> Vec<Opt> {
    let mut o = vec![
        opt(&["-o", "--output"], "output", Ty::Str, "", Val::None),
        opt(&["--at"], "at", Ty::Append, "", Val::None),
        opt(&["--tiles"], "tiles", Ty::Str, "", Val::Str("4x3".into())),
        opt(
            &["--width"],
            "width",
            Ty::Int,
            "total width of the sheet / compare image in px, 2..16384 (default 1280); an --at frame is at most this wide and never enlarged",
            Val::Int(1280),
        ),
        opt(&["--compare"], "compare", Ty::Str, "", Val::None),
        opt(&["--compare-at"], "compare_at", Ty::Append, "", Val::None),
        opt(
            &["--no-timecode"],
            "no_timecode",
            Ty::Flag,
            "",
            Val::Bool(false),
        ),
        {
            let mut c = choice(&["--safe"], "safe", &PLATFORM_CHOICES, "");
            c.default = Val::None;
            c
        },
        opt(&["--guides"], "guides", Ty::Str, "", Val::None),
        opt(&["--ink"], "ink", Ty::Flag, "", Val::Bool(false)),
    ];
    o.extend(common_plain());
    o
}

fn fmt_hms(sec: f64) -> String {
    let (h, rem) = py_divmod(sec, 3600.0);
    let (m, s) = py_divmod(rem, 60.0);
    format!("{:02}:{:02}:{s:06.3}", h as i64, m as i64)
}

fn timecode_filter(font_prefix: &str) -> String {
    format!("drawtext=text='%{{pts\\:hms}}':{font_prefix}{FONT}")
}

/// guide_boxes(names): the drawbox outlines and the fractions they stand for.
fn guide_boxes(names: &[String]) -> (Vec<String>, Vec<Value>) {
    let t = "max(1\\,ih/270)";
    let (mut boxes, mut described) = (vec![], vec![]);
    for name in names {
        let one = |f: f64, colour: &str| {
            let m = (1.0 - f) / 2.0;
            format!(
                "drawbox=x=iw*{}:y=ih*{}:w=iw*{}:h=ih*{}:color={colour}@0.9:t={t}",
                g(m),
                g(m),
                g(f),
                g(f)
            )
        };
        match name.as_str() {
            "action" => {
                boxes.push(one(0.93, "yellow"));
                described.push(json!({"guide": "action", "fraction": 0.93, "of": "frame"}));
            }
            "title" => {
                boxes.push(one(0.90, "cyan"));
                described.push(json!({"guide": "title", "fraction": 0.9, "of": "frame"}));
            }
            _ => {
                let w = "ih*4/3";
                boxes.push(format!(
                    "drawbox=x=(iw-{w})/2:y=0:w={w}:h=ih:color=white@0.9:t={t}"
                ));
                for (f, colour) in [(0.90, "yellow"), (0.80, "cyan")] {
                    let m = (1.0 - f) / 2.0;
                    boxes.push(format!(
                        "drawbox=x=(iw-{w})/2+{w}*{}:y=ih*{}:w={w}*{}:h=ih*{}:color={colour}@0.6:t={t}",
                        g(m),
                        g(m),
                        g(f),
                        g(f)
                    ));
                }
                described.push(json!({"guide": "4:3", "window": "centre 4:3 of the frame",
                                      "action": 0.9, "title": 0.8}));
            }
        }
    }
    (boxes, described)
}

fn refuse_past_end(t: &str, sec: f64, meta: &Value, path: &str, whose: &str) {
    if is_still_input(meta) && sec > 0.0 {
        let what = if whose.is_empty() {
            path.to_string()
        } else {
            format!("the {whose}")
        };
        die(format!(
            "--at {t} is beyond {what}, a still picture: it has one picture and no length of its own (--at 0 shows it)"
        ));
    }
    let dur = meta["duration"].as_f64().unwrap_or(0.0);
    if dur != 0.0 && sec > dur {
        let of = if whose.is_empty() {
            "the ".to_string()
        } else {
            format!("the {whose}'s ")
        };
        die(format!("--at {t} is beyond {of}duration ({dur:.2}s)"));
    }
}

fn seek(sec: f64, meta: &Value) -> (Vec<String>, String) {
    if is_still_input(meta) {
        (vec![], String::new())
    } else {
        picture_seek(meta, sec, None)
    }
}

fn half_height(half: i64, size: (i64, i64)) -> i64 {
    let (w, h) = size;
    let ratio = if w != 0 && h != 0 {
        h as f64 / w as f64
    } else {
        9.0 / 16.0
    };
    (round_int(half as f64 * ratio / 2.0) * 2).max(2)
}

fn png_size(path: &str) -> Option<(i64, i64)> {
    let out = run_analysis(
        vec![
            require_tool("ffprobe"),
            "-v".into(),
            "error".into(),
            "-select_streams".into(),
            "v:0".into(),
            "-show_entries".into(),
            "stream=width,height".into(),
            "-of".into(),
            "csv=p=0".into(),
            path.into(),
        ],
        false,
        false,
    );
    let parts: Vec<&str> = out.stdout.trim().split(',').collect();
    if parts.len() != 2 {
        return None;
    }
    let w = ffskill::state::parse_py_int(parts[0])?;
    let h = ffskill::state::parse_py_int(parts[1])?;
    Some((w as i64, h as i64))
}

fn png_pixels(path: &str, w: i64, h: i64) -> Option<Vec<u8>> {
    let out = run_analysis(
        vec![
            require_tool("ffmpeg"),
            "-v".into(),
            "error".into(),
            "-i".into(),
            path.into(),
            "-f".into(),
            "rawvideo".into(),
            "-pix_fmt".into(),
            "rgb24".into(),
            "-".into(),
        ],
        false,
        false,
    );
    (out.raw.len() as i64 >= w * h * 3).then_some(out.raw)
}

/// measure_ink(png, box): the non-background pixels of the picture (or of the box in it).
fn measure_ink(path: &str, bx: Option<(i64, i64, i64, i64)>) -> Value {
    let none = json!({"has_ink": null, "bbox": null, "ink_fraction": null, "row_bands": []});
    let Some((full_w, full_h)) = png_size(path) else {
        return none;
    };
    let Some(data) = png_pixels(path, full_w, full_h) else {
        return none;
    };
    let (bx, by, bw, bh) = match bx {
        Some((x, y, w, h)) => {
            let (x, y) = (x.max(0), y.max(0));
            (x, y, w.min(full_w - x), h.min(full_h - y))
        }
        None => (0, 0, full_w, full_h),
    };
    if bw <= 0 || bh <= 0 {
        return none;
    }
    let px = |x: i64, y: i64| -> [i64; 3] {
        let off = (((by + y) * full_w + (bx + x)) * 3) as usize;
        [data[off] as i64, data[off + 1] as i64, data[off + 2] as i64]
    };
    let margin = ((bw.min(bh) as f64 * 0.03) as i64).max(1);
    let mut border = vec![];
    let sx = (bw / 40).max(1);
    let mut x = 0;
    while x < bw {
        border.push(px(x, 0));
        border.push(px(x, bh - 1));
        x += sx;
    }
    let sy = (bh / 40).max(1);
    let mut y = 0;
    while y < bh {
        border.push(px(0, y));
        border.push(px(bw - 1, y));
        y += sy;
    }
    if border.is_empty() {
        border.push(px(0, 0));
    }
    let bg: Vec<i64> = (0..3)
        .map(|i| {
            let mut c: Vec<i64> = border.iter().map(|p| p[i]).collect();
            c.sort();
            c[c.len() / 2]
        })
        .collect();
    let threshold = 28;
    let mut lit_rows = vec![];
    let (mut min_x, mut min_y, mut max_x, mut max_y) =
        (None::<i64>, None::<i64>, None::<i64>, None::<i64>);
    let mut ink: i64 = 0;
    for y in 0..bh {
        let mut row_lit = false;
        for x in 0..bw {
            let p = px(x, y);
            if (p[0] - bg[0]).abs() > threshold
                || (p[1] - bg[1]).abs() > threshold
                || (p[2] - bg[2]).abs() > threshold
            {
                row_lit = true;
                ink += 1;
                min_x = Some(min_x.map_or(x, |m| m.min(x)));
                max_x = Some(max_x.map_or(x, |m| m.max(x)));
                min_y = Some(min_y.map_or(y, |m| m.min(y)));
                max_y = Some(max_y.map_or(y, |m| m.max(y)));
            }
        }
        if row_lit {
            lit_rows.push(y);
        }
    }
    let mut bands: Vec<[i64; 2]> = vec![];
    for y in lit_rows {
        match bands.last_mut() {
            Some(b) if y - b[1] <= margin => b[1] = y,
            _ => bands.push([y, y]),
        }
    }
    let has = min_x.is_some();
    json!({
        "has_ink": has,
        "bbox": if has { json!([min_x, min_y, max_x, max_y]) } else { Value::Null },
        "ink_fraction": round_to(ink as f64 / (bw * bh) as f64, 4),
        "row_bands": bands,
    })
}

/// display_conversion(meta, what): the chain that shows the frames on an SDR BT.709 display.
fn display_conversion(meta: &Value, what: &str) -> String {
    let v = &meta["video"];
    if !truthy(&v["bt2020_or_hdr"]) {
        return String::new();
    }
    if is_bt2020_sdr(v) {
        info(&format!(
            "BT.2020 SDR {what}: frames are converted to BT.709 for display"
        ));
        return bt2020_sdr_to_bt709_chain(v);
    }
    info(&format!(
        "HDR {what}: frames are tone-mapped to SDR for display"
    ));
    let mut v2 = v.clone();
    if !truthy(&v["color_transfer"]) {
        v2["color_transfer"] = json!("arib-std-b67");
    }
    hdr_to_sdr_chain(&v2, "hable", 1000.0, 0.0)
}

fn comma(s: &str) -> String {
    if s.is_empty() {
        String::new()
    } else {
        format!("{s},")
    }
}

fn main() {
    refuse_env(TOOL);
    let opts = options();
    let mut a = parse(TOOL, &opts);
    apply_common(TOOL, &opts, &mut a);
    let input = a.input.clone();
    let output = a.str("output").filter(|o| !o.is_empty());
    let at = a.list("at");
    let at_given = matches!(a.get("at"), Val::List(_));
    let compare = a.str("compare").filter(|c| !c.is_empty());
    let compare_at = a.list("compare_at");
    let width = a.int("width").unwrap_or(1280);
    if !compare_at.is_empty() && compare.is_none() {
        die("--compare-at needs --compare FILE");
    }
    if compare.is_some() && at.is_empty() {
        die("--compare needs --at TIME");
    }
    if !compare_at.is_empty() && compare_at.len() != at.len() {
        die("give one --compare-at TIME per --at TIME");
    }
    let meta = probe(&input, Role::Input);
    if !truthy(&meta["video"]) {
        die("input has no video stream");
    }
    let stem = path_stem(&input);
    let outdir = path_parent(output.as_deref().unwrap_or(&input));
    let mut no_timecode = a.flag("no_timecode");
    let filters = ffmpeg_filters();
    if !no_timecode && !filters.is_empty() && !filters.contains("drawtext") {
        no_timecode = true;
        record_fallback(
            "this ffmpeg build has no drawtext filter, so the sheet has no timecode stamps (the same as --no-timecode)",
            "look_no_drawtext",
            vec![],
        );
        note(
            "no timecode stamps: this ffmpeg build has no drawtext filter (this ffmpeg build has no drawtext filter: `python3 scripts/_contract.py doctor` lists what it has and how to get a fuller build)",
        );
    }
    let (font_prefix, mut tc) = if no_timecode {
        (String::new(), String::new())
    } else {
        let fp = default_font_file("DejaVu Sans")
            .map(|f| format!("fontfile={}:", escape_filter_path(&f)))
            .unwrap_or_default();
        let tc = format!(",{}", timecode_filter(&fp));
        (fp, tc)
    };
    let mut safe_filter = String::new();
    let mut safe = resolve(a.str("safe").as_deref());
    if let Some(s) = &safe
        && frame_and_safe(s).is_none_or(|f| f.0.is_none())
    {
        info(&format!(
            "--safe {s}: this destination has no frame and no app chrome; nothing to shade"
        ));
        safe = None;
    }
    if let Some(s) = &safe {
        let (frame, z) = frame_and_safe(s).unwrap();
        let (fw, fh) = frame.unwrap();
        let (dw, dh) = display_size(&meta["video"]);
        if dw != 0 && dh != 0 && (dw as f64 / dh as f64 - fw as f64 / fh as f64).abs() > 0.02 {
            info(&format!(
                "--safe {s}: this source is {dw}x{dh}, not {s}'s {fw}x{fh} -- the zones are drawn as fractions of the frame you gave, so reframe first (fit.py --aspect) to see what the app really covers"
            ));
        }
        let mut boxes = vec![];
        for (edge, frac) in [
            ("top", z.top),
            ("bottom", z.bottom),
            ("left", z.left),
            ("right", z.right),
        ] {
            if frac <= 0.0 {
                continue;
            }
            let f = g(frac);
            boxes.push(match edge {
                "top" => format!("drawbox=x=0:y=0:w=iw:h=ih*{f}:color=red@0.35:t=fill"),
                "bottom" => {
                    format!("drawbox=x=0:y=ih*(1-{f}):w=iw:h=ih*{f}:color=red@0.35:t=fill")
                }
                "left" => format!("drawbox=x=0:y=0:w=iw*{f}:h=ih:color=red@0.20:t=fill"),
                _ => format!("drawbox=x=iw*(1-{f}):y=0:w=iw*{f}:h=ih:color=red@0.20:t=fill"),
            });
        }
        if !boxes.is_empty() {
            safe_filter = format!(",{}", boxes.join(","));
        }
        info(&format!(
            "--safe {s}: shaded top {:.0}% / bottom {:.0}% / left {:.0}% / right {:.0}% of the frame -- keep text out of those",
            z.top * 100.0,
            z.bottom * 100.0,
            z.left * 100.0,
            z.right * 100.0
        ));
    }
    let mut guides: Option<Vec<Value>> = None;
    if let Some(gtext) = a.str("guides").filter(|s| !s.is_empty()) {
        let names: Vec<String> = gtext
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        let bad = names
            .iter()
            .any(|n| !["action", "title", "4:3"].contains(&n.as_str()));
        if bad || names.is_empty() {
            die(format!(
                "--guides takes action, title and 4:3, got {}",
                repr(&gtext)
            ));
        }
        let (dw, dh) = display_size(&meta["video"]);
        if names.iter().any(|n| n == "4:3")
            && dw != 0
            && dh != 0
            && (dw as f64 / dh as f64) < 4.0 / 3.0 + 0.01
        {
            die(format!(
                "--guides 4:3 draws the 4:3 centre cut of a wider frame; this source is {dw}x{dh}"
            ));
        }
        let mut uniq: Vec<String> = vec![];
        for n in names {
            if !uniq.contains(&n) {
                uniq.push(n);
            }
        }
        let (boxes, described) = guide_boxes(&uniq);
        safe_filter += &format!(",{}", boxes.join(","));
        guides = Some(described);
    }
    tc = format!("{safe_filter}{tc}");
    let marks = tc.clone();
    let tm = display_conversion(&meta, "source");
    if !tm.is_empty() {
        tc = format!(",{tm}{tc}");
    }
    let mut outputs: Vec<String> = vec![];
    let mut comparisons: Vec<Value> = vec![];
    let lab = comma(&bt709_label_filter(&meta).unwrap_or_default());
    let square = square_pixels(&meta["video"]);
    let sq = comma(&square);
    if !square.is_empty()
        && let Some(n) = square_pixels_note(&meta["video"], "the input")
    {
        note(n);
    }
    let stamp_of = |sec: f64| -> String {
        if no_timecode {
            String::new()
        } else {
            format!(
                ",drawtext=text='{}':{font_prefix}{FONT}",
                escape_drawtext(&fmt_hms(sec))
            )
        }
    };
    let one_named = |n_at: usize| -> bool {
        output.is_some()
            && n_at == 1
            && IMAGE_EXTS.contains(
                &path_suffix(output.as_deref().unwrap())
                    .to_lowercase()
                    .as_str(),
            )
    };
    let stem_part = output
        .as_deref()
        .map(path_stem)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| stem.clone());
    let tc_filter = format!(",{}", timecode_filter(&font_prefix));
    let mut sheet_grid = (0i128, 0i128, 0i64);
    if let Some(compare) = &compare {
        let cmeta = probe(compare, Role::Input);
        if !truthy(&cmeta["video"]) {
            die("--compare input has no video stream");
        }
        if guides
            .as_ref()
            .is_some_and(|gs| gs.iter().any(|g| g["guide"] == "4:3"))
        {
            let (cw, ch) = display_size(&cmeta["video"]);
            if cw != 0 && ch != 0 && (cw as f64 / ch as f64) < 4.0 / 3.0 + 0.01 {
                die(format!(
                    "--guides 4:3 draws the 4:3 centre cut of a wider frame; the --compare clip is {cw}x{ch}"
                ));
            }
        }
        let tm2 = display_conversion(&cmeta, "--compare clip");
        let lab2 = comma(&bt709_label_filter(&cmeta).unwrap_or_default());
        let csq = comma(&square_pixels(&cmeta["video"]));
        let mut pairs = vec![];
        for (idx, t) in at.iter().enumerate() {
            let sec = time_arg(t, "--at", meta["video"]["fps"].as_f64());
            refuse_past_end(t, sec, &meta, &input, "");
            let comparison = if compare_at.is_empty() {
                t.clone()
            } else {
                compare_at[idx].clone()
            };
            let compare_sec = if compare_at.is_empty() {
                sec
            } else {
                time_arg(&comparison, "--compare-at", cmeta["video"]["fps"].as_f64())
            };
            refuse_past_end(&comparison, compare_sec, &cmeta, compare, "--compare clip");
            pairs.push((sec, compare_sec));
        }
        for (idx, (sec, compare_sec)) in pairs.into_iter().enumerate() {
            let out = if one_named(at.len()) {
                output.clone().unwrap()
            } else {
                path_join(
                    &outdir,
                    &format!("{stem_part}_vs_{}_{idx}_{sec:.3}s.png", path_stem(compare)),
                )
            };
            let half = width.div_euclid(2) as i64;
            let pre = marks.replace(&tc_filter, "");
            let box_h = half_height(half, display_size(&meta["video"]))
                .max(half_height(half, display_size(&cmeta["video"])));
            let fit = |conv: &str, at: f64| -> String {
                let conv = if conv.is_empty() {
                    String::new()
                } else {
                    format!(",{conv}")
                };
                format!(
                    "scale={half}:{box_h}:force_original_aspect_ratio=decrease{conv}{pre},pad={half}:{box_h}:(ow-iw)/2:(oh-ih)/2:color=0x202020,setsar=1{},setpts=PTS-STARTPTS",
                    stamp_of(at)
                )
            };
            let ((seek1, trim1), (seek2, trim2)) = (seek(sec, &meta), seek(compare_sec, &cmeta));
            let fc = format!(
                "[0:{PROBED_VIDEO}]{trim1}{lab}{sq}{}[a];[1:{PROBED_VIDEO}]{trim2}{lab2}{csq}{}[b];[a][b]hstack=inputs=2[out]",
                fit(&tm, sec),
                fit(&tm2, compare_sec)
            );
            let mut cmd = ffmpeg_base();
            cmd.extend(seek1);
            cmd.extend(still_input_args(&input));
            cmd.extend(["-i".into(), input.clone()]);
            cmd.extend(seek2);
            cmd.extend(still_input_args(compare));
            cmd.extend(["-i".into(), compare.clone()]);
            cmd.extend(
                [
                    "-filter_complex",
                    &fc,
                    "-map",
                    "[out]",
                    "-frames:v",
                    "1",
                    "-update",
                    "1",
                    &out,
                ]
                .map(String::from),
            );
            run_ffmpeg(cmd, true);
            outputs.push(out.clone());
            comparisons
                .push(json!({"output": out, "input_seek": sec, "compare_seek": compare_sec}));
        }
    } else if !at.is_empty() {
        for t in &at {
            let sec = time_arg(t, "--at", meta["video"]["fps"].as_f64());
            refuse_past_end(t, sec, &meta, &input, "");
            let out = if one_named(at.len()) {
                output.clone().unwrap()
            } else {
                path_join(&outdir, &format!("{stem_part}_{sec:.3}s.png"))
            };
            let (pre, trim) = seek(sec, &meta);
            let vf = format!(
                "{trim}{lab}{sq}scale='min({width},iw)':-2{}{}",
                tc.replace(&tc_filter, ""),
                stamp_of(sec)
            );
            let mut cmd = ffmpeg_base();
            cmd.extend(pre);
            cmd.extend(still_input_args(&input));
            cmd.extend(
                [
                    "-i",
                    &input,
                    "-map",
                    &format!("0:{PROBED_VIDEO}"),
                    "-vf",
                    &vf,
                    "-frames:v",
                    "1",
                    "-update",
                    "1",
                    &out,
                ]
                .map(String::from),
            );
            run_ffmpeg(cmd, true);
            outputs.push(out);
        }
    } else {
        let tiles = a.str("tiles").unwrap_or_default();
        let lower = tiles.to_lowercase();
        let parts: Vec<&str> = lower.split('x').collect();
        let parsed: Vec<Option<i128>> = parts.iter().map(|p| py_int_clamped(p)).collect();
        if parts.len() != 2 || parsed.iter().any(Option::is_none) {
            die("--tiles must look like 4x3");
        }
        let (mut cols, mut rows) = (parsed[0].unwrap(), parsed[1].unwrap());
        if cols < 1 || rows < 1 {
            die(format!(
                "--tiles must be COLSxROWS with both at least 1 (like 4x3), got {tiles}"
            ));
        }
        let mut n = cols.saturating_mul(rows);
        let file = meta["file"].as_str().unwrap_or("the input").to_string();
        let dur = input_length(&meta, &file);
        if dur == 0.0 {
            die("cannot build a contact sheet without a known duration");
        }
        let fps = meta["video"]["fps"].as_f64().unwrap_or(0.0);
        let frames_avail = match (fps * dur).trunc() as i128 {
            0 => 1,
            f => f,
        };
        if n > frames_avail {
            cols = cols.min(frames_avail);
            rows = 1;
            n = cols * rows;
            info(&format!(
                "only {frames_avail} frame(s) available; sheet reduced to {cols}x{rows}"
            ));
        }
        let step = dur / n as f64;
        let tile_w = ((width.div_euclid(cols)).div_euclid(2) * 2).max(2) as i64;
        let out = if output.is_some()
            && IMAGE_EXTS.contains(
                &path_suffix(output.as_deref().unwrap())
                    .to_lowercase()
                    .as_str(),
            ) {
            output.clone().unwrap()
        } else {
            path_join(&outdir, &format!("{stem_part}_sheet.png"))
        };
        let seek_at = if frames_avail < 4 { 0.0 } else { step / 2.0 };
        let (pre, head) = picture_seek_kf(&meta, seek_at, 0.0, None);
        let vf = format!(
            "{head}select='isnan(prev_selected_t)+gte(t-prev_selected_t\\,{:.6})',{lab}{sq}scale={tile_w}:-2{tc},tile={cols}x{rows}:padding=2:margin=2:color=0x202020",
            step * 0.98
        );
        let mut cmd = ffmpeg_base();
        cmd.extend(pre);
        cmd.extend(still_input_args(&input));
        cmd.extend(
            [
                "-i",
                &input,
                "-map",
                &format!("0:{PROBED_VIDEO}"),
                "-vf",
                &vf,
                "-frames:v",
                "1",
                "-update",
                "1",
                &out,
            ]
            .map(String::from),
        );
        run_ffmpeg(cmd, true);
        outputs.push(out);
        info(&format!("contact sheet: {n} frames every {step:.2}s"));
        sheet_grid = (cols, rows, tile_w);
    }
    let dry = st().dry_run;
    for o in &outputs {
        if dry || std::path::Path::new(o).exists() {
            info(&format!("wrote {o}"));
        }
    }
    let mut ink: Option<Value> = None;
    if a.flag("ink") && !dry {
        if !outputs.is_empty() && !at_given && compare.is_none() {
            let sheet = &outputs[0];
            if let Some((full_w, full_h)) = png_size(sheet) {
                let (cols, rows, tile_w) = sheet_grid;
                let (margin, padding) = (2i64, 2i64);
                let th = if rows != 0 {
                    (full_h - 2 * margin - (rows as i64 - 1) * padding).div_euclid(rows as i64)
                } else {
                    full_h
                };
                let _ = full_w;
                let mut tiles = vec![];
                for r in 0..rows as i64 {
                    for c in 0..cols as i64 {
                        let bx = margin + c * (tile_w + padding);
                        let by = margin + r * (th + padding);
                        tiles.push(measure_ink(sheet, Some((bx, by, tile_w, th))));
                    }
                }
                ink = Some(json!({"tiles": tiles}));
            }
        } else {
            ink = Some(
                json!({"frames": outputs.iter().map(|o| measure_ink(o, None)).collect::<Vec<_>>()}),
            );
        }
    }
    let mut extra: Vec<(String, Value)> = vec![("outputs".into(), json!(outputs))];
    if let Some(i) = ink {
        extra.push(("ink".into(), i));
    }
    if let Some(gs) = guides.filter(|g| !g.is_empty()) {
        extra.push(("guides".into(), json!(gs)));
    }
    if !comparisons.is_empty() {
        extra.push(("comparisons".into(), json!(comparisons)));
    }
    if outputs.len() == 1 {
        emit(&outputs[0].clone(), extra);
    } else {
        emit_none(extra);
        if !st().json {
            for o in &outputs {
                println!("{o}");
            }
        }
    }
}
