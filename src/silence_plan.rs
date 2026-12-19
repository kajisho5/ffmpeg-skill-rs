//! What silence.py takes from cut.py: the kept ranges re-cut from the source as
//! `cut.py --segments --accurate` cuts them (cut.join_from_source with no declick fade): each
//! range its own seeked input, both streams cut on the same frame-grid bounds and shifted by one
//! constant, the sound padded to the range's origin, at most 32 ranges per ffmpeg call (more are
//! encoded as Matroska chunks with PCM sound and joined by stream copy).

use crate::analysis::{PROBED_AUDIO, PROBED_VIDEO, sound_clock};
use crate::decision::{
    aac_args, audio_codec_for, audio_codec_of, cfr_args, concat_list_line, grid_at_or_after,
    truthy, video_args,
};
use crate::runner::{
    ext_of, ffmpeg_base, require_tool, run_ffmpeg, run_quiet, with_mapped_chapters,
};
use crate::state::{die_with, parse_py_float, st};
use serde_json::{Map, Value};

/// cut.JOIN_CHUNK: the most ranges one ffmpeg call re-cuts.
pub const JOIN_CHUNK: usize = 32;

/// decision.is_audio_output(path): an audio-only container this skill writes.
pub fn is_audio_output(path: &str) -> bool {
    audio_codec_of(&ext_of(path).to_lowercase()).is_some()
}

/// os.path.join(a, b) for a relative `b`.
pub fn os_path_join(a: &str, b: &str) -> String {
    if b.starts_with('/') {
        return b.to_string();
    }
    if a.is_empty() || a.ends_with('/') {
        format!("{a}{b}")
    } else {
        format!("{a}/{b}")
    }
}

pub fn fin(v: &Value) -> Option<f64> {
    v.as_f64().filter(|x| x.is_finite())
}

/// emit.own_end(stream): where one probed stream ends on the file's own timestamps.
pub fn own_end(s: &Value) -> Option<f64> {
    if let Some(d) = fin(&s["duration"])
        && d > 0.0
    {
        return Some(fin(&s["start_time"]).unwrap_or(0.0) + d);
    }
    crate::analysis::own_length(s)?;
    fin(&s["tagged_duration"])
}

/// cut.file_origin(src): the file's format start_time as ffprobe prints it (0 when unread).
pub fn cut_file_origin(src: &str) -> f64 {
    let cmd: Vec<String> = [
        require_tool("ffprobe").as_str(),
        "-v",
        "error",
        "-show_entries",
        "format=start_time",
        "-of",
        "csv=p=0",
        src,
    ]
    .map(String::from)
    .to_vec();
    let out = run_quiet(cmd);
    let t = crate::analysis::py_strip(&out.stdout);
    if t.is_empty() {
        return 0.0;
    }
    parse_py_float(t).unwrap_or(0.0)
}

/// decision.seek_margin(meta, at): how far before `at` an input seek starts.
pub fn seek_margin(meta: &Value, at: f64) -> f64 {
    let fmt = meta["format"].as_str().unwrap_or("");
    let by_ts = fmt.split(',').any(|f| f == "mpegts" || f == "mpeg");
    let m = if by_ts { 10.0 } else { 1.0 };
    0.0f64.max(if at < m { at } else { m })
}

/// decision.graph_with_cfr(graph, label, meta): the conform's fps filter after `label`.
pub fn graph_with_cfr(graph: String, label: &str, meta: &Value) -> (String, String) {
    let args = cfr_args(meta, None);
    if args.is_empty() {
        return (graph, label.to_string());
    }
    let rate = &args[args.iter().position(|a| a == "-r").unwrap() + 1];
    let bare = label.trim_matches(|c| c == '[' || c == ']');
    (
        format!("{graph};[{bare}]fps={rate}[{bare}cfr]"),
        format!("[{bare}cfr]"),
    )
}

/// timeline.output_timecode_args(meta, None): a join carries no start timecode.
fn no_timecode_args(meta: &Value) -> Vec<String> {
    let tc = &meta["timecode"];
    let fps = meta["video"]["fps"].as_f64().unwrap_or(0.0);
    if !truthy(&tc["value"]) || fps == 0.0 {
        return vec![];
    }
    st().expected_timecode = Some(String::new());
    ["-metadata:s:v:0", "timecode=", "-metadata", "timecode="]
        .map(String::from)
        .to_vec()
}

/// cut.encode_args(meta, dst, crf, preset)
fn encode_args(meta: &Value, dst: &str, crf: i64, preset: &str) -> Vec<String> {
    if is_audio_output(dst) || !truthy(&meta["video"]) {
        let mut a = vec!["-vn".to_string()];
        a.extend(audio_codec_for(dst, None));
        return a;
    }
    let mut a = video_encode_args(meta, crf, preset);
    a.extend(aac_args());
    a
}

fn video_encode_args(meta: &Value, crf: i64, preset: &str) -> Vec<String> {
    let mut a = video_args(meta, crf, preset);
    a.extend(cfr_args(meta, None));
    a
}

/// runner.segments_map(segments) applied to `t`.
pub fn segments_map(segments: &[(f64, f64)], t: f64) -> f64 {
    let mut sum = 0.0;
    for (s, e) in segments {
        let x = t - s;
        let x = if x > 0.0 { x } else { 0.0 };
        let len = e - s;
        sum += if len < x { len } else { x };
    }
    sum
}

/// cut._fraction_rate(text)
pub fn fraction_rate(text: &str) -> Option<f64> {
    let (num, den) = match text.split_once('/') {
        Some((n, d)) => (n, d),
        None => (text, ""),
    };
    let n = parse_py_float(num)?;
    let d = if den.is_empty() {
        1.0
    } else {
        parse_py_float(den)?
    };
    if d == 0.0 {
        return None;
    }
    Some(n / d)
}

struct Chunk<'a> {
    src: &'a str,
    meta: &'a Value,
    crf: i64,
    preset: &'a str,
    has_v: bool,
    vend: Option<f64>,
    hold: &'a [usize],
    low: Option<i64>,
}

/// cut._join_chunk(): `segments` re-cut into one file through the concat filter; the codec
/// arguments it encoded with.
fn join_chunk(
    c: &Chunk,
    segments: &[(f64, f64)],
    dst: &str,
    intermediate: bool,
    first: usize,
) -> Vec<String> {
    let meta = c.meta;
    let has_a = truthy(&meta["audio"]);
    let has_v = c.has_v;
    let clock = !has_v && truthy(&meta["start_time"]);
    let mut cmd = ffmpeg_base();
    if clock {
        cmd.push("-copyts".into());
    }
    let mut graph: Vec<String> = vec![];
    let mut pads = String::new();
    let video = &meta["video"];
    let rate_arg = if has_v {
        video["r_frame_rate"].as_str().filter(|s| !s.is_empty())
    } else {
        None
    };
    let fps = video["fps"].as_f64().unwrap_or(0.0);
    let rate = match rate_arg {
        Some(r) => fraction_rate(r).unwrap_or(fps),
        None => fps,
    };
    let v0 = if has_v && rate != 0.0 {
        video["start_time"].as_f64().unwrap_or(0.0) - cut_file_origin(c.src)
    } else {
        0.0
    };
    for (i, (s, e)) in segments.iter().enumerate() {
        let (s, e) = (*s, *e);
        let d = e - s;
        let m = seek_margin(meta, s);
        cmd.extend([
            "-ss".into(),
            format!("{:.6}", s - m),
            "-t".into(),
            format!("{:.6}", m + d + 1.0),
            "-reinit_filter".into(),
            "0".into(),
            "-i".into(),
            c.src.to_string(),
        ]);
        let (mut a, mut b, mut half) = (m, m + d, 0.0);
        if has_v && rate != 0.0 {
            a = m + (grid_at_or_after(s, v0, rate) - s);
            b = m + (grid_at_or_after(e, v0, rate) - s);
            half = 0.5 / rate;
        }
        if has_v {
            let pad = if c.hold.contains(&(first + i)) {
                format!(
                    "tpad=stop_mode=clone:stop_duration={:.6},",
                    e - c.vend.unwrap_or(0.0) + 1.0
                )
            } else {
                String::new()
            };
            graph.push(format!(
                "[{i}:{PROBED_VIDEO}]{pad}trim=start={:.6}:end={:.6},setpts=PTS-{a:.6}/TB[v{i}]",
                a - half,
                b - half
            ));
            pads.push_str(&format!("[v{i}]"));
        }
        if has_a {
            // no declick fade: silence.py sets cut.DECLICK_S to 0
            let head = if clock {
                format!("{},", sound_clock(meta, s - m, true))
            } else {
                String::new()
            };
            graph.push(format!(
                "[{i}:{PROBED_AUDIO}]{head}atrim=start={a:.6}:end={b:.6},asetpts=PTS-{a:.6}/TB,aresample=async=1:first_pts=0[a{i}]"
            ));
            pads.push_str(&format!("[a{i}]"));
        }
    }
    let outs = format!(
        "{}{}",
        if has_v { "[v]" } else { "" },
        if has_a { "[a]" } else { "" }
    );
    graph.push(format!(
        "{pads}concat=n={}:v={}:a={}{outs}",
        segments.len(),
        i32::from(has_v),
        i32::from(has_a)
    ));
    let joined = graph.join(";");
    let (mut fc, mut vpad) = if has_v {
        let (g, l) = graph_with_cfr(joined, "[v]", meta);
        (g, Some(l))
    } else {
        (joined, None)
    };
    if let (Some(low), true) = (c.low, has_v) {
        fc = format!(
            "{fc};{}scale=-2:{low}[vlow]",
            vpad.clone().unwrap_or_default()
        );
        vpad = Some("[vlow]".into());
    }
    cmd.extend(["-filter_complex".into(), fc]);
    for pad in [vpad, has_a.then(|| "[a]".to_string())]
        .into_iter()
        .flatten()
    {
        cmd.extend(["-map".into(), pad]);
    }
    let codec = if intermediate {
        let mut a = if has_v {
            video_encode_args(meta, c.crf, c.preset)
        } else {
            vec!["-vn".into()]
        };
        a.extend(["-c:a".into(), "pcm_s24le".into()]);
        a
    } else {
        encode_args(meta, dst, c.crf, c.preset)
    };
    let rate_out: Vec<String> = match rate_arg {
        Some(r) if has_v && rate != 0.0 && !codec.iter().any(|x| x == "-r") => {
            vec!["-r".into(), r.to_string()]
        }
        _ => vec![],
    };
    if !intermediate {
        cmd = with_mapped_chapters(cmd, meta, |t| segments_map(segments, t), None);
    }
    cmd.extend(["-sn".into(), "-dn".into()]);
    cmd.extend(codec.clone());
    cmd.extend(rate_out);
    if !intermediate && has_v {
        cmd.extend(no_timecode_args(meta));
    }
    cmd.push(dst.to_string());
    run_ffmpeg(cmd, true);
    codec
}

/// probe.stream_signature(doc) of one part, from ffprobe; None when ffprobe cannot read it.
fn join_signature(path: &str) -> Option<Vec<Map<String, Value>>> {
    let cmd: Vec<String> = [
        require_tool("ffprobe").as_str(),
        "-v",
        "error",
        "-show_data_hash",
        "sha256",
        "-show_streams",
        "-show_format",
        "-of",
        "json",
        path,
    ]
    .map(String::from)
    .to_vec();
    let out = run_quiet(cmd);
    if out.code != 0 {
        return None;
    }
    let doc: Value = serde_json::from_str(&out.stdout).ok()?;
    let streams = doc.get("streams")?.as_array()?.clone();
    let mut sig = vec![];
    for s in &streams {
        let kind = s["codec_type"].as_str();
        let mut entry = Map::new();
        entry.insert("type".into(), s["codec_type"].clone());
        entry.insert("extradata_hash".into(), s["extradata_hash"].clone());
        let fields: &[&str] = match kind {
            Some("video") => &[
                "codec_name",
                "profile",
                "pix_fmt",
                "width",
                "height",
                "r_frame_rate",
                "time_base",
                "sample_aspect_ratio",
                "color_space",
                "color_range",
                "color_transfer",
                "color_primaries",
            ],
            Some("audio") => &[
                "codec_name",
                "profile",
                "sample_rate",
                "channels",
                "time_base",
            ],
            _ => &["codec_name"],
        };
        for f in fields {
            entry.insert((*f).into(), s[*f].clone());
        }
        if kind == Some("video") {
            let rot = s["side_data_list"]
                .as_array()
                .and_then(|l| {
                    l.iter()
                        .find(|sd| sd.get("rotation").is_some())
                        .map(|sd| sd["rotation"].clone())
                })
                .unwrap_or(Value::Null);
            entry.insert("rotation".into(), rot);
        }
        sig.push(entry);
    }
    Some(sig)
}

/// probe.signatures_match(sigs, ext)
fn signatures_match(sigs: &[Option<Vec<Map<String, Value>>>], ext: &str) -> bool {
    if sigs.is_empty() || sigs.iter().any(|s| s.is_none()) {
        return false;
    }
    let first = sigs[0].as_ref().unwrap();
    for sig in &sigs[1..] {
        let sig = sig.as_ref().unwrap();
        if sig.len() != first.len() {
            return false;
        }
        for (a, b) in first.iter().zip(sig) {
            let strip = |m: &Map<String, Value>| {
                let mut m = m.clone();
                m.remove("extradata_hash");
                m
            };
            if strip(a) != strip(b) {
                return false;
            }
            let (ha, hb) = (&a["extradata_hash"], &b["extradata_hash"]);
            if truthy(ha) || truthy(hb) {
                if ha != hb {
                    return false;
                }
            } else {
                let codec = a["codec_name"].as_str().unwrap_or("");
                if !(codec.starts_with("pcm_")
                    || ["mp3", "mp2", "vp8", "vp9"].contains(&codec)
                    || [".ts", ".m2ts", ".mts"].contains(&ext.to_lowercase().as_str()))
                {
                    return false;
                }
            }
        }
    }
    true
}

/// cut.join_from_source(src, segments, dst, meta, crf, preset, tmp, low): every range re-cut
/// from the source and encoded once (DECLICK_S = 0, as silence.py sets it).
#[allow(clippy::too_many_arguments)]
pub fn join_from_source(
    src: &str,
    segments: &[(f64, f64)],
    dst: &str,
    meta: &Value,
    crf: i64,
    preset: &str,
    tmp: &str,
    low: Option<i64>,
) {
    let has_v = truthy(&meta["video"]) && !is_audio_output(dst);
    let vend = if has_v {
        own_end(&meta["video"]).map(|e| e - cut_file_origin(src))
    } else {
        None
    };
    let n = segments.len();
    let hold: Vec<usize> = segments[..n.saturating_sub(1)]
        .iter()
        .enumerate()
        .filter(|(_, (_, e))| vend.is_some_and(|v| *e > v + 1e-6))
        .map(|(k, _)| k)
        .collect();
    let mut c = Chunk {
        src,
        meta,
        crf,
        preset,
        has_v,
        vend,
        hold: &hold,
        low,
    };
    if n <= JOIN_CHUNK {
        join_chunk(&c, segments, dst, false, 0);
        return;
    }
    c.low = None;
    let ext = {
        let e = ext_of(dst).to_lowercase();
        if e.is_empty() { ".mp4".to_string() } else { e }
    };
    let mut tag: Vec<String> = vec![];
    let mut chunks: Vec<String> = vec![];
    for k in (0..n).step_by(JOIN_CHUNK) {
        let chunk = os_path_join(tmp, &format!("chunk{:03}.mkv", k / JOIN_CHUNK));
        let args = join_chunk(&c, &segments[k..(k + JOIN_CHUNK).min(n)], &chunk, true, k);
        if let Some(i) = args.iter().position(|a| a == "-tag:v") {
            tag = args[i..(i + 2).min(args.len())].to_vec();
        }
        chunks.push(chunk);
    }
    if !st().dry_run {
        let sigs: Vec<_> = chunks.iter().map(|p| join_signature(p)).collect();
        if !signatures_match(&sigs, ".mkv") {
            die_with(
                "ffmpeg",
                format!(
                    "the re-encoded chunks of this join came out with different stream parameters, so they cannot be joined safely; cut at most {JOIN_CHUNK} segments per run and join the results with join.py"
                ),
                Default::default(),
            );
        }
    }
    let listfile = os_path_join(tmp, "chunks.txt");
    let body: String = chunks.iter().map(|p| concat_list_line(p) + "\n").collect();
    let _ = std::fs::write(&listfile, body);
    let audio: Vec<String> = if !truthy(&meta["audio"]) {
        vec![]
    } else if has_v {
        aac_args()
    } else {
        audio_codec_for(dst, None)
    };
    let mut base = ffmpeg_base();
    base.extend(["-f", "concat", "-safe", "0", "-i", &listfile].map(String::from));
    let mut cmd = with_mapped_chapters(base, meta, |t| segments_map(segments, t), None);
    let movie = [".mp4", ".mov", ".m4v"].contains(&ext.as_str());
    if has_v {
        cmd.extend(["-c:v".into(), "copy".into()]);
        if movie {
            cmd.extend(tag);
        }
    } else {
        cmd.push("-vn".into());
    }
    cmd.extend(audio);
    if movie && has_v {
        cmd.extend(["-movflags".into(), "+faststart".into()]);
    }
    if has_v {
        cmd.extend(no_timecode_args(meta));
    }
    cmd.push(dst.to_string());
    run_ffmpeg(cmd, true);
}

/// json.dumps(v, indent=2): the pretty form with every non-ASCII character escaped.
pub fn dumps_ascii(v: &Value) -> String {
    let mut out = String::new();
    for ch in crate::pretty(v).chars() {
        if (ch as u32) < 0x80 {
            out.push(ch);
        } else {
            let mut buf = [0u16; 2];
            for u in ch.encode_utf16(&mut buf) {
                out.push_str(&format!("\\u{u:04x}"));
            }
        }
    }
    out
}
