//! Emoji: what this machine's ffmpeg draws of them, the pictures given for them, and their layers.

use crate::chars::emoji_clusters;
use crate::cuetimes::ws;
use crate::decision::escape_filter_path;
use crate::runner::{make_temp_dir, remove_temp_dir};
use crate::state::{DieOpts, die_with, info, warn};
pub use crate::text_tables::EMOJI_ASSET_HINT;
use serde_json::{Value, json};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// emoji_codepoint_name(cluster): the name its picture has, 1f1ef-1f1f5.
pub fn codepoint_name(cluster: &[char]) -> String {
    let named: Vec<String> = cluster.iter().map(|c| format!("{:x}", *c as u32)).collect();
    named.join("-")
}

/// The names to look for, the most exact first: as typed, without the variation selector, without
/// the skin tone, and the first character alone.
fn name_candidates(cluster: &[char]) -> Vec<String> {
    const VARIATION: char = '\u{FE0F}';
    let tone = |c: &char| ('\u{1F3FB}'..='\u{1F3FF}').contains(c);
    let mut names = vec![codepoint_name(cluster)];
    let mut add = |chars: Vec<char>| {
        let name = codepoint_name(&chars);
        if !name.is_empty() && !names.contains(&name) {
            names.push(name);
        }
    };
    let bare = |c: &&char| **c != VARIATION;
    add(cluster.iter().filter(bare).copied().collect());
    add(cluster
        .iter()
        .filter(|c| **c != VARIATION && !tone(c))
        .copied()
        .collect());
    add(cluster.first().copied().into_iter().collect());
    names
}

/// emoji_asset_for(cluster, dir): its picture there, named Twemoji's or Noto Emoji's way.
pub fn asset_for(cluster: &[char], dir: Option<&str>) -> Option<String> {
    let dir = dir.filter(|d| !d.is_empty() && Path::new(d).is_dir())?;
    for name in name_candidates(cluster) {
        let padded: Vec<String> = name.split('-').map(|cp| format!("{cp:0>4}")).collect();
        for stem in [name.clone(), format!("emoji_u{}", padded.join("_"))] {
            for ext in [".png", ".PNG"] {
                let candidate = crate::os::path_join(dir, &format!("{stem}{ext}"));
                if Path::new(&candidate).is_file() {
                    return Some(candidate);
                }
            }
        }
    }
    None
}

/// What this machine draws of an emoji, and how that is known.
#[derive(Clone)]
pub struct Support {
    pub mode: &'static str,
    pub color_font: Option<String>,
    pub color_font_file: Option<String>,
    pub libass_color: Option<bool>,
    pub libass_glyph: Option<bool>,
    pub assets: Option<String>,
    pub detail: String,
}

impl Support {
    pub fn json(&self) -> Value {
        json!({
            "mode": self.mode,
            "color_font": self.color_font,
            "color_font_file": self.color_font_file,
            "libass_color": self.libass_color,
            "libass_glyph": self.libass_glyph,
            "assets": self.assets,
            "detail": self.detail,
            "fix": EMOJI_ASSET_HINT,
        })
    }
}

/// How the emoji are drawn: the way asked for, refused where this machine cannot, or for `auto` the
/// best there is. `boxes` says what an emoji without a glyph would come out as.
pub fn choose(asked: &str, support: &Support, boxes: &str) -> &'static str {
    let detail = &support.detail;
    let refuse = |msg: String| die_with("input", msg, DieOpts::default());
    match asked {
        "auto" => support.mode,
        "color" if support.libass_color != Some(true) => refuse(format!(
            "--emoji color: this ffmpeg renders emoji monochrome through libass ({detail}) -- pass --emoji-assets DIR for colour, or --emoji mono"
        )),
        "color" => "color",
        "png" if support.assets.is_none() => refuse(format!(
            "--emoji png: no emoji assets directory resolved -- {EMOJI_ASSET_HINT}"
        )),
        "png" => "png",
        "mono" if support.libass_glyph == Some(false) => refuse(format!(
            "--emoji mono: this ffmpeg draws no emoji glyph through libass ({detail}), {boxes}"
        )),
        "mono" => "mono",
        _ => "none",
    }
}

impl Support {
    /// --emoji mono, where libass draws them in colour and nothing here can take that out.
    pub fn say_in_colour(&self) {
        warn(
            &format!(
                "--emoji mono: libass draws the emoji face in colour on this build and nothing here makes it monochrome, so the emoji are drawn in colour (mode: color). {}",
                self.detail
            ),
            "emoji_mono_drawn_in_colour",
            vec![],
        );
    }

    pub fn say_monochrome(&self) {
        warn(
            &format!(
                "emoji rendered monochrome (no colour path on this ffmpeg; --emoji-assets DIR for colour). {}",
                self.detail
            ),
            "emoji_monochrome",
            vec![],
        );
    }

    /// Why a run that may choose draws none.
    pub fn why_none(&self) -> &'static str {
        if self.libass_glyph == Some(false) {
            "libass draws no emoji glyph on this build (an empty box at best)"
        } else {
            "no face here draws them"
        }
    }

    /// `count` emoji are not in the drawn text: because of `why`, or because that was asked for.
    pub fn say_left_out(&self, count: usize, why: Option<&str>) {
        let Some(why) = why else {
            info("emoji: stripped from the drawn text (--emoji none)");
            return;
        };
        warn(
            &format!(
                "emoji: {count} left out of the drawn text: {why} -- pass --emoji-assets DIR to draw them as PNGs"
            ),
            "emoji_not_drawn",
            vec![("count", json!(count)), ("reason", json!(self.detail))],
        );
    }

    /// The emoji the folder has no picture for.
    pub fn say_missing(&self, missing: &[String]) {
        if missing.is_empty() {
            return;
        }
        let kept = match self.libass_glyph {
            Some(false) => ", and libass draws no emoji glyph on this build: an empty box at best",
            Some(true) => " for libass to draw with an installed face",
            None => {
                " for libass to draw with an installed face (whether one has the glyph was not measured)"
            }
        };
        warn(
            &format!(
                "no PNG in the assets directory for {} -- those clusters stay in the text{kept}",
                missing.join(", ")
            ),
            "emoji_assets_missing",
            vec![("missing", json!(missing))],
        );
    }
}

/// What a program printed, if it ended well within the time.
fn printed(cmd: &mut Command, limit: Duration) -> Option<Vec<u8>> {
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut pipe = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut out = Vec::new();
        std::io::Read::read_to_end(&mut pipe, &mut out)
            .is_ok()
            .then_some(out)
    });
    let started = Instant::now();
    let ended = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if started.elapsed() < limit => {
                std::thread::sleep(Duration::from_millis(5));
            }
            _ => break None,
        }
    };
    if ended.is_none() {
        let _ = child.kill();
        let _ = child.wait();
    }
    let out = reader.join().ok().flatten()?;
    ended.is_some_and(|s| s.success()).then_some(out)
}

/// An installed colour emoji face: its family and file, and whether fontconfig answered at all.
fn color_font() -> (Option<String>, Option<String>, bool) {
    const FAMILIES: [&str; 3] = ["Noto Color Emoji", "Apple Color Emoji", "Segoe UI Emoji"];
    let Some(exe) = crate::runner::which("fc-list") else {
        return (None, None, false);
    };
    for family in FAMILIES {
        let mut cmd = Command::new(&exe);
        cmd.args([&format!(":family={family}"), "file"]);
        let Some(out) = printed(&mut cmd, Duration::from_secs(10)) else {
            return (None, None, false);
        };
        for line in String::from_utf8_lossy(&out).lines() {
            let path = match line.split_once(": ") {
                Some((path, _)) => path.trim(),
                None => line.trim().trim_end_matches(':'),
            };
            if !path.is_empty() && Path::new(path).exists() {
                return (Some(family.into()), Some(path.into()), true);
            }
        }
    }
    (None, None, true)
}

/// One subtitle as libass draws it on black, `side` pixels square, as RGB.
fn drawn(text: &str, side: usize, style: &str, fonts_dir: Option<&str>) -> Option<Vec<u8>> {
    let exe = crate::runner::which("ffmpeg")?;
    let dir = make_temp_dir("ffmpeg-skill-emoji-");
    let srt = crate::os::path_join(&dir, "e.srt");
    let written = std::fs::write(&srt, format!("1\n00:00:00,000 --> 00:00:01,000\n{text}\n"));
    let mut filter = format!("subtitles={}{style}", escape_filter_path(&srt));
    if let Some(d) = fonts_dir.filter(|d| !d.is_empty()) {
        filter += &format!(":fontsdir={}", escape_filter_path(d));
    }
    let out = written.ok().and_then(|()| {
        let mut cmd = Command::new(exe);
        cmd.args(["-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i"])
            .arg(format!("color=c=black:s={side}x{side}:d=0.04"))
            .args(["-vf", &filter, "-frames:v", "1", "-f", "rawvideo"])
            .args(["-pix_fmt", "rgb24", "-"]);
        printed(&mut cmd, Duration::from_secs(20))
    });
    remove_temp_dir(&dir);
    out.filter(|o| o.len() >= side * side * 3)
}

/// Does libass draw an emoji in colour?
fn color_probe() -> Option<bool> {
    let picture = drawn("🎉", 64, "", None)?;
    Some(picture.chunks_exact(3).any(|p| {
        let (low, high) = (p.iter().min().unwrap(), p.iter().max().unwrap());
        high - low > 40
    }))
}

/// Does libass draw an emoji at all, and not the box of a character no font has?
fn glyph_probe(fonts_dir: Option<&str>) -> Option<bool> {
    let style = ":force_style='FontSize=64,Alignment=5'";
    let emoji = drawn("🎉", 96, style, fonts_dir);
    let nothing = drawn("\u{10FFFD}", 96, style, fonts_dir);
    let (emoji, nothing) = (emoji?, nothing?);
    Some(emoji.iter().any(|v| *v > 60) && emoji != nothing)
}

type Asked = (Option<String>, Option<String>);

/// emoji_support(assets, probe=True, fonts_dir): measured once for each pair of folders.
pub fn support(assets: Option<&str>, fonts_dir: Option<&str>) -> Support {
    static KNOWN: Mutex<Vec<(Asked, Support)>> = Mutex::new(Vec::new());
    static COLOR: OnceLock<Option<bool>> = OnceLock::new();
    let named = |d: Option<&str>| d.filter(|d| !d.is_empty()).map(String::from);
    let asked = (named(assets), named(fonts_dir));
    let known = KNOWN.lock().unwrap();
    if let Some(found) = known.iter().find(|k| k.0 == asked) {
        return found.1.clone();
    }
    drop(known);
    let (family, file, answered) = color_font();
    let libass_color = *COLOR.get_or_init(color_probe);
    let libass_glyph = match libass_color {
        Some(true) => Some(true),
        Some(false) => glyph_probe(fonts_dir),
        None => None,
    };
    let assets = assets
        .filter(|a| !a.is_empty() && Path::new(a).is_dir())
        .map(String::from);
    let mode = if libass_color == Some(true) {
        "color"
    } else if assets.is_some() {
        "png"
    } else if family.is_some() && libass_glyph == Some(false) {
        "none"
    } else if family.is_some() || libass_glyph == Some(true) {
        "mono"
    } else {
        "none"
    };
    let detail = if !answered {
        "no fontconfig on this machine; the PNG overlay path needs none".into()
    } else if libass_color == Some(true) {
        format!(
            "{} renders in colour through libass on this ffmpeg",
            family.as_deref().unwrap_or("an installed face")
        )
    } else if let Some(family) = &family {
        match (libass_glyph, libass_color) {
            (Some(false), _) => format!(
                "{family} installed but libass draws no emoji glyph from it on this build (the render matches a code point no font has: an empty box or nothing)"
            ),
            (_, Some(false)) => {
                format!("{family} installed but libass renders it monochrome on this build")
            }
            _ => format!("{family} installed; the colour render probe was not run"),
        }
    } else if assets.is_some() {
        "no colour emoji family installed; using the PNG assets directory".into()
    } else if libass_glyph == Some(true) {
        "no colour emoji family installed; libass draws the emoji monochrome from an installed face"
            .into()
    } else {
        "no colour emoji family installed and no --emoji-assets directory".into()
    };
    let found = Support {
        mode,
        color_font: family,
        color_font_file: file,
        libass_color,
        libass_glyph,
        assets,
        detail,
    };
    KNOWN.lock().unwrap().push((asked, found.clone()));
    found
}

/// One picture on the frame: which, how large, where, from when to when, and its fades.
#[derive(Clone, PartialEq)]
pub struct Layer {
    pub asset: String,
    pub size: i64,
    /// A place in pixels, or an expression of the time.
    pub x: X,
    pub y: i64,
    pub start: f64,
    pub end: f64,
    pub fade_in: f64,
    pub fade_out: f64,
}

#[derive(Clone, PartialEq)]
pub enum X {
    At(i64),
    Moves(String),
}

/// Seconds as whole milliseconds, as `{:.3f}` writes them.
fn ms(v: f64) -> i64 {
    (crate::round_to(v, 3) * 1000.0).round() as i64
}

type Group = (String, i64, i64, i64, Option<(i64, i64)>);

impl Layer {
    /// Layers that share one input and its fades.
    fn group(&self) -> Group {
        let fades = (ms(self.fade_in), ms(self.fade_out));
        let window = (fades != (0, 0)).then(|| (ms(self.start), ms(self.end)));
        (self.asset.clone(), self.size, fades.0, fades.1, window)
    }
}

/// How the layers are put on the picture.
pub struct Onto<'a> {
    pub base: &'a str,
    pub out: &'a str,
    pub first_input: usize,
    pub to_yuv: &'a str,
    pub base_chain: &'a str,
    pub overlay_opts: &'a str,
}

/// emoji_filter_chain(plan, ...): the chains, and the inputs they read.
pub fn filter_chain(layers: &[Layer], onto: &Onto) -> (Vec<String>, Vec<Vec<String>>) {
    if layers.is_empty() {
        return (vec![], vec![]);
    }
    let mut groups: Vec<Group> = Vec::new();
    for l in layers {
        if !groups.contains(&l.group()) {
            groups.push(l.group());
        }
    }
    let mut chains = Vec::new();
    let mut inputs = Vec::new();
    for (k, group) in groups.iter().enumerate() {
        let (asset, size, fade_in, fade_out, window) = group;
        let uses = layers.iter().filter(|l| l.group() == *group).count();
        let mut chain = format!(
            "[{}:v]format=rgba,scale={size}:{size}",
            onto.first_input + k
        );
        if let Some((start, end)) = window {
            let s = |ms: i64| format!("{:.3}", ms as f64 / 1000.0);
            let words = ["-loop", "1", "-t", &s(*end), "-i", asset];
            inputs.push(words.iter().map(|w| w.to_string()).collect());
            if *fade_in != 0 {
                chain += &format!(",fade=t=in:st={}:d={}:alpha=1", s(*start), s(*fade_in));
            }
            if *fade_out != 0 {
                let from = (*start).max(end - fade_out);
                chain += &format!(",fade=t=out:st={}:d={}:alpha=1", s(from), s(*fade_out));
            }
        } else {
            inputs.push(vec!["-i".into(), asset.clone()]);
        }
        chain += onto.to_yuv;
        if uses > 1 {
            chain += &format!(",split={uses}");
        }
        for j in 0..uses {
            chain += &format!("[e{k}_{j}]");
        }
        chains.push(chain);
    }
    let mut current = onto.base.to_string();
    if !onto.base_chain.is_empty() {
        chains.push(format!("[{current}]{}null[ebase]", onto.base_chain));
        current = "ebase".into();
    }
    let mut used = vec![0usize; groups.len()];
    for (j, l) in layers.iter().enumerate() {
        let k = groups.iter().position(|g| *g == l.group()).unwrap();
        let next = if j + 1 == layers.len() {
            onto.out.to_string()
        } else {
            format!("eov{j}")
        };
        let x = match &l.x {
            X::At(x) => x.to_string(),
            X::Moves(x) => format!("'{x}'"),
        };
        chains.push(format!(
            "[{current}][e{k}_{}]overlay=x={x}:y={}:enable='between(t,{:.3},{:.3})'{}[{next}]",
            used[k], l.y, l.start, l.end, onto.overlay_opts
        ));
        used[k] += 1;
        current = next;
    }
    (chains, inputs)
}

/// Refuse more layers than --emoji-max.
pub fn refuse_too_many(count: usize, max: i128) {
    if count as i128 > max {
        die_with(
            "input",
            format!(
                "{count} emoji overlays would be built for this job (limit {max}, --emoji-max raises it); ffmpeg's filter graph and the per-frame cost both grow linearly -- split the job, or use --emoji none"
            ),
            DieOpts::default(),
        );
    }
}

/// The text without its emoji, and without the doubled spaces they leave.
pub fn words_only(text: &str) -> String {
    let mut left: Vec<char> = text.chars().collect();
    for (at, cluster) in emoji_clusters(&left).iter().rev() {
        left.drain(*at..at + cluster.len());
    }
    let blank = |c: char| c == ' ' || c == '\t';
    let mut out = String::new();
    for run in left.chunk_by(|a, b| blank(*a) && blank(*b)) {
        if run.len() > 1 {
            out.push(' ');
        } else {
            out.extend(run);
        }
    }
    out.trim_matches(ws).to_string()
}
