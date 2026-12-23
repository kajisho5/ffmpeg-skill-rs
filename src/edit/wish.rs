//! What somebody wants to be different about a video, read from the call. A wish has every name that
//! people and models reach for, so a call written from memory works, and a value is read as it is
//! usually written: `1:30`, `720p`, `9:16`, `+6dB`, `2MB`.

use editing::edit::{ranges, time};
use editing::places::{FRAMES, Place, place};
use ffskill::args::{Opt, Parsed, Ty, Val, common_of, opt, parse_many};
use ffskill::decision::Rate;
use ffskill::state::{DieOpts, die_with};

/// How a picture goes into a frame of another shape.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fit {
    /// It fills the frame and what is over is cut off.
    Crop,
    /// All of it is shown, with black at two sides, or with its own picture blurred there.
    Bars,
    Blur,
    Stretch,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Size {
    Exact(u32, u32),
    /// The shorter side: 720p is 1280x720 lying down and 720x1280 standing.
    Short(u32),
    Width(u32),
    Height(u32),
    Part(f64),
}

/// One file of the call and the stretches of it to use; none is all of it.
#[derive(Clone, Debug)]
pub struct Input {
    pub path: String,
    pub only: Vec<(f64, f64)>,
}

impl Input {
    fn exists(&self) -> bool {
        std::path::Path::new(&self.path).exists()
    }
}

#[derive(Clone, Debug)]
pub struct Wish {
    pub inputs: Vec<Input>,
    pub output: Option<String>,
    /// Stretches of a single input, resolved against its length later.
    pub from: Option<f64>,
    pub to: Option<f64>,
    pub long: Option<f64>,
    pub last: Option<f64>,
    pub cut: Vec<(f64, f64)>,
    pub no_pauses: bool,
    pub speed: f64,
    pub size: Option<Size>,
    pub shape: Option<(u32, u32)>,
    pub fit: Option<Fit>,
    pub centre: bool,
    /// Clockwise, in degrees: 0, 90, 180 or 270.
    pub turn: u32,
    pub mirror: (bool, bool),
    pub fps: Option<Rate>,
    pub gray: bool,
    pub captions: Option<String>,
    pub title: Option<String>,
    pub logo: Option<String>,
    pub logo_at: String,
    pub fade: (f64, f64),
    pub mute: bool,
    pub gain: f64,
    pub lufs: Option<f64>,
    pub audio: Option<String>,
    pub music: Option<String>,
    pub place: Option<&'static Place>,
    pub most_bytes: Option<f64>,
    pub at: Option<f64>,
    pub crf: Option<i64>,
    pub preset: Option<String>,
    /// A smaller file, by a lower quality that is still good.
    pub smaller: bool,
    /// What to make when no output is named.
    pub ext: Option<String>,
}

pub const TOOL: &str = "edit";

const CORNERS: [&str; 5] = [
    "top-left",
    "top-right",
    "bottom-left",
    "bottom-right",
    "center",
];

/// Every wish: its names, the key it is kept under, whether a value follows, and what `--help` says.
#[rustfmt::skip]
pub const WISHES: &[(&[&str], &str, bool, &str)] = &[
    (&["-o", "--output", "--out"], "output", true, "the file to write; its extension says what it is: mp4, mov, mkv, webm, gif, jpg, png, mp3, m4a, wav"),
    (&["--from", "--start", "--ss", "-ss", "--begin"], "from", true, "where to begin: 12.5, 1:30"),
    (&["--to", "--end", "-to"], "to", true, "where to end"),
    (&["--duration", "--seconds", "--length", "-t"], "long", true, "how long it may be, from the beginning"),
    (&["--first"], "first", true, "only the first seconds"),
    (&["--last"], "last", true, "only the last seconds"),
    (&["--only", "--keep"], "only", true, "only these stretches, one after the other: 1:00-1:20,2:30-2:45"),
    (&["--cut", "--remove"], "cut", true, "without these stretches: 12-15,40-41.5"),
    (&["--no-pauses", "--cut-pauses", "--remove-pauses", "--no-silence", "--remove-silence", "--cut-silence"], "no_pauses", false, "take the pauses in the talking out"),
    (&["--speed", "--tempo"], "speed", true, "2 plays twice as fast, 0.5 half as fast; voices keep their pitch"),
    (&["--size", "--scale", "--resize", "--resolution", "-s"], "size", true, "1280x720, 720p, 50%"),
    (&["--width"], "width", true, "this wide, as high as its shape makes it"),
    (&["--height"], "height", true, "this high, as wide as its shape makes it"),
    (&["--frame", "--aspect", "--ratio", "--shape", "--crop"], "frame", true, "another shape: 9:16, 1:1, 4:5, 16:9, vertical, square. The frame follows a face where there is one"),
    (&["--fit"], "fit", true, "what happens to a picture of another shape: crop, bars, blur, stretch"),
    (&["--bars", "--letterbox", "--pad"], "bars", false, "show all of it, with black bars"),
    (&["--center", "--centre", "--centred", "--centered"], "centre", false, "crop the middle, whoever is where"),
    (&["--rotate", "--turn"], "turn", true, "90 (clockwise), 180, 270, left, right"),
    (&["--flip", "--mirror"], "flip", true, "h: left and right change places; v: upside down"),
    (&["--fps", "--rate", "--framerate", "-r"], "fps", true, "frames per second: 24, 29.97, 30000/1001"),
    (&["--grayscale", "--greyscale", "--gray", "--grey", "--bw", "--black-and-white"], "gray", false, "black and white"),
    (&["--captions", "--subtitles", "--subs", "--srt", "--burn-subtitles"], "captions", true, "write the words of this .srt or .vtt on the picture; auto: listen and write what is said"),
    (&["--title"], "title", true, "a line over the first seconds"),
    (&["--logo", "--watermark", "--overlay"], "logo", true, "a picture laid into a corner"),
    (&["--logo-at", "--position", "--corner"], "logo_at", true, "top-left, top-right (default), bottom-left, bottom-right, center"),
    (&["--fade"], "fade", true, "seconds of fading in from black and out to black, sound too"),
    (&["--fade-in"], "fade_in", true, "only at the beginning"),
    (&["--fade-out"], "fade_out", true, "only at the end"),
    (&["--mute", "--no-audio", "--no-sound", "--remove-audio", "--remove-sound", "--silent", "-an"], "mute", false, "without sound"),
    (&["--gain", "--louder"], "gain", true, "louder by so many dB (quieter with -): 6, -3dB"),
    (&["--volume"], "volume", true, "times as loud: 2, 50%, or in dB: 6dB"),
    (&["--lufs", "--loudness"], "lufs", true, "the loudness to deliver: -14 for the apps, -16 for a podcast, -23 for TV"),
    (&["--normalize", "--normalise"], "normalize", false, "the loudness the apps play at (-14 LUFS)"),
    (&["--audio", "--replace-audio", "--sound"], "audio", true, "this file's sound instead of its own"),
    (&["--music", "--background-music", "--add-audio"], "music", true, "this music under it, quieter while somebody speaks"),
    (&["--for", "--platform"], "place", true, "where it goes: reels, shorts, tiktok, x, linkedin, youtube. Sets frame, loudness and the longest it may be"),
    (&["--max-mb", "--max-size", "--under", "--target-size", "--size-limit"], "most_mb", true, "no bigger than this: 10, 900KB"),
    (&["--smaller", "--compress"], "smaller", false, "a smaller file that still looks good, about a third of the usual size"),
    (&["--as", "--format"], "ext", true, "what to make when there is no -o: mp4, webm, gif, jpg, mp3, ..."),
    (&["--at", "--time"], "at", true, "for a picture: the moment to take"),
    (&["--crf", "--quality"], "crf", true, "0 to 51, lower is better and bigger (default 18)"),
    (&["--preset"], "preset", true, "the encoder's own: ultrafast to veryslow (default veryfast)"),
];

fn options() -> Vec<Opt> {
    let mut o: Vec<Opt> = WISHES
        .iter()
        .map(|(names, dest, value, help)| {
            if *value {
                opt(names, dest, Ty::Str, help, Val::None)
            } else {
                opt(names, dest, Ty::Flag, help, Val::Bool(false))
            }
        })
        .collect();
    o.extend(common_of(
        &[
            "overwrite",
            "dry_run",
            "json",
            "json_brief",
            "timeout",
            "progress",
        ],
        18,
    ));
    o
}

/// `edit --help`, by hand: the wishes with every name they answer to.
pub fn help() -> String {
    let mut t = String::from(
        "usage: ffmpeg-skill edit INPUT... -o OUTPUT [wishes]\n\n\
         Any number of wishes, done in one encode. Several inputs are joined in their order; INPUT@5-12 is\n\
         a stretch of one. What nothing is said about stays as it is.\n\n",
    );
    for (names, _, value, help) in WISHES {
        let first = format!("{}{}", names[0], if *value { " X" } else { "" });
        t.push_str(&format!("  {first:18} {help}\n"));
    }
    t.push_str("  --overwrite        replace a file that is there\n  --dry-run          say what would be done\n  --json             the answer as JSON\n");
    t
}

/// A path that may carry stretches: `talk.mp4@1:00-1:20,2:00-2:10`.
fn input(word: &str) -> Input {
    if !std::path::Path::new(word).exists()
        && let Some((path, part)) = word.rsplit_once('@')
        && let Ok(only) = ranges(part)
    {
        return Input {
            path: path.into(),
            only,
        };
    }
    Input {
        path: word.into(),
        only: vec![],
    }
}

fn number(text: &str) -> Option<f64> {
    text.trim().parse::<f64>().ok().filter(|v| v.is_finite())
}

/// A number with a unit that may be left out; the unit's letters in small.
fn measured(text: &str) -> Option<(f64, String)> {
    let t = text.trim();
    let end = t
        .char_indices()
        .find(|(_, c)| !(c.is_ascii_digit() || ".+-".contains(*c)))
        .map_or(t.len(), |(i, _)| i);
    let unit = t[end..].trim().to_lowercase();
    Some((number(&t[..end])?, unit))
}

fn size(text: &str) -> Option<Size> {
    let t = text.trim().to_lowercase();
    if t == "4k" || t == "uhd" {
        return Some(Size::Short(2160));
    }
    if let Some((w, h)) = t.split_once(['x', ':', '×', '*']) {
        let (w, h): (i64, i64) = (w.trim().parse().ok()?, h.trim().parse().ok()?);
        return match (w, h) {
            (w, h) if w > 0 && h > 0 => Some(Size::Exact(w as u32, h as u32)),
            // ffmpeg's own way to say "whatever its shape makes it"
            (w, h) if w > 0 && h < 0 => Some(Size::Width(w as u32)),
            (w, h) if h > 0 && w < 0 => Some(Size::Height(h as u32)),
            _ => None,
        };
    }
    match measured(&t)? {
        (n, u) if u == "p" && n >= 16.0 => Some(Size::Short(n as u32)),
        (n, u) if u == "%" && n > 0.0 => Some(Size::Part(n / 100.0)),
        (n, u) if u.is_empty() && (0.01..=8.0).contains(&n) => Some(Size::Part(n)),
        (n, u) if u.is_empty() && n >= 16.0 => Some(Size::Short(n as u32)),
        _ => None,
    }
}

fn shape(text: &str) -> Option<(u32, u32)> {
    let named = match text.trim().to_lowercase().as_str() {
        "vertical" | "portrait" | "upright" => (9, 16),
        "square" => (1, 1),
        "horizontal" | "landscape" | "wide" | "widescreen" => (16, 9),
        t => {
            let (w, h) = t.split_once([':', '/', 'x'])?;
            let (w, h) = (number(w)?, number(h)?);
            if !(w > 0.0 && h > 0.0 && w <= 10000.0 && h <= 10000.0) {
                return None;
            }
            let whole = |v: f64| (v * 100.0).round() as u32;
            (whole(w), whole(h))
        }
    };
    let (mut a, mut b) = named;
    while b > 0 {
        (a, b) = (b, a % b);
    }
    Some((named.0 / a.max(1), named.1 / a.max(1)))
}

fn turn(text: &str) -> Option<u32> {
    match text.trim().to_lowercase().as_str() {
        "right" | "clockwise" | "cw" => Some(90),
        "left" | "counterclockwise" | "ccw" => Some(270),
        t => {
            let n = number(t.trim_end_matches(['°', 'd', 'e', 'g']))?;
            (n % 90.0 == 0.0).then(|| n.rem_euclid(360.0) as u32)
        }
    }
}

/// A call that is written wrong: nothing was tried, and the exit code says so.
fn misread(msg: impl Into<String>, hint: impl Into<String>) -> ! {
    let hint = Some(hint.into()).filter(|h| !h.is_empty());
    let more = DieOpts {
        hint,
        code: Some(2),
        ..Default::default()
    };
    die_with("input", msg, more)
}

/// An option that is no wish: said with the one that was meant, before anything is done.
fn unknown(opts: &[Opt]) {
    let names: Vec<&str> = opts.iter().flat_map(|o| o.names.iter().copied()).collect();
    for word in ffskill::args::argv() {
        let bare = word.split('=').next().unwrap_or(&word);
        if bare == "--" {
            break;
        }
        // --star for --start is understood
        let known = |n: &&str| *n == bare || (bare.len() > 3 && n.starts_with(bare));
        if !bare.starts_with("--") || names.iter().any(known) {
            continue;
        }
        let longs: Vec<&str> = names
            .iter()
            .copied()
            .filter(|n| n.starts_with("--"))
            .collect();
        let near = editing::near::close_match(bare, &longs);
        let meant = near.map_or(String::new(), |n| format!("; did you mean {n}?"));
        misread(
            format!("edit has no {bare}{meant}"),
            "ffmpeg-skill edit --help lists every wish",
        );
    }
}

/// The call as wishes. What cannot be read is named with an example of how it is written.
pub fn read() -> Wish {
    let opts = options();
    unknown(&opts);
    let mut a = parse_many(TOOL, &opts, "input", &[]);
    ffskill::args::apply_common(TOOL, &opts, &mut a);
    let mut words: Vec<String> = a.inputs.clone();
    let text = |k: &str| a.str(k).filter(|v| !v.trim().is_empty());
    let mut output = text("output");
    if output.is_none() && words.len() > 1 {
        // `edit in.mp4 out.mp4`, as ffmpeg takes it; two files that are there could mean either
        if words.last().is_some_and(|w| input(w).exists())
            && !(a.flag("overwrite") && words.len() == 2)
        {
            misread(
                "which file is to be written?",
                format!("ffmpeg-skill edit {} -o OUTPUT", words.join(" ")),
            );
        }
        output = words.pop();
    }
    fn names(k: &str) -> &str {
        WISHES.iter().find(|w| w.1 == k).map_or(k, |w| w.0[0])
    }
    let wrong = |k: &str, v: &str, like: &str| -> ! {
        misread(
            format!("{} {v:?} cannot be read", names(k)),
            format!("{} {like}", names(k)),
        )
    };
    let moment =
        |k: &str| text(k).map(|v| time(&v).unwrap_or_else(|| wrong(k, &v, "12.5 or 1:30")));
    let spans = |k: &str| {
        text(k).map_or(vec![], |v| {
            ranges(&v).unwrap_or_else(|x| {
                misread(
                    format!("{} {x}", names(k)),
                    format!("{} 1:00-1:20,2:30-2:45", names(k)),
                )
            })
        })
    };
    let whole = |k: &str| {
        text(k).map(|v| match v.trim().parse::<u32>() {
            Ok(n) if (2..=16384).contains(&n) => n,
            _ => wrong(k, &v, "1280"),
        })
    };
    let positive = |k: &str, like: &str| {
        text(k).map(|v| match number(v.trim().trim_end_matches(['s', 'x'])) {
            Some(n) if n >= 0.0 => n,
            _ => wrong(k, &v, like),
        })
    };
    let mut inputs: Vec<Input> = words.iter().map(|w| input(w)).collect();
    let only = spans("only");
    if !only.is_empty() {
        match &mut inputs[..] {
            [one] if one.only.is_empty() => one.only = only,
            _ => misread(
                "--only is for one input",
                "with several, say it with each: a.mp4@5-12 b.mp4@0-3",
            ),
        }
    }
    let place = text("place").map(|v| {
        let v = v.to_lowercase();
        let v = match v.as_str() {
            "reel" | "instagram" => "reels",
            "short" | "youtube-shorts" => "shorts",
            "twitter" => "x",
            other => other,
        };
        place(v)
            .unwrap_or_else(|| wrong("place", v, "reels, shorts, tiktok, x, linkedin or youtube"))
    });
    let fit = match (
        text("fit").map(|f| f.to_lowercase()).as_deref(),
        a.flag("bars"),
    ) {
        (Some("crop" | "fill" | "cover"), _) => Some(Fit::Crop),
        (Some("bars" | "pad" | "letterbox" | "contain"), _) | (None, true) => Some(Fit::Bars),
        (Some("blur"), _) => Some(Fit::Blur),
        (Some("stretch"), _) => Some(Fit::Stretch),
        (Some(other), _) => wrong("fit", other, "crop, bars, blur or stretch"),
        (None, false) => None,
    };
    let size = text("size")
        .map(|v| size(&v).unwrap_or_else(|| wrong("size", &v, "1280x720, 720p or 50%")))
        .or_else(|| match (whole("width"), whole("height")) {
            (Some(w), Some(h)) => Some(Size::Exact(w, h)),
            (Some(w), None) => Some(Size::Width(w)),
            (None, Some(h)) => Some(Size::Height(h)),
            _ => None,
        });
    let decibels = |k: &str, plain_is_db: bool| {
        text(k).map(|v| match measured(&v) {
            Some((n, u)) if u == "db" || (u.is_empty() && plain_is_db) => n,
            Some((n, u)) if n > 0.0 && (u.is_empty() || u == "x") => 20.0 * n.log10(),
            Some((n, u)) if n > 0.0 && u == "%" => 20.0 * (n / 100.0).log10(),
            _ => wrong(
                k,
                &v,
                if plain_is_db {
                    "6 or -3dB"
                } else {
                    "2, 50% or 6dB"
                },
            ),
        })
    };
    let mirror = text("flip").map_or((false, false), |v| match v.to_lowercase().as_str() {
        "h" | "horizontal" | "horizontally" | "x" => (true, false),
        "v" | "vertical" | "vertically" | "y" => (false, true),
        "both" | "hv" => (true, true),
        _ => wrong("flip", &v, "h or v"),
    });
    let fades = positive("fade", "1");
    let logo_at = text("logo_at").map_or("top-right".to_string(), |v| {
        let v = v
            .to_lowercase()
            .replace([' ', '_'], "-")
            .replace("centre", "center");
        if CORNERS.contains(&v.as_str()) {
            v
        } else {
            wrong("logo_at", &v, "top-right")
        }
    });
    let w = Wish {
        inputs,
        output,
        from: moment("from"),
        to: moment("to"),
        long: moment("long").or_else(|| moment("first")),
        last: moment("last"),
        cut: spans("cut"),
        no_pauses: a.flag("no_pauses"),
        speed: text("speed").map_or(1.0, |v| match measured(&v) {
            Some((n, u)) if (0.05..=100.0).contains(&n) && (u.is_empty() || u == "x") => n,
            Some((n, u)) if (5.0..=10000.0).contains(&n) && u == "%" => n / 100.0,
            _ => wrong("speed", &v, "2 or 0.5"),
        }),
        size,
        shape: text("frame")
            .map(|v| shape(&v).unwrap_or_else(|| wrong("frame", &v, "9:16, 1:1 or 16:9"))),
        fit,
        centre: a.flag("centre"),
        turn: text("turn").map_or(0, |v| {
            turn(&v).unwrap_or_else(|| wrong("turn", &v, "90, 180 or 270"))
        }),
        mirror,
        fps: text("fps").map(|v| {
            ffskill::decision::fps_value(&v)
                .unwrap_or_else(|_| wrong("fps", &v, "24, 29.97 or 30000/1001"))
        }),
        gray: a.flag("gray"),
        captions: text("captions"),
        title: text("title"),
        logo: text("logo"),
        logo_at,
        fade: (
            positive("fade_in", "1").or(fades).unwrap_or(0.0),
            positive("fade_out", "1").or(fades).unwrap_or(0.0),
        ),
        mute: a.flag("mute"),
        gain: decibels("gain", true)
            .or_else(|| decibels("volume", false))
            .unwrap_or(0.0),
        lufs: text("lufs")
            .map(|v| match measured(&v) {
                Some((n, _)) if (-40.0..=-5.0).contains(&n) => n,
                _ => wrong("lufs", &v, "-14"),
            })
            .or_else(|| a.flag("normalize").then_some(-14.0)),
        audio: text("audio"),
        music: text("music"),
        place,
        most_bytes: text("most_mb").map(|v| match measured(&v) {
            Some((n, u)) if n > 0.0 => {
                n * match u.as_str() {
                    "" | "m" | "mb" => 1e6,
                    "k" | "kb" => 1e3,
                    "g" | "gb" => 1e9,
                    "mib" => 1048576.0,
                    "kib" => 1024.0,
                    _ => wrong("most_mb", &v, "10 or 900KB"),
                }
            }
            _ => wrong("most_mb", &v, "10 or 900KB"),
        }),
        at: moment("at"),
        crf: text("crf").map(|v| match v.trim().parse() {
            Ok(n) if (0..=63).contains(&n) => n,
            _ => wrong("crf", &v, "18"),
        }),
        preset: text("preset"),
        smaller: a.flag("smaller"),
        ext: text("ext").map(|e| e.trim_start_matches('.').to_lowercase()),
    };
    check(&w, &a);
    w
}

/// Wishes that contradict each other: said so, not guessed.
fn check(w: &Wish, a: &Parsed) {
    let given = |k: &str| a.given.contains(&k);
    if w.inputs.is_empty() {
        misread(
            "there is no input",
            "ffmpeg-skill edit in.mp4 -o out.mp4 --from 2 --to 6",
        );
    }
    let by_time = ["from", "to", "long", "first", "last", "cut"];
    if w.inputs.len() > 1
        && let Some(k) = by_time.iter().find(|k| given(k))
    {
        misread(
            format!("--{k} is for one input, and there are {}", w.inputs.len()),
            "say it with each: a.mp4@5-12 b.mp4@0-3",
        );
    }
    if w.last.is_some() && (w.from.is_some() || w.to.is_some() || w.long.is_some()) {
        misread(
            "--last counts from the end: it does not go with --from, --to or --duration",
            "",
        );
    }
    if w.to.is_some() && w.long.is_some() {
        misread("--to and --duration both say where it ends", "");
    }
    if let (Some(f), Some(t)) = (w.from, w.to)
        && t <= f
    {
        misread(format!("--to {t} is not after --from {f}"), "");
    }
    if w.mute && (w.audio.is_some() || w.music.is_some() || w.lufs.is_some() || w.gain != 0.0) {
        misread(
            "--mute takes the sound away: it does not go with a wish about the sound",
            "",
        );
    }
    if let Some(f) = &w.fps
        && !(1.0..=240.0).contains(&f.value)
    {
        misread("--fps is from 1 to 240", "");
    }
}

/// The frame a shape is usually delivered in.
pub fn usual(shape: (u32, u32)) -> Option<(u32, u32)> {
    FRAMES
        .iter()
        .find(|f| f.0 == format!("{}:{}", shape.0, shape.1))
        .map(|f| f.1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_are_read_as_people_write_them() {
        assert_eq!(size("1280x720"), Some(Size::Exact(1280, 720)));
        assert_eq!(size("720p"), Some(Size::Short(720)));
        assert_eq!(size("1280:-2"), Some(Size::Width(1280)));
        assert_eq!(size("50%"), Some(Size::Part(0.5)));
        assert_eq!(size("4K"), Some(Size::Short(2160)));
        assert_eq!(size("big"), None);
        assert_eq!(shape("vertical"), Some((9, 16)));
        assert_eq!(shape("1080x1920"), Some((9, 16)));
        assert_eq!(shape("2.39:1"), Some((239, 100)));
        assert_eq!(shape("0:1"), None);
        assert_eq!(turn("-90"), Some(270));
        assert_eq!(turn("right"), Some(90));
        assert_eq!(turn("45"), None);
        assert_eq!(measured("+6 dB"), Some((6.0, "db".into())));
        assert_eq!(measured("900KB"), Some((900.0, "kb".into())));
    }

    #[test]
    fn no_name_belongs_to_two_wishes() {
        let mut all: Vec<&str> = WISHES.iter().flat_map(|w| w.0.iter().copied()).collect();
        all.extend(common_of().iter().flat_map(|o| o.names.clone()));
        let n = all.len();
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), n);
    }
}
