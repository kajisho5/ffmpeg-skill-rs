//! `edit`: say what should be different about a video. However many wishes there are, they are done in
//! one encode; what nothing is said about is taken over as it is; and the written file is checked
//! against every wish that can be measured. The answer is two or three lines.

pub mod out;
mod picture;
mod sound;
mod wish;
mod work;

use crate::make::cache::short as few;
use crate::make::checks::Condition;
use crate::make::level;
use crate::make::sound as track;
use ffskill::probe::{Role, probe};
use ffskill::runner::{
    ffmpeg_base, make_temp_dir, refuse_output_is_input, remove_temp_dir, run_ffmpeg,
};
use ffskill::state::{die_hint, note, st};
use out::{Kind, Quality};
use serde_json::{Map, Value, json};
use wish::Wish;
use work::Work;

/// Verbs people use for one wish, and what they add to the call.
#[rustfmt::skip]
const VERBS: &[(&str, &[&str])] = &[
    ("trim", &[]), ("clip", &[]), ("resize", &[]), ("scale", &[]), ("rotate", &[]), ("flip", &[]),
    ("convert", &[]), ("transcode", &[]), ("concat", &[]), ("merge", &[]), ("speed", &[]), ("fade", &[]),
    ("subtitle", &[]), ("subtitles", &[]), ("watermark", &[]), ("volume", &[]),
    ("mute", &["--mute"]),
    ("grayscale", &["--grayscale"]),
    ("normalize", &["--normalize"]),
    ("vertical", &["--frame", "9:16"]),
    ("letterbox", &["--bars"]),
    ("compress", &["--smaller"]),
    ("gif", &["--as", "gif"]),
    ("thumbnail", &["--as", "jpg"]),
    ("screenshot", &["--as", "jpg"]),
    ("extract-audio", &["--as", "mp3"]),
];

pub fn verb(name: &str) -> Option<&'static [&'static str]> {
    VERBS.iter().find(|v| v.0 == name).map(|v| v.1)
}

pub fn main() {
    let words = ffskill::args::argv();
    if words.is_empty() || words.iter().any(|a| a == "-h" || a == "--help") {
        print!("{}", wish::help());
        std::process::exit(if words.is_empty() { 2 } else { 0 });
    }
    let w = wish::read();
    let inputs: Vec<String> = w.inputs.iter().map(|i| i.path.clone()).collect();
    let mut work = work::plan(&w);
    refuse_output_is_input(
        &work.output,
        &inputs,
        "ffmpeg reads the input while it writes the output",
    );
    let dir = make_temp_dir("edit-");
    if st().dry_run {
        let looked = work::look(&w, &work);
        work.settle(&w, looked);
        remove_temp_dir(&dir);
        return told(&w, &work, &[]);
    }
    st().duration_hint = Some(work.seconds());
    run(&w, &mut work, &dir);
    let checked = checked(&w, &work);
    remove_temp_dir(&dir);
    told(&w, &work, &checked);
}

fn say(cmd: &mut Vec<String>, list: &[&str]) {
    cmd.extend(list.iter().map(|s| s.to_string()));
}

fn run(w: &Wish, work: &mut Work, dir: &str) {
    let path = &work.parts[0].src.path.clone();
    let (picture, sound) = (work.keep_picture, work.keep_sound);
    let quiet = w.mute
        || !(work.parts.iter().any(|p| p.src.sound) || w.audio.is_some() || w.music.is_some());
    let mut cmd = ffmpeg_base();
    // nothing to encode: the file's own streams in a new file
    if picture && (sound || quiet) {
        say(&mut cmd, &["-i", path, "-map", "0:V:0"]);
        if !quiet {
            say(&mut cmd, &["-map", "0:a?"]);
        }
        say(&mut cmd, &["-c", "copy"]);
        finish(cmd, work);
        work.settle(w, work::Looked::default());
        work.did.push(if quiet {
            "the picture as it was".into()
        } else {
            "nothing encoded again".into()
        });
        return;
    }
    if work.kind == Kind::Sound && sound {
        say(
            &mut cmd,
            &["-i", path, "-map", "0:a:0", "-c", "copy", "-vn"],
        );
        finish(cmd, work);
        work.settle(w, work::Looked::default());
        work.did.push("the sound as it was".into());
        return;
    }
    // looking for faces and making the sound ready, at the same time
    let (made, looked) = std::thread::scope(|s| {
        let now: &Work = work;
        let eyes = s.spawn(move || work::look(w, now));
        let made = if quiet || sound {
            None
        } else {
            ready(w, now, dir)
        };
        (made, eyes.join().unwrap_or_default())
    });
    work.settle(w, looked);
    if work.kind == Kind::Sound {
        let Some((file, ready)) = made else {
            die_hint(
                format!("{path} has no sound"),
                "ffmpeg-skill probe FILE shows what is in it",
            );
        };
        say(&mut cmd, &["-i", &file]);
        if ready {
            say(&mut cmd, &["-c", "copy"]);
        } else {
            cmd.extend(out::sound(&work.output, None));
        }
        return finish(cmd, work);
    }
    if picture {
        say(&mut cmd, &["-i", path]);
        if let Some((file, ready)) = &made {
            say(
                &mut cmd,
                &["-i", file, "-map", "0:V:0", "-map", "1:a:0", "-c:v", "copy"],
            );
            if *ready {
                say(&mut cmd, &["-c:a", "copy"]);
            } else {
                cmd.extend(out::sound(&work.output, None));
            }
        }
        finish(cmd, work);
        work.did.push("the picture as it was".into());
        return;
    }
    let mut g = picture::graph(w, work, dir);
    work.did.append(&mut g.did);
    let mut whole = cmd.clone();
    whole.extend(g.inputs.iter().cloned());
    let mut track: Vec<String> = vec![];
    if let Some((file, ready)) = &made {
        say(&mut whole, &["-i", file]);
        say(&mut track, &["-map", &format!("{}:a:0", g.count)]);
        if *ready {
            say(&mut track, &["-c:a", "copy"]);
        } else {
            track.extend(out::sound(&work.output, None));
        }
    } else if sound {
        // read by the clock written in the file, the sound begins where the picture does
        let zero = work.parts[0].src.meta["start_time"].as_f64().unwrap_or(0.0);
        if zero != 0.0 && whole.iter().any(|a| a == "-copyts") {
            say(&mut whole, &["-itsoffset", &format!("{:.6}", -zero)]);
        }
        say(&mut whole, &["-i", path]);
        say(
            &mut track,
            &["-map", &format!("{}:a:0", g.count), "-c:a", "copy"],
        );
    }
    say(
        &mut whole,
        &["-filter_complex", &g.text, "-map", &format!("[{}]", g.last)],
    );
    let rate = format!("{}/{}", work.frame.rate.0, work.frame.rate.1);
    let frames = work.frame.frames.to_string();
    match work.kind {
        Kind::Still => {
            whole.extend(out::still(&work.output));
            say(&mut whole, &["-frames:v", "1", "-update", "1"]);
            return finish(whole, work);
        }
        Kind::Gif => {
            say(&mut whole, &["-loop", "0"]);
            return finish(whole, work);
        }
        _ => {}
    }
    let usual = if w.smaller { "medium" } else { "veryfast" };
    let preset = w.preset.clone().unwrap_or_else(|| usual.into());
    let output = work.output.clone();
    let encode = |quality: &Quality, preset: &str, track: &[String]| {
        let mut c = whole.clone();
        c.extend(track.iter().cloned());
        c.extend(out::picture(&output, quality, preset));
        say(&mut c, &["-r", &rate, "-frames:v", &frames]);
        c
    };
    let crf = Quality::Crf(w.crf.unwrap_or(if w.smaller { 26 } else { 18 }));
    let Some(most) = w.most_bytes else {
        return finish(encode(&crf, &preset, &track), work);
    };
    small(
        w,
        work,
        most,
        |quality, track| {
            encode(
                quality,
                if w.preset.is_some() {
                    &preset
                } else {
                    "medium"
                },
                track,
            )
        },
        &track,
    );
}

/// The sound as a file, and whether that is the very track to deliver.
fn ready(w: &Wish, work: &Work, dir: &str) -> Option<(String, bool)> {
    if !matches!(work.kind, Kind::Video | Kind::Sound) {
        return None;
    }
    let s = sound::sound(w, work, dir)?;
    let aac = ["mp4", "m4v", "mov", "mkv", "m4a", "aac"].contains(&out::ext(&work.output).as_str());
    let wanted = w.lufs.or(w.place.map(|_| -14.0));
    if let Some(lufs) = wanted
        && aac
        && w.most_bytes.is_none()
    {
        // the delivered track itself is measured, and corrected where it has to be
        let file = format!("{dir}/sound.m4a");
        if track::deliver(&s, lufs, -1.0, dir, &file).0.is_none() {
            note("the sound is too quiet to measure: its loudness was left alone");
        }
        return Some((file, true));
    }
    let file = format!("{dir}/sound.wav");
    let s = match wanted.and_then(|t| Some(t - level::loudness(&s)?)) {
        Some(gain) => level::limited(&s, gain, -2.0),
        None => s,
    };
    track::wav(&s, &file);
    Some((file, false))
}

/// Write it: the last word of a command is the file.
fn finish(mut cmd: Vec<String>, work: &Work) {
    if work.kind == Kind::Video
        && ["mp4", "m4v", "mov"].contains(&out::ext(&work.output).as_str())
        && !cmd.iter().any(|a| a == "+faststart")
    {
        say(&mut cmd, &["-movflags", "+faststart"]);
        if work.keep_picture && work.parts[0].src.meta["video"]["codec"] == "hevc" {
            // Apple's players want to be told
            say(&mut cmd, &["-tag:v", "hvc1"]);
        }
    }
    cmd.push(work.output.clone());
    run_ffmpeg(cmd, true);
}

fn bytes(path: &str) -> f64 {
    std::fs::metadata(path).map_or(0.0, |m| m.len() as f64)
}

/// No bigger than `most`: at the usual quality where that is small enough already, and otherwise with
/// the bits that fit, in a frame those bits can fill.
fn small(
    w: &Wish,
    work: &mut Work,
    most: f64,
    encode: impl Fn(&Quality, &[String]) -> Vec<String>,
    track: &[String],
) {
    let seconds = work.seconds();
    let has_sound = !track.is_empty();
    let all = most * 8.0 * 0.96 / seconds;
    let sound = if has_sound {
        (all * 0.12).clamp(32e3, 128e3)
    } else {
        0.0
    };
    let mut left = all - sound;
    if left < 20e3 {
        die_hint(
            format!(
                "{:.1} MB is too little for {seconds:.0} s: even a very small picture needs {:.1} MB",
                most / 1e6,
                seconds * 60e3 / 8e6
            ),
            "take a part of it with --from and --to",
        );
    }
    let track: Vec<String> = if has_sound {
        let mut t = track[..2].to_vec();
        t.extend(out::sound(&work.output, Some(sound as u64)));
        t
    } else {
        vec![]
    };
    // enough bits for each pixel, or fewer pixels
    let f = work.frame;
    let fps = f.rate.0 as f64 / f.rate.1 as f64;
    let each = |k: f64| left / (f.width as f64 * f.height as f64 * k * k * fps.min(30.0));
    let mut k = 1.0;
    if w.size.is_none() {
        while each(k) < 0.045 && f.width.min(f.height) as f64 * k > 240.0 {
            k *= 0.8;
        }
    }
    let with_size = |mut c: Vec<String>, k: f64| {
        if k < 1.0
            && let Some(i) = c.iter().position(|a| a == "-filter_complex")
        {
            let (gw, gh) = (
                crate::make::graph::even(f.width as f64 * k),
                crate::make::graph::even(f.height as f64 * k),
            );
            let last = c[i + 3].clone();
            c[i + 1] = format!(
                "{};{last}scale={gw}:{gh}:flags=lanczos,setsar=1[small]",
                c[i + 1]
            );
            c[i + 3] = "[small]".into();
        }
        c
    };
    // first at the quality nothing is lost at: often that fits
    let easy = Quality::Crf(w.crf.unwrap_or(20));
    if each(1.0) > 0.06 {
        finish(encode(&easy, &track), work);
        if bytes(&work.output) <= most {
            return;
        }
        k = 1.0;
    }
    st().overwrite = true;
    for _ in 0..4 {
        finish(
            with_size(encode(&Quality::Bits(left as u64), &track), k),
            work,
        );
        let got = bytes(&work.output);
        if got <= most {
            break;
        }
        left *= most / got * 0.97;
    }
    if k < 1.0 {
        work.frame.width = crate::make::graph::even(f.width as f64 * k) as u32;
        work.frame.height = crate::make::graph::even(f.height as f64 * k) as u32;
        work.did.push(format!(
            "made smaller, to {}x{}, so the picture stays clear in {:.1} MB",
            work.frame.width,
            work.frame.height,
            most / 1e6
        ));
    }
}

/// The written file against the wishes, as far as they can be measured.
fn checked(w: &Wish, work: &Work) -> Vec<Condition> {
    let got = probe(&work.output, Role::Output);
    let (v, a) = (&got["video"], &got["audio"]);
    let mut out = vec![];
    let mut say = |name, want: Value, got: Value, ok: bool| {
        out.push(Condition {
            name,
            want,
            got,
            ok,
        })
    };
    let f = &work.frame;
    if work.kind != Kind::Sound {
        // as it is shown: a phone's clip that is taken over as it is may be stored lying down
        let (gw, gh) = ffskill::analysis::display_size(v);
        let (x, y) = (f.width as i64, f.height as i64);
        say(
            "size",
            json!(format!("{x}x{y}")),
            json!(format!("{gw}x{gh}")),
            (gw, gh) == (x, y),
        );
    }
    if matches!(work.kind, Kind::Video | Kind::Sound | Kind::Gif) {
        let long = got["duration"].as_f64();
        // a picture taken over alone is as long as it was, whatever its sound was
        let own = work.parts[0].src.meta["video"]["duration"].as_f64();
        let want = match own {
            Some(d) if work.keep_picture && a.is_null() => d,
            _ => work.seconds(),
        };
        // an encoder rounds the sound up to its own blocks, and an mp3 adds one
        let slack = 0.06 + f.seconds(1);
        say(
            "seconds",
            few(want),
            long.map_or(Value::Null, few),
            long.is_some_and(|l| (l - want).abs() <= slack),
        );
    }
    if work.kind == Kind::Video {
        let want = f.rate.0 as f64 / f.rate.1 as f64;
        if w.fps.is_some() || !work.keep_picture {
            let fps = v["fps"].as_f64();
            say(
                "fps",
                few(want),
                fps.map_or(Value::Null, few),
                fps.is_some_and(|g| (g - want).abs() < 0.02),
            );
        }
        let quiet = w.mute
            || !(work.parts.iter().any(|p| p.src.sound) || w.audio.is_some() || w.music.is_some());
        say(
            "sound",
            json!(!quiet),
            json!(!a.is_null()),
            a.is_null() == quiet,
        );
    }
    if let Some(want) = w.lufs.or(w.place.filter(|_| !w.mute).map(|_| -14.0))
        && !a.is_null()
        && matches!(work.kind, Kind::Video | Kind::Sound)
    {
        let s = track::played(&work.output, None);
        let (l, p) = (level::loudness(&s), level::true_peak(&s));
        say(
            "loudness",
            json!(want),
            l.map_or(Value::Null, few),
            l.is_some_and(|l| (l - want).abs() <= 1.0),
        );
        say("true_peak", json!(-1.0), few(p), p <= -0.9);
    }
    if let Some(p) = w.place {
        say(
            "longest",
            json!(p.most),
            few(work.seconds()),
            work.seconds() <= p.most + 0.05,
        );
    }
    if let Some(most) = w.most_bytes {
        let got = bytes(&work.output);
        say(
            "bytes",
            json!(most as u64),
            json!(got as u64),
            got <= most && got > 0.0,
        );
    }
    out
}

fn told(w: &Wish, work: &Work, checks: &[Condition]) {
    let dry = st().dry_run;
    let f = &work.frame;
    let odd: Vec<&Condition> = checks.iter().filter(|c| c.result() != "pass").collect();
    let notes = st().notes.clone();
    let size = bytes(&work.output);
    let big = if size >= 1e6 {
        format!("{:.1} MB", size / 1e6)
    } else {
        format!("{:.0} KB", size / 1e3)
    };
    if st().json {
        let mut doc = Map::new();
        doc.insert("status".into(), json!("completed"));
        doc.insert("output".into(), json!(work.output));
        if work.kind != Kind::Sound {
            doc.insert("size".into(), json!(format!("{}x{}", f.width, f.height)));
        }
        if work.kind != Kind::Still {
            doc.insert("seconds".into(), few(work.seconds()));
        }
        if dry {
            doc.insert("dry_run".into(), json!(true));
        } else {
            doc.insert("bytes".into(), json!(size as u64));
            doc.insert("passed".into(), json!(odd.is_empty()));
        }
        doc.insert("did".into(), json!(work.did));
        if !odd.is_empty() {
            doc.insert(
                "not_passed".into(),
                odd.iter().map(|c| c.to_json()).collect(),
            );
        }
        if !notes.is_empty() {
            doc.insert("notes".into(), json!(notes));
        }
        println!("{}", Value::Object(doc));
        return;
    }
    println!("{}", work.output);
    let mut facts = vec![];
    if work.kind != Kind::Sound {
        facts.push(format!("{}x{}", f.width, f.height));
    }
    if work.kind != Kind::Still {
        facts.push(format!("{:.1} s", work.seconds()));
    }
    if dry {
        facts.push("nothing written (dry run)".into());
    } else {
        facts.push(big);
        facts.push(crate::make::verdict(checks.len(), odd.len()));
    }
    eprintln!("{}", facts.join(", "));
    if !work.did.is_empty() {
        eprintln!("{}", work.did.join("\n"));
    }
    for c in odd {
        eprintln!("! {}: {} (wanted {})", c.name, c.got, c.want);
    }
    let _ = w;
}
