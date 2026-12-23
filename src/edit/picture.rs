//! The picture of what is made, as one graph: every input's used frames, framed, one after the other,
//! and over them what is written or laid on top.

use super::out::{self, Kind};
use super::wish::Wish;
use super::work::{Part, Shown, Work};
use crate::make::cache::Cache;
use crate::make::captions as drawn;
use crate::make::facts::{self, Ask};
use crate::make::graph::{begin_at, colours, dimmed, even, framed, scaled, squared, sum};
use crate::make::source::{Source, by_clock, open_at};
use editing::captions::{self, Frame, Look, Title, band, top};
use editing::pace;
use editing::pages::{Page, Shape, Unit, pages};
use editing::places::Safe;
use editing::plan::free;
use editing::style::Measure;
use editing::{breaks, facts::Heard};
use ffskill::state::{die_hint, note};
use senses::letters::Letters;

/// What ffmpeg is started with: its inputs, the graph, and the label the picture has at its end.
#[derive(Default)]
pub struct Graph {
    pub inputs: Vec<String>,
    /// How many of them there are.
    pub count: usize,
    pub text: String,
    pub last: String,
    pub did: Vec<String>,
}

impl Graph {
    fn input(&mut self, args: &[String]) -> usize {
        self.inputs.extend(args.iter().cloned());
        self.count += 1;
        self.count - 1
    }
    fn say(&mut self, chain: String) {
        if !self.text.is_empty() {
            self.text.push(';');
        }
        self.text.push_str(&chain);
    }
}

fn rate(r: (u32, u32)) -> String {
    if r.1 == 1 {
        r.0.to_string()
    } else {
        format!("{}/{}", r.0, r.1)
    }
}

/// The frame's space for letters: what the app covers of an upright one, five parts in a hundred else.
fn safe(w: &Wish, f: &Frame) -> Safe {
    match w.place {
        Some(p) if f.height > f.width => p.covers,
        _ => Safe::all(0.05),
    }
}

/// One input's part of the picture, as `[vI]`.
fn part(w: &Wish, work: &Work, i: usize, p: &Part, g: &mut Graph) {
    let (src, f) = (&p.src, &work.frame);
    let first = p.pieces[0].0;
    let last = p.pieces[p.pieces.len() - 1].1;
    let (mut args, mut at) = (vec![], 0.0);
    let clock = work.parts.iter().any(|p| by_clock(&p.src.meta));
    if src.still {
        args.extend([
            "-loop".into(),
            "1".into(),
            "-framerate".into(),
            rate(src.rate),
            "-t".into(),
            format!("{:.4}", src.time(last) + 0.5),
        ]);
    } else {
        let open = open_at(&src.meta, src.time(first), clock);
        args.extend(open.options);
        let long = src.time(last - first) + 0.5 + open.early;
        args.extend(["-t".into(), format!("{long:.6}")]);
        at = open.at;
    }
    let begin = begin_at(at);
    args.extend(["-i".into(), src.path.clone()]);
    let input = g.input(&args);
    let choose = sum(p
        .pieces
        .iter()
        .map(|(a, b)| format!("between(n,{},{})", a - first, b - 1 - first)));
    let turn = match w.turn {
        90 => "transpose=1,",
        180 => "hflip,vflip,",
        270 => "transpose=2,",
        _ => "",
    };
    let slower = if w.speed == 1.0 {
        String::new()
    } else {
        format!("/{}", w.speed)
    };
    let pace = if w.speed == 1.0 && f.rate == src.rate {
        String::new()
    } else {
        format!("fps={}:start_time=0,", rate(f.rate))
    };
    let head = format!(
        "[{input}:V:0]{begin}{}{turn}fps={}:start_time=0,select='{choose}',setpts=N*{}/({}*TB){slower},{pace}tpad=stop_mode=clone:stop_duration=2,trim=end_frame={},",
        squared(src),
        rate(src.rate),
        src.rate.1,
        src.rate.0,
        p.frames,
    );
    let (fw, fh) = (f.width, f.height);
    let (flags, colours) = colours(src);
    let (shown, bars) = (
        if w.turn % 180 == 90 {
            (src.shown.1, src.shown.0)
        } else {
            src.shown
        },
        format!(
            "scale={fw}:{fh}:force_original_aspect_ratio=decrease:force_divisible_by=2:flags={flags}"
        ),
    );
    let shape = match &p.shown {
        Shown::Window(Some(win)) => framed(shown, win, (fw, fh), src),
        Shown::Window(None) | Shown::All => scaled(fw, fh, src),
        Shown::Bars => format!("{bars}{colours},pad={fw}:{fh}:(ow-iw)/2:(oh-ih)/2:color=black"),
        Shown::Blur => {
            // blurred small and made large again: the same to the eye, and quick
            let (sw, sh) = (even(fw as f64 / 8.0), even(fh as f64 / 8.0));
            format!(
                "split[a{i}][b{i}];[a{i}]scale={sw}:{sh}:force_original_aspect_ratio=increase{colours},crop={sw}:{sh},gblur=sigma=6,scale={fw}:{fh}:flags=bicubic,eq=brightness=-0.08[c{i}];\
                 [b{i}]{bars}{colours}[d{i}];[c{i}][d{i}]overlay=(W-w)/2:(H-h)/2"
            )
        }
    };
    let mut tail = dimmed(src);
    for (on, f) in [
        (w.mirror.0, ",hflip"),
        (w.mirror.1, ",vflip"),
        (w.gray, ",hue=s=0"),
    ] {
        if on {
            tail.push_str(f);
        }
    }
    g.say(format!("{head}{shape}{tail},setsar=1,format=yuv420p[v{i}]"));
}

/// Lines no wider than `widest`, as few and as even as they can be.
fn wrapped(
    text: &str,
    language: &str,
    widest: f32,
    look: &Look,
    letters: &mut Letters,
) -> Vec<String> {
    let given: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    if given
        .iter()
        .all(|l| letters.width(l, &look.style) <= widest)
    {
        return given.iter().map(|l| l.to_string()).collect();
    }
    let all = given.join(if breaks::unspaced(language) { "" } else { " " });
    captions::balanced(&all, language, widest, &look.style, letters)
}

/// What is said in what is made, on its own clock: the words of each input where its stretches went, or
/// those of the sound that takes their place.
fn listened(w: &Wish, work: &Work) -> Vec<Heard> {
    let hear = |src: &Source, stretches: &[(f64, f64)]| {
        let ask = Ask {
            within: facts::around(stretches, src),
            ..Ask::default()
        };
        facts::heard(src, &ask, &Cache::about(&src.path, true), |_, _| {})
    };
    if let Some(file) = &w.audio {
        let end = work.seconds();
        let mut h = hear(&Source::any(file), &[(0.0, end)]);
        h.words.retain(|x| x.start < end);
        return vec![h];
    }
    let (mut out, mut before) = (vec![], 0);
    for p in &work.parts {
        let (stretches, begins) = (p.stretches(), work.frame.seconds(before));
        before += p.frames;
        if !p.src.sound {
            continue;
        }
        let mut h = hear(&p.src, &stretches);
        h.words
            .retain(|x| stretches.iter().any(|k| x.start < k.1 && k.0 < x.end));
        for x in &mut h.words {
            x.start = begins + pace::moved_near(x.start, &stretches) / w.speed;
            x.end = begins + pace::moved_near(x.end, &stretches) / w.speed;
        }
        out.push(h);
    }
    out
}

/// The cues of a file, or what is heard, as pages on the output's clock.
fn written(
    w: &Wish,
    work: &Work,
    look: &mut Look,
    room: f64,
    letters: &mut Letters,
    g: &mut Graph,
) -> Vec<Page> {
    let wanted = w.captions.as_deref().unwrap_or("");
    let f = &work.frame;
    // from the source's clock to the output's: a single input's words move with its cuts
    let moved = |t: f64| match &work.parts[..] {
        [one] => pace::moved_near(t, &one.stretches()) / w.speed,
        _ => t,
    };
    let kept = |a: f64, b: f64| match &work.parts[..] {
        [one] => one.stretches().iter().any(|k| a < k.1 && k.0 < b),
        _ => a < work.seconds(),
    };
    let widest = f.width as f32 * room as f32;
    if wanted == "auto" {
        let shape = Shape {
            widest,
            lines: 2,
            liked: 3.2,
            longest: 6.0,
        };
        let mut width = captions::spaced(letters, &look.style);
        let mut from = String::new();
        let mut out = vec![];
        for h in listened(w, work) {
            out.extend(pages(&h.words, &h.language, &shape, |t| width(t)));
            from = h.from;
        }
        if out.is_empty() {
            note("nobody says anything: there are no captions");
        }
        g.did.push(format!("captions from {from}"));
        return out;
    }
    let cues = ffskill::captions::parse_srt(wanted);
    if cues.is_empty() {
        die_hint(
            format!("--captions {wanted}: no cue can be read in it"),
            "it has to be .srt or .vtt",
        );
    }
    let all: String = cues.iter().map(|c| c.2.as_str()).collect();
    let language = match breaks::script_of(&all) {
        "" => "en",
        l => l,
    };
    *letters = Letters::new(language, &[]);
    let out: Vec<Page> = cues
        .iter()
        .filter(|c| kept(c.0, c.1))
        .map(|c| {
            let (start, end) = (moved(c.0), moved(c.1).min(work.seconds()));
            let text = ffskill::captions::strip_markup(&c.2);
            let lines = wrapped(&text, language, widest, look, letters)
                .into_iter()
                .map(|text| vec![Unit { text, start, end }])
                .collect();
            Page { start, end, lines }
        })
        .filter(|p: &Page| p.end > p.start && !p.lines.is_empty())
        .collect();
    look.lines = out.iter().map(|p| p.lines.len()).max().unwrap_or(1).max(2);
    if out.is_empty() {
        note("no cue falls into what is kept: there are no captions");
    }
    g.did.push(format!("{} captions", out.len()));
    out
}

pub fn graph(w: &Wish, work: &Work, dir: &str) -> Graph {
    let mut g = Graph::default();
    let f = &work.frame;
    for (i, p) in work.parts.iter().enumerate() {
        part(w, work, i, p, &mut g);
    }
    g.last = if work.parts.len() == 1 {
        "v0".into()
    } else {
        let all: String = (0..work.parts.len()).map(|i| format!("[v{i}]")).collect();
        g.say(format!("{all}concat=n={}:v=1:a=0[p]", work.parts.len()));
        "p".into()
    };
    let edges = safe(w, f);
    let room = 1.0 - 2.0 * edges.left.max(edges.right);
    // films and pictures laid over it, each with where it goes
    let mut over: Vec<(usize, String, String)> = vec![];
    let mut letters = Letters::new("en", &[]);
    // the heights the captions stand at, which a title keeps off
    let mut taken = None;
    if w.captions.is_some() {
        let size = f.width.min(f.height) as f32 * if f.height > f.width { 0.058 } else { 0.05 };
        let mut look = Look::named("plain", size);
        let pages = written(w, work, &mut look, room, &mut letters, &mut g);
        if !pages.is_empty() {
            let out = format!("{dir}/captions.mov");
            let film = drawn::film(&pages, f, &look, room, &mut letters, &out);
            if !film.missing.is_empty() {
                note(format!(
                    "no font on this machine has {}: those letters are missing",
                    film.missing
                ));
            }
            let (_, bh) = band(f, &look);
            let tall = look.lines as f64 * look.step() as f64 / f.height as f64;
            let middle = 1.0 - edges.bottom - tall / 2.0;
            taken = Some((middle - tall / 2.0, middle + tall / 2.0));
            let at = top(f, bh, middle);
            let i = g.input(&["-i".into(), out]);
            over.push((i, String::new(), format!("0:{at}")));
        }
    }
    if let Some(t) = w.title.as_deref().filter(|t| !t.trim().is_empty()) {
        let language = match breaks::script_of(t) {
            "" => "en",
            l => l,
        };
        let mut letters = Letters::new(language, &[]);
        let mut title = Title::laid_out(t.trim(), language, f, room, &mut letters);
        title.frames = f.at(3.0).min(f.frames);
        let tall = title.height() as f64 / f.height as f64;
        let (high, low) = (
            edges.top + tall / 2.0 + 0.01,
            1.0 - edges.bottom - tall / 2.0 - 0.01,
        );
        title.at = free(
            &[high, low],
            (high, low),
            tall,
            &work.faces,
            (0, title.frames),
            taken,
        );
        let out = format!("{dir}/title.mov");
        let (_, h) = drawn::title_film(&title, f, &mut letters, &out);
        let i = g.input(&["-i".into(), out]);
        over.push((i, String::new(), format!("0:{}", top(f, h, title.at))));
        g.did.push("a title over the first seconds".into());
    }
    if let Some(path) = &w.logo {
        let i = g.input(&["-i".into(), path.clone()]);
        // it fits a box about an eighth as high as the frame is, and twice as wide
        let short = f.width.min(f.height) as f64 * if w.logo_at == "center" { 2.8 } else { 1.0 };
        let (wide, tall) = (even(short * 0.26), even(short * 0.12));
        let edge = (f.width.min(f.height) as f64 * 0.03).round();
        let (x, y) = match w.logo_at.as_str() {
            "top-left" => (format!("{edge}"), format!("{edge}")),
            "bottom-left" => (format!("{edge}"), format!("H-h-{edge}")),
            "bottom-right" => (format!("W-w-{edge}"), format!("H-h-{edge}")),
            "center" => ("(W-w)/2".into(), "(H-h)/2".into()),
            _ => (format!("W-w-{edge}"), format!("{edge}")),
        };
        over.push((
            i,
            format!("scale={wide}:{tall}:force_original_aspect_ratio=decrease:flags=lanczos,"),
            format!("{x}:{y}"),
        ));
        g.did
            .push(format!("{path} at the {}", w.logo_at.replace('-', " ")));
    }
    for (n, (i, before, at)) in over.iter().enumerate() {
        // a film ends with the clip; a picture stays
        let end = if before.is_empty() {
            "eof_action=pass"
        } else {
            "eof_action=repeat"
        };
        g.say(format!(
            "[{i}:v:0]{before}scale=out_color_matrix=bt709:out_range=tv,format=yuva420p[o{n}]"
        ));
        let last = g.last.clone();
        g.say(format!(
            "[{last}][o{n}]overlay={at}:{end}:format=yuv420[q{n}]"
        ));
        g.last = format!("q{n}");
    }
    let (rise, fall) = w.fade;
    let mut end = vec![];
    if rise > 0.0 {
        end.push(format!("fade=t=in:st=0:d={rise}"));
    }
    if fall > 0.0 {
        end.push(format!(
            "fade=t=out:st={:.4}:d={fall}",
            (work.seconds() - fall).max(0.0)
        ));
    }
    // a picture that is no video has colours of its own: said here, or FFmpeg guesses them
    let from = "scale=in_color_matrix=bt709:in_range=tv";
    let exact = "flags=accurate_rnd+full_chroma_int+full_chroma_inp";
    match work.kind {
        Kind::Still if matches!(out::ext(&work.output).as_str(), "jpg" | "jpeg") => end.push(
            format!("{from}:out_color_matrix=bt601:out_range=pc:{exact},format=yuvj420p"),
        ),
        Kind::Still | Kind::Gif => end.push(format!("{from}:{exact},format=rgb24")),
        _ => {}
    }
    if work.kind == Kind::Gif {
        end.push("split[g][h];[g]palettegen=stats_mode=diff[i];[h][i]paletteuse=dither=bayer:bayer_scale=3:diff_mode=rectangle".into());
    }
    if !end.is_empty() {
        let last = g.last.clone();
        g.say(format!("[{last}]{}[z]", end.join(",")));
        g.last = "z".into();
    }
    if rise > 0.0 || fall > 0.0 {
        g.did.push(match (rise > 0.0, fall > 0.0) {
            (true, true) => "faded in and out".into(),
            (true, _) => "faded in".to_string(),
            _ => "faded out".into(),
        });
    }
    g
}
