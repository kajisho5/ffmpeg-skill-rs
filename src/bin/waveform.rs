//! waveform: a port of ffmpeg-skill's waveform.py. An audio track drawn as a waveform
//! (showwaves) or a spectrum (showspectrum) video over a colour or a still image (an audiogram,
//! sized by --platform), carrying the audio it draws; or, with --at, waveform PNGs around marked
//! times (showwavespic with a marker and a label).
//! tests/compare.py runs both on the same inputs and compares the results.
//!
//! Not ported yet (refused, exit 2): --title, --srt and --text (the graphics.py and caption.py
//! stages), --brand, --plan, --hw, and the environment variables listed in runner::refuse_env.

use ffskill::analysis::{
    default_font_file, input_length, measured_peak_dbfs, sound_clock, square_pixels,
    square_pixels_note,
};
use ffskill::args::{Opt, Ty, Val, apply_common, choice, common, opt, parse, refuse_unread};
use ffskill::color::{draws_chroma, rgb_chain_to_bt709, validate_color};
use ffskill::decision::{
    X264_PRESETS, aac_args, boxblur_chroma_radius, default_output, default_output_ext,
    escape_filter_path, fmt_secs, length_output_t, time_arg, truthy, video_args,
};
use ffskill::emit::emit;
use ffskill::platforms::{PLATFORM_CHOICES, frame_and_safe, platform_fps, resolve};
use ffskill::probe::{Role, probe};
use ffskill::py::{g, path_stem, path_str, path_suffix, path_with_name, py_str, repr, round_int};
use ffskill::round_to;
use ffskill::runner::{
    AUDIO_MEDIA_EXT, absent_word, ext_of, ffmpeg_base, realpath, refuse_env,
    refuse_output_is_input, require_filter, run_ffmpeg, still_input_args,
};
use ffskill::state::{DieOpts, die, die_hint, die_with, info, not_ported, note, refuse, st, warn};
use serde_json::{Value, json};

const TOOL: &str = "waveform";
const WAVEFORM_VIDEO_ONLY: [&str; 12] = [
    "fps",
    "silence_threshold",
    "preset",
    "image_fit",
    "position",
    "vis_height",
    "opacity",
    "fast",
    "codec",
    "quality",
    "hw",
    "no_hw",
];

fn options() -> Vec<Opt> {
    let mut o = vec![
        opt(&["-o", "--output"], "output", Ty::Str, "", Val::None),
        opt(&["--at"], "at", Ty::Append, "", Val::None),
        opt(
            &["--window"],
            "window",
            Ty::Float,
            "total waveform time around each --at (default 2, up to 30)",
            Val::None,
        ),
        choice(&["--style"], "style", &["waveform", "spectrum"], "waveform"),
        opt(
            &["--width"],
            "width",
            Ty::Int,
            "output width in px, 2..16384, must be even (default 1920)",
            Val::Int(1920),
        ),
        opt(
            &["--height"],
            "height",
            Ty::Int,
            "output height in px, 2..16384, must be even (default 1080)",
            Val::Int(1080),
        ),
        opt(
            &["--fps"],
            "fps",
            Ty::Fps,
            "output frame rate (default 25)",
            Val::Float(25.0),
        ),
        opt(&["--color"], "color", Ty::Str, "", Val::Str("lime".into())),
        opt(
            &["--background"],
            "background",
            Ty::Str,
            "",
            Val::Str("black".into()),
        ),
        choice(
            &["--waveform-mode"],
            "waveform_mode",
            &["point", "line", "p2p", "cline"],
            "line",
        ),
        opt(
            &["--split-channels"],
            "split_channels",
            Ty::Flag,
            "",
            Val::Bool(false),
        ),
        opt(
            &["--audio-stream"],
            "audio_stream",
            Ty::Int,
            "which audio stream of the input to render, 0-based in file order (default 0)",
            Val::Int(0),
        ),
        choice(&["--on-silent"], "on_silent", &["warn", "fail"], "warn"),
        opt(
            &["--silence-threshold"],
            "silence_threshold",
            Ty::Float,
            "peak level in dBFS at or below which the input counts as silent (default -50)",
            Val::Float(-50.0),
        ),
        opt(&["--image"], "image", Ty::Str, "", Val::None),
        choice(
            &["--image-fit"],
            "image_fit",
            &["cover", "contain", "blur"],
            "cover",
        ),
        choice(
            &["--position"],
            "position",
            &["bottom", "centre", "center", "top", "strip"],
            "strip",
        ),
        opt(
            &["--vis-height"],
            "vis_height",
            Ty::Float,
            "height of the visualisation band as a fraction of the frame (default 0.35)",
            Val::Float(0.35),
        ),
        opt(
            &["--opacity"],
            "opacity",
            Ty::Float,
            "visualisation alpha over the plate, 0..1 (default 1)",
            Val::Float(1.0),
        ),
        Opt {
            choices: Some(PLATFORM_CHOICES.to_vec()),
            ..opt(&["--platform"], "platform", Ty::Str, "", Val::None)
        },
        opt(&["--srt"], "srt", Ty::Str, "", Val::None),
        opt(&["--text"], "text", Ty::Str, "", Val::None),
        opt(&["--title"], "title", Ty::Str, "", Val::None),
        opt(&["--brand"], "brand", Ty::Str, "", Val::None),
        choice(&["--preset"], "preset", &X264_PRESETS, "medium"),
    ];
    o.extend(common(18));
    o
}

/// runner.refuse_existing_outputs(paths): every file a run writes, refused together when one is
/// there already and --overwrite was not given.
fn refuse_existing_outputs(paths: &[String]) {
    let mut existing: Vec<String> = vec![];
    let mut facts: Vec<Value> = vec![];
    for output in paths {
        let Ok(m) = std::fs::metadata(output) else {
            continue;
        };
        if !m.is_file() {
            continue;
        }
        let real = realpath(output);
        if st().written.contains(&real) {
            continue;
        }
        let id = ffskill::runner::file_identity(output).unwrap_or(json!({}));
        if !existing.contains(output) {
            existing.push(output.clone());
            facts.push(json!({"path": output, "resolved": real, "size": id["size"], "mtime_ns": id["mtime_ns"]}));
        }
    }
    if existing.is_empty() || st().overwrite {
        return;
    }
    let hint = Some("pass --overwrite, or choose another -o path".to_string());
    if existing.len() == 1 {
        refuse(
            "input",
            "output_exists",
            format!(
                "refusing to overwrite existing output {}: pass --overwrite to replace it, or choose another -o path",
                repr(&existing[0])
            ),
            hint,
            json!({"outputs": facts}),
        );
    }
    let names: Vec<String> = existing.iter().map(|p| repr(p)).collect();
    refuse(
        "input",
        "output_exists",
        format!(
            "refusing to overwrite existing outputs {}: pass --overwrite to replace them, or choose another -o path",
            names.join(", ")
        ),
        hint,
        json!({"outputs": facts}),
    );
}

struct Stills<'a> {
    input: &'a str,
    output_arg: Option<String>,
    ats: &'a [String],
    window: f64,
    width: i64,
    height: i64,
    color: &'a str,
    split: bool,
    audio_stream: i64,
    meta: &'a Value,
    rate: i64,
}

fn waveform_stills(s: Stills) {
    let Stills {
        input,
        output_arg,
        ats,
        window,
        width,
        height,
        color,
        split,
        audio_stream,
        meta,
        rate,
    } = s;
    if !(0.0 < window && window <= 30.0) || !window.is_finite() {
        die("--window must be a positive number of seconds up to 30");
    }
    if width < 240 || height < 64 {
        die("--at needs at least 240x64 pixels for the waveform and its label");
    }
    let duration = input_length(meta, input);
    if duration <= 0.0 {
        die("--at needs a source with a known positive duration");
    }
    if rate == 0 {
        die("--at needs a known sample rate for the selected audio stream");
    }
    let fps = meta["video"]["fps"].as_f64();
    let marked: Vec<f64> = ats.iter().map(|t| time_arg(t, "--at", fps)).collect();
    let output = path_str(
        &output_arg.unwrap_or_else(|| default_output_ext(input, "waveform_review", "png")),
    );
    if path_suffix(&output).to_lowercase() != ".png" {
        die("--at writes PNG images; name a .png output");
    }
    let mut rows: Vec<Value> = vec![];
    for (index, time) in marked.iter().copied().enumerate() {
        if !(0.0 <= time && time <= duration) {
            die(format!(
                "--at {}: outside the input's 0\u{2013}{}s timeline",
                g(time),
                g(duration)
            ));
        }
        let lo = time - window / 2.0;
        let hi = time + window / 2.0;
        let start = round_to(if lo > 0.0 { lo } else { 0.0 }, 6);
        let end = round_to(if hi < duration { hi } else { duration }, 6);
        let length = round_to(end - start, 6);
        let spc = round_int(length * rate as f64).div_euclid(width);
        if spc == 0 {
            die(format!(
                "--at {}: window holds fewer samples than the image has columns; increase --window or reduce --width",
                g(time)
            ));
        }
        let image = if marked.len() == 1 {
            output.clone()
        } else {
            path_with_name(
                &output,
                &format!("{}_{:02}.png", path_stem(&output), index + 1),
            )
        };
        let marker = (width - 1).min(round_int((time - start) * rate as f64).div_euclid(spc));
        rows.push(
            json!({"output": image, "time": round_to(time, 6), "start": start, "end": end,
                         "window_seconds": length, "marker_x": marker}),
        );
    }
    let paths: Vec<String> = rows
        .iter()
        .map(|r| r["output"].as_str().unwrap().to_string())
        .collect();
    for out in &paths {
        refuse_output_is_input(
            out,
            &[input.to_string()],
            "the result would replace the source",
        );
    }
    refuse_existing_outputs(&paths);
    require_filter("showwavespic", "rendering a still waveform");
    require_filter("drawtext", "labeling a still waveform");
    let face = default_font_file("DejaVu Sans")
        .map(|f| format!("fontfile={}:", escape_filter_path(&f)))
        .unwrap_or_default();
    let mut steps: Vec<Value> = vec![];
    for row in &rows {
        let out = row["output"].as_str().unwrap().to_string();
        let start = row["start"].as_f64().unwrap();
        let length = row["window_seconds"].as_f64().unwrap();
        let time = row["time"].as_f64().unwrap();
        let label = format!("Cut {time:.3} s  |  Window {length:.3} s");
        let chain = format!(
            "[0:a:{audio_stream}]{},apad,atrim=end_sample={},showwavespic=s={width}x{}:split_channels={}:colors={color},format=rgb24,pad=iw:ih+32:0:32:color=black,drawbox=x={}:y=32:w=2:h=ih-32:c=0xFFAA44:t=fill,drawtext={face}text='{label}':fontsize=14:fontcolor=white:x=8:y=8[still]",
            sound_clock(meta, start, true),
            round_int(length * rate as f64),
            height - 32,
            i32::from(split),
            row["marker_x"]
        );
        let mut cmd = ffmpeg_base();
        cmd.extend([
            "-copyts".to_string(),
            "-ss".into(),
            format!("{start:.6}"),
            "-t".into(),
            format!("{length:.6}"),
            "-i".into(),
            input.to_string(),
            "-filter_complex".into(),
            chain,
            "-map".into(),
            "[still]".into(),
            "-frames:v".into(),
            "1".into(),
            "-update".into(),
            "1".into(),
            out.clone(),
        ]);
        run_ffmpeg(cmd, true);
        if !st().dry_run {
            let r = probe(&out, Role::Output);
            let video = if truthy(&r["video"]) {
                r["video"].clone()
            } else {
                json!({})
            };
            let expected = json!([width, height]);
            let measured = json!([video["width"], video["height"]]);
            let ok = video["codec"] == "png" && measured == expected;
            steps.push(json!({"step": "waveform_image", "output": out, "ok": ok,
                              "expected": expected, "measured": measured, "codec": video["codec"]}));
            if !ok {
                die_with(
                    "verification",
                    format!("waveform image verification failed: {out}"),
                    DieOpts {
                        extra: vec![
                            ("output".into(), json!(out)),
                            ("verification".into(), json!(steps)),
                            ("verified".into(), json!(false)),
                        ],
                        ..Default::default()
                    },
                );
            }
            info(&format!(
                "wrote {out} (cut {time:.3}s; window {start:.3}\u{2013}{:.3}s)",
                row["end"].as_f64().unwrap()
            ));
        }
    }
    let key = if st().dry_run {
        "planned_waveforms"
    } else {
        "waveforms"
    };
    emit(
        &paths[0],
        vec![
            ("outputs".into(), json!(paths)),
            ("verification".into(), json!(steps)),
            (key.into(), json!(rows)),
        ],
    );
}

/// decision.pad_filters(w, h, fill, color, 20) with no meta: the letterbox step.
fn pad_filters(out_w: i64, out_h: i64, fill: &str, color: &str) -> String {
    if fill == "blur" {
        let radius = 20i64.min(1i64.max(out_w.min(out_h).div_euclid(2) - 1));
        let chroma = boxblur_chroma_radius(radius);
        return format!(
            "split[__fitfg][__fitbg];[__fitbg]scale={out_w}:{out_h}:force_original_aspect_ratio=increase,crop={out_w}:{out_h},boxblur={radius}:2:{chroma}:2[__fitbgb];[__fitfg]scale={out_w}:{out_h}:force_original_aspect_ratio=decrease[__fitfgs];[__fitbgb][__fitfgs]overlay=(W-w)/2:(H-h)/2:format=auto"
        );
    }
    format!(
        "scale={out_w}:{out_h}:force_original_aspect_ratio=decrease,pad={out_w}:{out_h}:(ow-iw)/2:(oh-ih)/2:color={color}"
    )
}

fn main() {
    refuse_env(TOOL);
    let opts = options();
    let mut a = parse(TOOL, &opts);
    a.vals.insert("crf", Val::Int(18));
    apply_common(TOOL, &opts, &mut a);
    for (dest, flag) in [
        ("title", "--title (graphics.py's sticker stage)"),
        ("srt", "--srt (caption.py's stage)"),
        ("text", "--text (caption.py's stage)"),
        ("brand", "--brand"),
    ] {
        if a.str(dest).is_some() {
            not_ported(TOOL, flag);
        }
    }
    let crf = a.int("crf").unwrap_or(18) as i64;
    let preset = a.str("preset").unwrap();
    let input = a.input.clone();
    let output_arg = a.str("output").filter(|o| !o.is_empty());
    let style = a.str("style").unwrap();
    let mut width = a.int("width").unwrap() as i64;
    let mut height = a.int("height").unwrap() as i64;
    let mut fps = a.get("fps").num().unwrap();
    let color = a.str("color").unwrap();
    let background = a.str("background").unwrap();
    let waveform_mode = a.str("waveform_mode").unwrap();
    let split = a.flag("split_channels");
    let audio_stream = a.int("audio_stream").unwrap();
    let on_silent = a.str("on_silent").unwrap();
    let silence_threshold = a.float("silence_threshold").unwrap();
    let image = a.str("image").filter(|i| !i.is_empty());
    let image_fit = a.str("image_fit").unwrap();
    let position = a.str("position").unwrap();
    let vis_height = a.float("vis_height").unwrap();
    let opacity = a.float("opacity").unwrap();
    let ats = a.list("at");
    let window = a.float("window");
    let platform = resolve(a.str("platform").as_deref());
    let dry = st().dry_run;

    if let Some(pf) = &platform {
        let (frame, _) = frame_and_safe(pf).unwrap();
        let Some((w, h)) = frame else {
            die(format!(
                "--platform {pf}: that destination has no frame (it is an audio spec); give --width/--height, or name a destination that has a picture"
            ));
        };
        (width, height) = (w, h);
        fps = platform_fps(pf).unwrap_or(fps);
        info(&format!(
            "--platform {pf}: {width}x{height} @ {}fps",
            g(fps)
        ));
    }
    if style == "spectrum" && color != "lime" {
        die_hint(
            format!(
                "--color {color} colours the waveform's channels; --style spectrum is drawn in showspectrum's own colour map and takes no colour"
            ),
            "drop --color, or use --style waveform",
        );
    }
    if style == "spectrum" && waveform_mode != "line" {
        die_hint(
            format!(
                "--waveform-mode {waveform_mode} is how --style waveform draws each sample; --style spectrum has no such mode"
            ),
            "drop --waveform-mode, or use --style waveform",
        );
    }
    if let Some(img) = &image {
        if img.contains("://") {
            die(
                "--image must be a readable local file; this skill has no network access, so save the image locally and pass its path",
            );
        }
        if !std::path::Path::new(img).exists() {
            die(format!("--image file {}: {img}", absent_word(img)));
        }
        let plate_meta = probe(img, Role::Input);
        if !truthy(&plate_meta["video"]["width"]) {
            die(format!("--image is not an image ffmpeg can decode: {img}"));
        }
        // refuse_not_a_still()
        let fmt = plate_meta["format"].as_str().unwrap_or("").to_string();
        let pending = dry && truthy(&plate_meta["dry_run"]);
        if !pending && !(fmt == "image2" || fmt.ends_with("_pipe")) {
            if fmt == "gif" {
                die(format!(
                    "--image {img} is a GIF, and --image reads a still image through the image demuxers, which do not open GIF: convert it to PNG first (`look.py FILE --at 0 -o still.png` writes its first frame)"
                ));
            }
            let length = plate_meta["duration"]
                .as_f64()
                .filter(|l| *l != 0.0)
                .map(|l| format!(" ({l:.3}s)"))
                .unwrap_or_default();
            let kind = fmt.split(',').next().unwrap_or("");
            die_hint(
                format!(
                    "--image {img} is not a still image: it is a {} file{length}, and --image is read as one picture",
                    if kind.is_empty() { "media" } else { kind }
                ),
                "`look.py FILE --at T` writes one frame of a video as a PNG",
            );
        }
        if background != "black" {
            die(
                "--image and a non-default --background exclude each other: the plate is either the picture or the colour",
            );
        }
    }
    if !(0.0..=1.0).contains(&opacity) {
        die(format!(
            "--opacity must be between 0 and 1, got {}",
            g(opacity)
        ));
    }
    if !(0.0 < vis_height && vis_height <= 1.0) {
        die(format!(
            "--vis-height must be between 0 and 1, got {}",
            g(vis_height)
        ));
    }
    let reads_plate = image.is_some() || !ats.is_empty();
    refuse_unread(
        &a,
        &opts,
        &[
            ("image_fit", reads_plate, "with --image"),
            ("position", reads_plate, "with --image"),
            ("vis_height", reads_plate, "with --image"),
            ("opacity", reads_plate, "with --image"),
        ],
    );
    if width % 2 != 0 || height % 2 != 0 {
        die(format!(
            "--width/--height must be even (4:2:0 chroma), got width={width} height={height}"
        ));
    }
    for token in color.split('|') {
        validate_color(token, "--color");
    }
    validate_color(&background, "--background");

    let meta = probe(&input, Role::Input);
    if !truthy(&meta["audio"]) {
        die("input has no audio stream");
    }
    let audio_streams: Vec<Value> = match meta["audio_streams"].as_array() {
        Some(l) if !l.is_empty() => l.clone(),
        _ => vec![meta["audio"].clone()],
    };
    if !(0 <= audio_stream && audio_stream < audio_streams.len() as i128) {
        die(format!(
            "--audio-stream {audio_stream}: input has {} audio stream(s), 0..{}",
            audio_streams.len(),
            audio_streams.len() as i64 - 1
        ));
    }
    let audio_stream = audio_stream as i64;
    let drawn = audio_streams[audio_stream as usize].clone();
    if !ats.is_empty() {
        let fast = st().fast;
        let mut video_only: Vec<&str> = vec![];
        for o in &opts {
            if !WAVEFORM_VIDEO_ONLY.contains(&o.dest) || (o.dest == "preset" && fast) {
                continue;
            }
            let differs = match (o.dest, a.get(o.dest), &o.default) {
                ("fps", _, _) => fps != 25.0,
                (_, Val::None, Val::None) => false,
                (_, Val::Float(x), Val::Float(y)) => x != y,
                (_, Val::Int(x), Val::Int(y)) => x != y,
                (_, Val::Str(x), Val::Str(y)) => x != y,
                (_, Val::Bool(x), Val::Bool(y)) => x != y,
                _ => true,
            };
            if differs {
                video_only.push(o.names.last().unwrap());
            }
        }
        if !video_only.is_empty() {
            die(format!(
                "--at draws waveform PNGs; {} only applies to the video output",
                video_only.join(", ")
            ));
        }
        if style != "waveform"
            || image.is_some()
            || platform.is_some()
            || background != "black"
            || waveform_mode != "line"
            || on_silent != "warn"
        {
            die(
                "--at draws waveform PNGs; use the default waveform style and background, without audiogram or silence-check options",
            );
        }
        waveform_stills(Stills {
            input: &input,
            output_arg,
            ats: &ats,
            window: window.unwrap_or(2.0),
            width,
            height,
            color: &color,
            split,
            audio_stream,
            meta: &meta,
            rate: drawn["sample_rate"].as_i64().unwrap_or(0),
        });
        return;
    }
    if window.is_some() {
        die("--window needs --at");
    }
    if silence_threshold >= 0.0 {
        die(format!(
            "--silence-threshold is a peak level in dBFS and must be negative, got {}",
            g(silence_threshold)
        ));
    }
    let in_ext = ext_of(&input).to_lowercase();
    let output = output_arg.unwrap_or_else(|| {
        if AUDIO_MEDIA_EXT.contains(&in_ext.as_str()) {
            default_output_ext(&input, "waveform", "mp4")
        } else {
            default_output(&input, "waveform")
        }
    });
    let out_ext = ext_of(&output).to_lowercase();
    if AUDIO_MEDIA_EXT.contains(&out_ext.as_str()) {
        refuse(
            "input",
            "output_extension_audio_only",
            format!(
                "{output}: waveform.py writes a video, and {out_ext} holds sound only; name a video file (.mp4, .mov, .mkv)"
            ),
            None,
            json!({"output": output, "extension": out_ext, "encoders": []}),
        );
    }
    let mut silent_peak: Option<f64> = None;
    if !dry
        && let Some(peak) = measured_peak_dbfs(&input, audio_stream)
        && peak <= silence_threshold
    {
        silent_peak = Some(peak);
        if on_silent == "fail" {
            die_hint(
                format!(
                    "{input} is silent (audio stream {audio_stream} peaks at {} dBFS, at or below --silence-threshold {}): the visualisation would be a flat line",
                    g(peak),
                    g(silence_threshold)
                ),
                "check the audio, or pass --on-silent warn to render it anyway",
            );
        }
    }

    let (mut vis_h, mut vis_y) = (height, 0i64);
    if image.is_some() {
        vis_h = 2i64.max(round_int(height as f64 * vis_height).div_euclid(2) * 2);
        let pos = if position == "center" {
            "centre"
        } else {
            position.as_str()
        };
        vis_y = match pos {
            "top" => 0,
            "centre" => (height - vis_h).div_euclid(2),
            _ => height - vis_h,
        };
    }
    let mut vf = if style == "waveform" {
        format!(
            "showwaves=s={width}x{vis_h}:mode={waveform_mode}:rate={}:split_channels={}:colors={color}",
            g(fps),
            i32::from(split)
        )
    } else {
        format!(
            "showspectrum=s={width}x{vis_h}:mode={}:fps={}",
            if split { "separate" } else { "combined" },
            g(fps)
        )
    };
    if let Some(img) = &image {
        let plate = if image_fit == "cover" {
            format!(
                "scale={width}:{height}:force_original_aspect_ratio=increase,crop={width}:{height},setsar=1"
            )
        } else {
            pad_filters(
                width,
                height,
                if image_fit == "blur" { "blur" } else { "color" },
                &background,
            )
        };
        let plate_v = if dry {
            Value::Null
        } else {
            probe(img, Role::Input)["video"].clone()
        };
        let plate_sq = square_pixels(&plate_v);
        if !plate_sq.is_empty()
            && let Some(n) = square_pixels_note(&plate_v, "--image")
        {
            note(n);
        }
        let mut graph = format!(
            "[1:v]{}{plate},format=rgba[plate];[0:a:{audio_stream}]{vf},format=rgba",
            if plate_sq.is_empty() {
                String::new()
            } else {
                format!("{plate_sq},")
            }
        );
        if opacity < 1.0 {
            graph.push_str(&format!(",colorchannelmixer=aa={}", g(opacity)));
        }
        graph.push_str(&format!(
            "[vis];[plate][vis]overlay=x=(W-w)/2:y={vis_y}:format=auto{}[v]",
            rgb_chain_to_bt709(&Value::Null, "yuv420p")
        ));
        vf = graph;
    } else {
        let mut bg = format!("color=c={background}:s={width}x{height}:r={}", g(fps));
        let mut vis = vf.clone();
        let mut colours: Vec<&str> = vec![background.as_str()];
        if style == "waveform" {
            colours.extend(color.split('|'));
        }
        if draws_chroma(&colours, &Value::Null) {
            bg.push_str(&format!(
                ",format=rgb24{}",
                rgb_chain_to_bt709(&Value::Null, "yuv420p")
            ));
            if style == "waveform" {
                vis.push_str(&rgb_chain_to_bt709(&Value::Null, "yuva420p"));
            } else {
                vis.push_str(",setparams=colorspace=bt709");
            }
        }
        vf = format!("{bg}[bg];[0:a:{audio_stream}]{vis}[vis];[bg][vis]overlay=format=auto");
    }

    let mut cmd = ffmpeg_base();
    cmd.extend(["-i".into(), input.clone()]);
    if let Some(img) = &image {
        cmd.extend(["-framerate".into(), g(fps), "-loop".into(), "1".into()]);
        cmd.extend(still_input_args(img));
        cmd.extend(["-i".into(), img.clone()]);
    }
    cmd.extend(["-filter_complex".into(), vf]);
    if image.is_some() {
        cmd.extend(["-map".into(), "[v]".into()]);
    }
    cmd.extend(["-map".into(), format!("0:a:{audio_stream}")]);
    cmd.extend(video_args(&Value::Null, crf, &preset));
    cmd.extend(aac_args());
    if let Some(d) = meta["duration"].as_f64().filter(|d| *d != 0.0) {
        cmd.extend([
            "-t".into(),
            length_output_t(d, drawn["sample_rate"].as_i64(), false),
        ]);
    }
    cmd.extend(["-shortest".into(), output.clone()]);
    run_ffmpeg(cmd, true);

    let result = probe(&output, Role::Output);
    let v = if truthy(&result["video"]) {
        result["video"].clone()
    } else {
        json!({})
    };
    let mut notes: Vec<Value> = vec![];
    if let Some(peak) = silent_peak {
        warn(
            &format!(
                "{input} is silent (peak {} dBFS); the visualisation is a flat line",
                g(peak)
            ),
            "silent_input",
            vec![("path", json!(input)), ("peak_db", json!(peak))],
        );
        notes.push(json!(format!(
            "the input audio is silent (peak {} dBFS, at or below --silence-threshold {}): the visualisation is a flat line; pass --on-silent fail to refuse instead",
            g(peak),
            g(silence_threshold)
        )));
    }
    let mut duration_ok = true;
    if !dry
        && let (Some(md), Some(rd)) = (
            meta["duration"].as_f64().filter(|d| *d != 0.0),
            result["duration"].as_f64().filter(|d| *d != 0.0),
        )
    {
        duration_ok = (rd - md).abs() <= 0.05;
        if !duration_ok {
            notes.push(json!(format!(
                "the render is {} against {} of audio",
                fmt_secs(Some(rd)),
                fmt_secs(Some(md))
            )));
        }
    }
    let size_ok =
        (v["width"].as_i64() == Some(width) && v["height"].as_i64() == Some(height)) || dry;
    let mut fps_ok = true;
    if !dry && let Some(vfps) = v["fps"].as_f64().filter(|f| *f != 0.0) {
        fps_ok = (vfps - fps).abs() <= 0.01;
        if !fps_ok {
            notes.push(json!(format!(
                "the render is {} fps against the {} fps asked for",
                g(vfps),
                g(fps)
            )));
        }
    }
    let mut extra: Vec<(String, Value)> = vec![
        (
            "silent".into(),
            if dry {
                Value::Null
            } else {
                json!(silent_peak.is_some())
            },
        ),
        (
            "audiogram".into(),
            json!({
                "style": style,
                "background": if image.is_some() { "image" } else { "color" },
                "image": image,
                "position": if image.is_some() { json!(position) } else { Value::Null },
                "vis_height": if image.is_some() { vis_height } else { 1.0 },
                "platform": platform,
                "captions": Value::Null,
                "title": Value::Null,
                "stages": ["waveform"],
                "verified": if dry { false } else { duration_ok && size_ok && fps_ok },
            }),
        ),
    ];
    if !notes.is_empty() {
        extra.push(("notes".into(), Value::Array(notes)));
    }
    info(&format!(
        "wrote {output} ({}, {}x{}, {style}{})",
        fmt_secs(result["duration"].as_f64()),
        py_str(&v["width"]),
        py_str(&v["height"]),
        if image.is_some() { ", audiogram" } else { "" }
    ));
    emit(&output, extra);
}
