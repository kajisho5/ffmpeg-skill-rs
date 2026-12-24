//! Doing what was planned: the letters' films, the sound, and the one encode.

use super::captions::{self, Written};
use super::graph::{begin_at, dimmed, framed, squared, sum};
use super::level::Sound;
use super::sound::{self, Level};
use super::source::Source;
use editing::captions::{band, top};
use editing::pace;
use editing::plan::Plan;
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
        let cut = sound::cut(src, &spans);
        (made.level, finished) = sound::deliver(&cut, lufs, -1.0, &work, &at("sound.m4a"), false);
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
    let first = plan.pieces[0].0;
    let open = src.open_at(src.time(first));
    let rate = format!("{}/{}", src.rate.0, src.rate.1);
    let choose = sum(plan
        .pieces
        .iter()
        .map(|(x, y)| format!("between(n,{},{})", x - first, y - 1 - first)));
    let window = framed(src.shown, &plan.window, (w, h), src);
    let (square, light) = (squared(src), dimmed(src));
    let mut graph = format!(
        "[0:V:0]{}{square}fps={rate}:start_time=0,select='{choose}',setpts=N*{}/({}*TB),{window}{light},setsar=1,format=yuv420p[p0]",
        begin_at(open.at),
        src.rate.1,
        src.rate.0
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
    cmd.extend(open.options);
    let last_used = plan.pieces[plan.pieces.len() - 1].1;
    cmd.extend([
        "-t".into(),
        format!("{:.6}", src.time(last_used - first) + 0.5 + open.early),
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
