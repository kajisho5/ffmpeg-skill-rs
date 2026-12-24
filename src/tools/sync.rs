//! sync: a port of ffmpeg-skill's sync.py. The offset between a reference recording and one or
//! more others, by audio cross-correlation (crate::xcorr, sync.py's own FFT and refinement),
//! optionally with the clock drift measured near the end; and for one source, a synced output:
//! the reference's picture with the second's sound laid on (--replace-audio), or the second
//! shifted to line up (--trim-second).
//! tests/compare.py runs both on the same inputs and compares the results.
//!
//! Not ported yet (refused, exit 2): --plan, --hw, and the environment variables listed in
//! runner::refuse_env.

use crate::analysis::{input_length, sound_clock};
use crate::args::{Opt, Ty, Val, apply_common, common, opt, parse_two_and_more, usage_error};
use crate::decision::{
    KEEP_TOP_BAND, aac_args, audio_codec_for, default_output_ext, frame_rate, grid_at_or_after,
    length_output_t, output_timecode_args_at, seek_margin, silence_filter, stream_starts, truthy,
    video_args,
};
use crate::emit::{emit, emit_none};
use crate::probe::{Role, probe};
use crate::py::{g, round_int};
use crate::round_to;
use crate::runner::{
    default_selection_maps, ext_of, fail_if_classified, ffmpeg_base, probed_maps, refuse_env,
    refuse_output_is_input, run_ffmpeg,
};
use crate::state::{die, info, record_skip, st, warn};
use crate::xcorr::{
    SR, cross_correlate, decode_mono, envelope, measure_offset, py_max, py_min, py_trunc, refine,
};
use serde_json::{Map, Value, json};

const TOOL: &str = "sync";

fn options() -> Vec<Opt> {
    let mut o = vec![
        opt(&["-o", "--output"], "output", Ty::Str, "", Val::None),
        opt(
            &["--max-offset"],
            "max_offset",
            Ty::Float,
            "largest offset searched in seconds, > 0 (default 30)",
            Val::Float(30.0),
        ),
        opt(
            &["--analyze-seconds"],
            "analyze_seconds",
            Ty::Float,
            "seconds of audio read per file, > 0 (default 120, at most 900)",
            Val::Float(120.0),
        ),
        opt(
            &["--step-ms"],
            "step_ms",
            Ty::Float,
            "coarse envelope resolution in ms for the FFT search (default 20)",
            Val::Float(20.0),
        ),
        opt(
            &["--fine-ms"],
            "fine_ms",
            Ty::Float,
            "fine resolution in ms for the refinement pass, 0 to skip (default 1)",
            Val::Float(1.0),
        ),
        opt(
            &["--fix-drift"],
            "fix_drift",
            Ty::Flag,
            "",
            Val::Bool(false),
        ),
        opt(
            &["--drift-window"],
            "drift_window",
            Ty::Float,
            "seconds read at each end for drift, > 0 (default 60)",
            Val::Float(60.0),
        ),
        opt(
            &["--replace-audio"],
            "replace_audio",
            Ty::Flag,
            "",
            Val::Bool(false),
        ),
        opt(
            &["--trim-second"],
            "trim_second",
            Ty::Flag,
            "",
            Val::Bool(false),
        ),
    ];
    o.extend(common(18));
    o
}

struct Args {
    analyze_seconds: f64,
    step_ms: f64,
    fine_ms: f64,
    max_offset: f64,
    fix_drift: bool,
    drift_window: f64,
    writes: bool,
}

struct Measured {
    offset: f64,
    confidence: f64,
    drift_ratio: f64,
    drift: Option<Value>,
    drift_ppm: Value,
    skipped: Value,
}

fn measure_one(reference: &str, path: &str, a: &Args) -> Measured {
    let (mut offset, score) = measure_offset(
        reference,
        path,
        0.0,
        a.analyze_seconds,
        a.step_ms,
        a.max_offset,
        a.fine_ms,
    );
    let mut drift_ratio = 1.0;
    let mut drift_info: Option<Value> = None;
    let mut skipped: Value = Value::Null;
    if a.fix_drift {
        let rm = probe(reference, Role::Input);
        let ref_dur = input_length(&rm, rm["file"].as_str().unwrap_or("the input"));
        let sm = probe(path, Role::Input);
        let sec_dur = input_length(&sm, sm["file"].as_str().unwrap_or("the input"));
        let overlap_end = py_min(ref_dur, sec_dur + offset);
        let head_len = py_min(a.analyze_seconds, overlap_end);
        let tail_start = overlap_end - a.drift_window;
        if tail_start <= head_len / 2.0 + 5.0 {
            skipped = json!("too_short");
            record_skip(
                &format!("{path} too short to measure drift reliably; skipping drift correction"),
                "drift_correction_skipped",
                vec![
                    ("path", json!(path)),
                    ("reason", skipped.clone()),
                    ("overlap_seconds", json!(round_to(overlap_end, 3))),
                    ("drift_window", json!(a.drift_window)),
                ],
            );
        } else {
            let mut ref_start = tail_start;
            let mut sec_start = tail_start - offset;
            if sec_start < 0.0 {
                ref_start -= sec_start;
                sec_start = 0.0;
            }
            let ref_s = decode_mono(reference, a.drift_window, ref_start);
            let oth_s = decode_mono(path, a.drift_window, sec_start);
            let step = 1i64.max(py_trunc(SR as f64 * a.step_ms / 1000.0));
            let (lag, end_score) = cross_correlate(
                &envelope(&ref_s, step),
                &envelope(&oth_s, step),
                py_trunc(2.0 * SR as f64 / step as f64),
            );
            let mut residual = (lag * step) as f64 / SR as f64;
            if a.fine_ms != 0.0 {
                residual = refine(
                    &ref_s,
                    &oth_s,
                    residual,
                    1i64.max(py_trunc(SR as f64 * a.fine_ms / 1000.0)),
                    a.step_ms / 1000.0 * 2.0,
                );
            }
            let head_mid = head_len / 2.0;
            let tail_mid = ref_start + a.drift_window / 2.0;
            let elapsed = tail_mid - head_mid;
            if elapsed > 0.0 && end_score > 0.1 {
                drift_ratio = 1.0 - residual / elapsed;
                offset += (drift_ratio - 1.0) * head_mid;
                let tail = if a.writes {
                    if st().dry_run {
                        "it would be resampled to match in the file this run plans (--dry-run writes nothing)"
                    } else {
                        "it is resampled to match in the file this run writes"
                    }
                } else {
                    "nothing is resampled in this measure-only run (--replace-audio or --trim-second writes the corrected file)"
                };
                drift_info = Some(json!({
                    "residual_at_end_seconds": round_to(residual, 4),
                    "measured_over_seconds": round_to(elapsed, 2),
                    "drift_ppm": round_to((drift_ratio - 1.0) * 1e6, 1),
                    "meaning": format!(
                        "second file runs {:.1} ppm {} ({:.3}s over {:.0}s); {tail}",
                        (drift_ratio - 1.0).abs() * 1e6,
                        if drift_ratio > 1.0 { "long/slow" } else { "short/fast" },
                        residual.abs(),
                        elapsed
                    ),
                    "confidence": round_to(end_score, 3),
                }));
            } else {
                skipped = json!("low_confidence");
                record_skip(
                    &format!(
                        "could not measure drift with confidence for {path}; skipping drift correction"
                    ),
                    "drift_correction_skipped",
                    vec![
                        ("path", json!(path)),
                        ("reason", skipped.clone()),
                        ("confidence", json!(round_to(py_max(0.0, end_score), 3))),
                        ("measured_over_seconds", json!(round_to(elapsed, 2))),
                    ],
                );
            }
        }
    }
    let drift_ppm = drift_info
        .as_ref()
        .map(|d| d["drift_ppm"].clone())
        .unwrap_or(Value::Null);
    Measured {
        offset: round_to(offset, 4),
        confidence: round_to(py_max(0.0, py_min(1.0, score)), 3),
        drift_ratio,
        drift: drift_info,
        drift_ppm,
        skipped,
    }
}

fn sync_meaning(offset: f64) -> String {
    if offset.abs() < 5e-4 {
        return "second starts together with the reference".into();
    }
    format!(
        "second starts {:.3}s {} than reference",
        offset.abs(),
        if offset > 0.0 { "later" } else { "earlier" }
    )
}

fn movflags(cmd: &mut Vec<String>, output: &str) {
    if [".mp4", ".mov", ".m4v"].contains(&ext_of(output).to_lowercase().as_str()) {
        cmd.extend(["-movflags".into(), "+faststart".into()]);
    }
}

pub fn main() {
    refuse_env(TOOL);
    let opts = options();
    let mut p = parse_two_and_more(TOOL, &opts, &[]);
    if p.flag("replace_audio") && p.flag("trim_second") {
        let argv: Vec<String> = crate::args::argv();
        let first_replace = argv.iter().position(|x| x.starts_with("--r")).unwrap_or(0)
            < argv.iter().position(|x| x.starts_with("--t")).unwrap_or(0);
        usage_error(
            TOOL,
            if first_replace {
                "argument --trim-second: not allowed with argument --replace-audio"
            } else {
                "argument --replace-audio: not allowed with argument --trim-second"
            },
        );
    }
    p.vals.insert("crf", Val::Int(18));
    apply_common(TOOL, &opts, &mut p);
    let crf = p.int("crf").unwrap_or(18) as i64;
    let max_offset = p.float("max_offset").unwrap();
    let analyze_seconds = p.float("analyze_seconds").unwrap();
    // A190: --max-offset and --analyze-seconds state "> 0", which apply_common() refuses outside
    if analyze_seconds > 900.0 {
        die(format!(
            "--analyze-seconds {}: the window is decoded into memory; 900 s is the ceiling",
            g(analyze_seconds)
        ));
    }
    let (replace_audio, trim_second) = (p.flag("replace_audio"), p.flag("trim_second"));
    let a = Args {
        analyze_seconds,
        step_ms: p.float("step_ms").unwrap(),
        fine_ms: p.float("fine_ms").unwrap(),
        max_offset,
        fix_drift: p.flag("fix_drift"),
        drift_window: p.float("drift_window").unwrap(),
        writes: replace_audio || trim_second,
    };
    let reference = p.inputs[0].clone();
    let sources: Vec<String> = p.inputs[1..].to_vec();
    for path in std::iter::once(&reference).chain(sources.iter()) {
        if !truthy(&probe(path, Role::Input)["audio"]) {
            die(format!("{path} has no audio stream to correlate"));
        }
    }
    let n_sources = sources.len();
    if a.writes && n_sources > 1 {
        die(format!(
            "--replace-audio/--trim-second write ONE synced output and need exactly one SOURCE; {n_sources} were given. Run ffmpeg-skill sync once per source, or drop the flag and read the offsets JSON."
        ));
    }
    let measured: Vec<Measured> = sources
        .iter()
        .map(|s| measure_one(&reference, s, &a))
        .collect();
    for (path, m) in sources.iter().zip(&measured) {
        if m.confidence < 0.1 {
            warn(
                &format!(
                    "{path}: low correlation confidence; check that it shares an audio event with the reference"
                ),
                "sync_low_confidence",
                vec![("path", json!(path)), ("confidence", json!(m.confidence))],
            );
        }
    }
    let sources_block: Vec<Value> = sources
        .iter()
        .zip(&measured)
        .map(|(path, m)| {
            let mut o = Map::new();
            o.insert("path".into(), json!(path));
            o.insert("offset_s".into(), json!(m.offset));
            o.insert("confidence".into(), json!(m.confidence));
            if a.fix_drift {
                o.insert("drift_ppm".into(), m.drift_ppm.clone());
                o.insert("drift_skipped_reason".into(), m.skipped.clone());
            }
            Value::Object(o)
        })
        .collect();

    let mut result: Vec<(String, Value)> = vec![("reference".into(), json!(reference))];
    let (mut offset, mut drift_ratio, mut drift_info) = (0.0, 1.0, None);
    if n_sources == 1 {
        let m = &measured[0];
        offset = m.offset;
        drift_ratio = m.drift_ratio;
        drift_info = m.drift.clone();
        result.extend([
            ("second".into(), json!(sources[0])),
            ("offset_seconds".into(), json!(offset)),
            ("confidence".into(), json!(m.confidence)),
            ("meaning".into(), json!(sync_meaning(offset))),
            ("sources".into(), Value::Array(sources_block.clone())),
        ]);
        if let Some(d) = &drift_info {
            result.push(("drift".into(), d.clone()));
        }
        if a.fix_drift {
            result.push(("drift_skipped_reason".into(), m.skipped.clone()));
        }
    } else {
        result.push(("sources".into(), Value::Array(sources_block.clone())));
        let parts: Vec<String> = sources_block
            .iter()
            .map(|s| {
                format!(
                    "{}: {:+.3}s (confidence {:.2})",
                    s["path"].as_str().unwrap_or(""),
                    s["offset_s"].as_f64().unwrap_or(0.0),
                    s["confidence"].as_f64().unwrap_or(0.0)
                )
            })
            .collect();
        info(&format!(
            "measured {n_sources} sources against {reference}: {}",
            parts.join(", ")
        ));
    }

    let mut output: Option<String> = None;
    if a.writes {
        let second = sources[0].clone();
        let out = p
            .str("output")
            .filter(|o| !o.is_empty())
            .unwrap_or_else(|| {
                default_output_ext(
                    if replace_audio { &reference } else { &second },
                    "synced",
                    "mp4",
                )
            });
        refuse_output_is_input(
            &out,
            &[reference.clone(), second.clone()],
            "the result would replace the source",
        );
        let delay_ms = round_int(offset * 1000.0);
        let head_trim = if offset < 0.0 { -offset } else { 0.0 };
        let second_meta = probe(&second, Role::Input);
        let has_video = truthy(&second_meta["video"]);
        let sec_sr = second_meta["audio"]["sample_rate"]
            .as_i64()
            .filter(|r| *r != 0)
            .unwrap_or(48000);
        let mut drift_af: Vec<String> = vec![];
        if (drift_ratio - 1.0).abs() > 1e-7 {
            drift_af = vec![
                format!("asetrate={:.6}", sec_sr as f64 * drift_ratio),
                format!("aresample={sec_sr}:{KEEP_TOP_BAND}"),
            ];
        }
        let on_clock: Vec<String> = if stream_starts(&second_meta).1 > 0.0005 {
            vec!["aresample=async=1:first_pts=0".into()]
        } else {
            vec![]
        };
        let second_start = second_meta["start_time"].as_f64().unwrap_or(0.0);
        let second_clock: Vec<String> = if second_start > 0.0 || !on_clock.is_empty() {
            vec![sound_clock(&second_meta, head_trim, true)]
        } else {
            vec![]
        };
        let source_for_line = if replace_audio { &reference } else { &second };

        if replace_audio {
            let ref_meta = probe(&reference, Role::Input);
            let mut cmd = ffmpeg_base();
            if !second_clock.is_empty() {
                let rs = ref_meta["start_time"]
                    .as_f64()
                    .filter(|s| *s != 0.0)
                    .unwrap_or(0.0);
                cmd.extend([
                    "-itsoffset".into(),
                    crate::decision::no_negative_zero(format!("{:.6}", -rs), "0.000000"),
                ]);
            }
            cmd.extend(["-i".into(), reference.clone()]);
            if head_trim > 0.0 {
                cmd.extend(["-ss".into(), format!("{head_trim:.4}")]);
            }
            if !second_clock.is_empty() {
                cmd.push("-copyts".into());
            }
            cmd.extend(
                [
                    "-i", &second, "-map", "0:v:0", "-map", "1:a:0", "-c:v", "copy",
                ]
                .map(String::from),
            );
            movflags(&mut cmd, &out);
            let ref_dur = ref_meta["duration"].as_f64().filter(|d| *d != 0.0);
            let lead: Vec<String> = if offset > 0.0 && round_int(offset * sec_sr as f64) != 0 {
                vec![silence_filter(Some(sec_sr), Some(offset), None)]
            } else {
                vec![]
            };
            let mut af_parts = second_clock.clone();
            af_parts.extend(drift_af.clone());
            af_parts.extend(lead);
            af_parts.push("apad".into());
            cmd.extend(["-af".into(), af_parts.join(",")]);
            cmd.extend(aac_args());
            match ref_dur {
                Some(d) => cmd.extend([
                    "-t".into(),
                    length_output_t(d, second_meta["audio"]["sample_rate"].as_i64(), true),
                ]),
                None => cmd.push("-shortest".into()),
            }
            cmd.push(out.clone());
            let proc = run_ffmpeg(cmd.clone(), false);
            fail_if_classified(&proc, &cmd);
            if proc.code != 0 {
                let mut cmd: Vec<String> = cmd.into_iter().filter(|c| c != "copy").collect();
                let idx = cmd.iter().position(|c| c == "-c:v").unwrap();
                cmd.remove(idx);
                cmd.pop();
                cmd.extend(video_args(
                    &probe(source_for_line, Role::Input),
                    crf,
                    "medium",
                ));
                cmd.push(out.clone());
                run_ffmpeg(cmd, true);
            }
        } else if head_trim > 0.0 && drift_af.is_empty() && !has_video {
            let mut cmd = ffmpeg_base();
            cmd.extend([
                "-ss".into(),
                format!("{head_trim:.4}"),
                "-i".into(),
                second.clone(),
            ]);
            cmd.extend(default_selection_maps(&second_meta, &out));
            cmd.extend(["-c".into(), "copy".into()]);
            movflags(&mut cmd, &out);
            cmd.extend(["-avoid_negative_ts".into(), "make_zero".into(), out.clone()]);
            let proc = run_ffmpeg(cmd.clone(), false);
            fail_if_classified(&proc, &cmd);
            if proc.code != 0 {
                let mut cmd = ffmpeg_base();
                cmd.extend([
                    "-ss".into(),
                    format!("{head_trim:.4}"),
                    "-i".into(),
                    second.clone(),
                ]);
                cmd.extend(default_selection_maps(&second_meta, &out));
                if has_video {
                    cmd.extend(video_args(
                        &probe(source_for_line, Role::Input),
                        crf,
                        "medium",
                    ));
                }
                cmd.extend(audio_codec_for(&out, None));
                cmd.push(out.clone());
                run_ffmpeg(cmd, true);
            }
        } else {
            let mut cmd = ffmpeg_base();
            let mut out_seek: Vec<String> = vec![];
            if head_trim > 0.0 {
                let m = seek_margin(&second_meta, head_trim);
                cmd.extend(["-ss".into(), format!("{:.6}", head_trim - m)]);
                if m > 0.0 {
                    let r = if drift_af.is_empty() {
                        1.0
                    } else {
                        drift_ratio
                    };
                    out_seek = vec!["-ss".into(), format!("{:.6}", m / r)];
                }
            }
            cmd.extend(["-i".into(), second.clone()]);
            cmd.extend(out_seek);
            // a picture that moves leaves a subtitle track behind: neither the margin's -ss nor tpad moves
            // its cues
            let moved = has_video && (head_trim > 0.0 || delay_ms > 0 || !drift_af.is_empty());
            cmd.extend(if moved && truthy(&second_meta["subtitle_streams"]) {
                probed_maps(&second_meta)
            } else {
                default_selection_maps(&second_meta, &out)
            });
            let mut af_parts = on_clock.clone();
            af_parts.extend(drift_af.clone());
            if offset > 0.0 && round_int(offset * sec_sr as f64) != 0 {
                af_parts.push(silence_filter(Some(sec_sr), Some(offset), None));
            }
            if has_video {
                let mut vf: Vec<String> = vec![];
                if delay_ms > 0 {
                    vf.push(format!("tpad=start_duration={offset:.4}"));
                }
                if !drift_af.is_empty() {
                    vf.push(format!("setpts=PTS/{drift_ratio:.9}"));
                }
                if !vf.is_empty() {
                    cmd.extend(["-vf".into(), vf.join(",")]);
                }
                cmd.extend(video_args(
                    &probe(source_for_line, Role::Input),
                    crf,
                    "medium",
                ));
                let (v0, rate) = (stream_starts(&second_meta).0, frame_rate(&second_meta));
                let first = if head_trim > 0.0 {
                    let t = round_to(head_trim, 4);
                    grid_at_or_after(if t > v0 { t } else { v0 }, v0, rate) - v0
                } else if delay_ms > 0 {
                    -offset
                } else {
                    0.0
                };
                cmd.extend(output_timecode_args_at(&second_meta, Some(first), None));
            }
            if !af_parts.is_empty() {
                cmd.extend(["-af".into(), af_parts.join(",")]);
            }
            cmd.extend(audio_codec_for(&out, None));
            cmd.push(out.clone());
            run_ffmpeg(cmd, true);
        }
        info(&format!("wrote {out}"));
        output = Some(out);
    }

    if st().json {
        match &output {
            Some(o) => {
                let seen = if trim_second { &sources[0] } else { &reference };
                result.push(("picture_from".into(), json!([seen])));
                emit(o, result)
            }
            None => emit_none(result),
        }
    } else if n_sources == 1 {
        let m = &measured[0];
        println!(
            "offset: {:+.3}s ({}), confidence {:.2}",
            offset,
            sync_meaning(offset),
            m.confidence
        );
        if let Some(d) = &drift_info {
            println!(
                "drift: {:+.1} ppm ({:+.3}s over {:.0}s), confidence {:.2}",
                d["drift_ppm"].as_f64().unwrap_or(0.0),
                d["residual_at_end_seconds"].as_f64().unwrap_or(0.0),
                d["measured_over_seconds"].as_f64().unwrap_or(0.0),
                d["confidence"].as_f64().unwrap_or(0.0)
            );
        }
        if let Some(o) = &output {
            println!("{o}");
        }
    } else {
        for s in &sources_block {
            let mut line = format!(
                "{}: {:+.3}s, confidence {:.2}",
                s["path"].as_str().unwrap_or(""),
                s["offset_s"].as_f64().unwrap_or(0.0),
                s["confidence"].as_f64().unwrap_or(0.0)
            );
            if a.fix_drift && !s["drift_ppm"].is_null() {
                line.push_str(&format!(
                    ", drift {:+.1} ppm",
                    s["drift_ppm"].as_f64().unwrap_or(0.0)
                ));
            }
            println!("{line}");
        }
    }
}
