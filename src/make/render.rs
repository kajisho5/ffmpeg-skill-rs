//! Doing what was planned: the letters' films, the sound, and the one encode.

use super::captions::{self, Written};
use super::level::Sound;
use super::sound::{self, Level};
use super::source::Source;
use editing::camera::Move;
use editing::captions::{band, top};
use editing::pace;
use editing::plan::Plan;
use ffskill::analysis::square_pixels;
use ffskill::runner::{ffmpeg_base, make_temp_dir, remove_temp_dir, run_ffmpeg};
use ffskill::state::st;
use senses::letters::Letters;
use senses::voice;

/// How the picture is encoded.
pub struct How {
    pub crf: String,
    pub preset: String,
}

#[derive(Default)]
pub struct Made {
    pub level: Option<Level>,
    /// The longest rest between two stretches of speech, heard in the finished sound.
    pub longest_rest: Option<f64>,
    /// The captions, and the box they fill in the frame at their widest.
    pub captions: Option<(Written, (u32, u32, u32, u32))>,
}

pub fn render(
    src: &Source,
    plan: &Plan,
    room: f64,
    lufs: f64,
    how: &How,
    letters: &mut Letters,
    output: &str,
) -> Made {
    let work = make_temp_dir("make-");
    let at = |name: &str| format!("{work}/{name}");
    let frame = &plan.frame;
    let mut made = Made::default();
    let mut films: Vec<(String, (u32, u32))> = vec![];
    if !plan.pages.is_empty() {
        let w = captions::film(
            &plan.pages,
            frame,
            &plan.look,
            room,
            letters,
            &at("captions.mov"),
        );
        let top = top(frame, band(frame, &plan.look).1, plan.captions_at);
        films.push((at("captions.mov"), (0, top)));
        let (x, y, cw, ch) = w.filled;
        made.captions = Some((w, (x, top + y, cw, ch)));
    }
    if let Some(t) = &plan.title {
        let (_, h) = captions::title_film(t, frame, letters, &at("title.mov"));
        films.push((at("title.mov"), (0, top(frame, h, t.at))));
    }
    let mut finished: Sound = vec![];
    if src.sound {
        let mut n = 0;
        let sample = |f: u64| (src.time(f) * sound::RATE as f64).round() as u64;
        let spans: Vec<(u64, u64)> = plan
            .pieces
            .iter()
            .map(|(x, y)| {
                // the lengths add up on the finished clip's own clock, so nothing drifts
                let long = sample(n + y - x) - sample(n);
                n += y - x;
                (sample(*x), sample(*x) + long)
            })
            .collect();
        let cut = sound::cut(&src.path, &spans);
        (made.level, finished) = sound::deliver(&cut, lufs, -1.0, &work, &at("sound.m4a"));
    }
    let sound_file = src.sound.then(|| at("sound.m4a"));
    let cmd = encode(src, plan, &films, sound_file, how, output);
    st().duration_hint = Some(plan.seconds());
    // while the picture is encoded, the finished sound is listened to once more: the rests left are
    // heard in it, not worked out from what was cut
    made.longest_rest = std::thread::scope(|s| {
        let ear = (!finished.is_empty() && !st().dry_run).then(|| {
            s.spawn(|| {
                let pcm = sound::thinned(&finished);
                let said = pace::speech(&pcm, &voice::chances(&pcm), &[]);
                (!said.is_empty())
                    .then(|| said.windows(2).map(|p| p[1].0 - p[0].1).fold(0.0, f64::max))
            })
        });
        run_ffmpeg(cmd, true);
        ear.and_then(|e| e.join().ok().flatten())
    });
    if std::env::var("FFMPEG_SKILL_TIMES").is_ok_and(|v| v == "keep") {
        eprintln!(
            "kept {work}: {}",
            st().commands.last().cloned().unwrap_or_default()
        );
        st().temp_dirs.retain(|d| *d != work);
    } else {
        remove_temp_dir(&work);
    }
    made
}

/// `between(n,a,b)*value` for each stretch, added up: one flat sum, so its length never makes it too
/// deep for ffmpeg to read.
fn sum(parts: impl Iterator<Item = String>) -> String {
    let all: Vec<String> = parts.collect();
    if all.is_empty() {
        "0".into()
    } else {
        all.join("+")
    }
}

fn number(v: f64) -> String {
    let t = format!("{v:.4}");
    let t = t.trim_end_matches('0').trim_end_matches('.');
    if t.is_empty() || t == "-0" {
        "0".into()
    } else {
        t.into()
    }
}

/// Where the crop's edge is, in pixels of a picture `long` along the way it moves, as an expression
/// of the frame's number.
fn edge(moves: &[Move], long: f64) -> String {
    if moves.iter().all(|m| m.x0 == moves[0].x0 && m.x1 == m.x0) {
        return number((moves[0].x0 * long).round());
    }
    sum(moves.iter().map(|m| {
        let (a, b, last) = (m.x0 * long, m.x1 * long, m.to - 1);
        let on = format!("between(n,{},{last})", m.from);
        if m.x0 == m.x1 || m.to <= m.from + 1 {
            format!("{on}*{}", number(a))
        } else {
            let each = (b - a) / (m.to - m.from) as f64;
            format!("{on}*({}+(n-{})*{each:.6})", number(a), m.from)
        }
    }))
}

/// The kept pieces, framed, with the films laid over them and the sound beside.
fn encode(
    src: &Source,
    plan: &Plan,
    films: &[(String, (u32, u32))],
    sound: Option<String>,
    how: &How,
    output: &str,
) -> Vec<String> {
    let (w, h) = (plan.frame.width, plan.frame.height);
    let (sw, sh) = (src.shown.0 as f64, src.shown.1 as f64);
    let first = plan.pieces[0].0;
    let rate = format!("{}/{}", src.rate.0, src.rate.1);
    let choose = sum(plan
        .pieces
        .iter()
        .map(|(x, y)| format!("between(n,{},{})", x - first, y - 1 - first)));
    let square = square_pixels(&src.meta["video"]);
    let square = if square.is_empty() {
        String::new()
    } else {
        format!("{square},")
    };
    let scale = |w: String, h: String| {
        format!("scale={w}:{h}:flags=lanczos:out_color_matrix=bt709:out_range=tv")
    };
    let two = |v: f64| (v / 2.0).round() * 2.0;
    let moves = &plan.window.path.moves;
    let part = plan.window.part;
    let window = if part > 0.9999 {
        scale(w.to_string(), h.to_string())
    } else if moves.iter().any(|m| m.x0 != m.x1) {
        // scaled before it is cropped, so a slow move goes by single pixels
        if plan.window.across {
            let full = two(sw * h as f64 / sh);
            format!(
                "{},crop={w}:{h}:x='{}':y=0",
                scale(number(full), h.to_string()),
                edge(moves, full)
            )
        } else {
            let full = two(sh * w as f64 / sw);
            format!(
                "{},crop={w}:{h}:x=0:y='{}'",
                scale(w.to_string(), number(full)),
                edge(moves, full)
            )
        }
    } else if plan.window.across {
        let cut = format!(
            "crop={}:{}:x='{}':y=0",
            number(two(sw * part)),
            src.shown.1 / 2 * 2,
            edge(moves, sw)
        );
        format!("{cut},{}", scale(w.to_string(), h.to_string()))
    } else {
        let cut = format!(
            "crop={}:{}:x=0:y='{}'",
            src.shown.0 / 2 * 2,
            number(two(sh * part)),
            edge(moves, sh)
        );
        format!("{cut},{}", scale(w.to_string(), h.to_string()))
    };
    let mut graph = format!(
        "[0:V:0]{square}fps={rate}:start_time=0,select='{choose}',setpts=N*{}/({}*TB),{window},setsar=1,format=yuv420p[p0]",
        src.rate.1, src.rate.0
    );
    for (i, (_, (x, y))) in films.iter().enumerate() {
        let input = 1 + usize::from(sound.is_some()) + i;
        graph.push_str(&format!(
            ";[{input}:v:0]scale=out_color_matrix=bt709:out_range=tv,format=yuva420p[f{i}];\
             [p{i}][f{i}]overlay={x}:{y}:eof_action=pass:format=yuv420[p{}]",
            i + 1
        ));
    }
    let mut cmd = ffmpeg_base();
    if first > 0 {
        cmd.extend(["-ss".into(), format!("{:.6}", src.time(first))]);
    }
    let last_used = plan.pieces[plan.pieces.len() - 1].1;
    cmd.extend([
        "-t".into(),
        format!("{:.6}", src.time(last_used - first) + 0.5),
    ]);
    cmd.extend(["-i".into(), src.path.clone()]);
    for f in sound.iter().chain(films.iter().map(|f| &f.0)) {
        cmd.extend(["-i".into(), f.clone()]);
    }
    cmd.extend([
        "-filter_complex".into(),
        graph,
        "-map".into(),
        format!("[p{}]", films.len()),
    ]);
    if sound.is_some() {
        cmd.extend(["-map", "1:a:0", "-c:a", "copy"].map(String::from));
    }
    cmd.extend(
        [
            "-c:v",
            "libx264",
            "-crf",
            &how.crf,
            "-preset",
            &how.preset,
            "-profile:v",
            "high",
            "-pix_fmt",
            "yuv420p",
            "-colorspace",
            "bt709",
            "-color_primaries",
            "bt709",
            "-color_trc",
            "bt709",
            "-color_range",
            "tv",
            "-r",
            &rate,
            "-frames:v",
            &plan.frame.frames.to_string(),
            "-map_metadata",
            "-1",
            "-movflags",
            "+faststart",
            output,
        ]
        .map(String::from),
    );
    cmd
}
