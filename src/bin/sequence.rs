//! sequence: a port of ffmpeg-skill's sequence.py. A numbered image sequence made into a video:
//! --pattern is a printf pattern (`frame_%04d.png`, consecutive from --start-number, a gap named
//! and what it left out warned) or a glob (`*.png`, in natural name order), resolved and checked
//! on disk, fed to ffmpeg as a concat list whose durations are whole microseconds at the exact
//! --fps; every frame is decoded through that list first and one that does not decode refused.
//! tests/compare.py runs both on the same inputs and compares the results.
//!
//! Not ported yet (refused, exit 2): --plan, --hw, a replayed plan's frame digest
//! ($FFMPEG_SKILL_REPLAY_SEQUENCE_FRAMES), a recursive `**` glob, a printf conversion of a float
//! in exponent form (%e, %g), and the environment variables listed in runner::refuse_env.

use ffskill::analysis::{display_size, square_pixels_note};
use ffskill::args::{Opt, Ty, Val, apply_common, choice, common, opt, parse_opts};
use ffskill::decision::{
    X264_PRESETS, concat_list_line, default_output_ext, even, exact_rate_opt, fmt_secs, truthy,
    video_args_for_source,
};
use ffskill::emit::{emit, result_video};
use ffskill::os::path_child;
use ffskill::probe::{Role, probe};
use ffskill::py::{g, path_name, path_str, py_float, py_str, repr};
use ffskill::runner::{
    ffmpeg_base, make_temp_dir, realpath, refuse_env, refuse_output_is_input, remove_temp_dir,
    require_tool, run_ffmpeg, run_quiet,
};
use ffskill::state::{die, info, not_ported, note, py_crash, refuse, warn};
use serde_json::json;
use std::cmp::Ordering;
use std::path::Path;

const TOOL: &str = "sequence";

fn options() -> Vec<Opt> {
    let mut o = vec![
        opt(&["--dir"], "dir", Ty::Str, "", Val::None),
        opt(&["--pattern"], "pattern", Ty::Str, "", Val::None),
        opt(&["-o", "--output"], "output", Ty::Str, "", Val::None),
        opt(
            &["--fps"],
            "fps",
            Ty::Fps,
            "output frame rate, the framerate (default 30)",
            Val::Float(30.0),
        ),
        opt(
            &["--start-number"],
            "start_number",
            Ty::Int,
            "first frame index, for a printf pattern (default 0)",
            Val::Int(0),
        ),
        opt(
            &["--width"],
            "width",
            Ty::Int,
            "output width in px; with --height also given, both are used directly",
            Val::None,
        ),
        opt(
            &["--height"],
            "height",
            Ty::Int,
            "output height in px; with --width also given, both are used directly",
            Val::None,
        ),
        choice(&["--preset"], "preset", &X264_PRESETS, "medium"),
    ];
    o.extend(common(18));
    o
}

/// `pattern % i` for one int argument, as Python's printf-style formatting does it; Err where
/// Python raises TypeError or ValueError.
fn percent(pattern: &str, i: i128) -> Result<String, ()> {
    let c: Vec<char> = pattern.chars().collect();
    let mut out = String::new();
    let mut used = false;
    let mut k = 0;
    while k < c.len() {
        if c[k] != '%' {
            out.push(c[k]);
            k += 1;
            continue;
        }
        k += 1;
        if k >= c.len() {
            return Err(());
        }
        if c[k] == '%' {
            out.push('%');
            k += 1;
            continue;
        }
        if c[k] == '(' {
            return Err(());
        }
        let (mut left, mut zero, mut plus, mut space, mut alt) =
            (false, false, false, false, false);
        while k < c.len() && "-0+ #".contains(c[k]) {
            match c[k] {
                '-' => left = true,
                '0' => zero = true,
                '+' => plus = true,
                ' ' => space = true,
                _ => alt = true,
            }
            k += 1;
        }
        let mut width = 0usize;
        if k < c.len() && c[k] == '*' {
            return Err(());
        }
        while k < c.len() && c[k].is_ascii_digit() {
            width = width
                .saturating_mul(10)
                .saturating_add(c[k] as usize - '0' as usize);
            k += 1;
        }
        let mut prec: Option<usize> = None;
        if k < c.len() && c[k] == '.' {
            k += 1;
            if k < c.len() && c[k] == '*' {
                return Err(());
            }
            let mut p = 0usize;
            while k < c.len() && c[k].is_ascii_digit() {
                p = p
                    .saturating_mul(10)
                    .saturating_add(c[k] as usize - '0' as usize);
                k += 1;
            }
            prec = Some(p);
        }
        while k < c.len() && "hlL".contains(c[k]) {
            k += 1;
        }
        if k >= c.len() {
            return Err(());
        }
        let conv = c[k];
        k += 1;
        if !"diouxXeEfFgGcrsa".contains(conv) {
            return Err(());
        }
        if used {
            return Err(());
        }
        used = true;
        if width > 100_000 || prec.is_some_and(|p| p > 100_000) {
            not_ported(TOOL, "a frame pattern with a field wider than 100000");
        }
        let sign = if plus {
            "+"
        } else if space {
            " "
        } else {
            ""
        };
        let (body, numeric, prefix) = match conv {
            'd' | 'i' | 'u' => {
                let mut d = i.to_string();
                if let Some(p) = prec {
                    while d.len() < p {
                        d.insert(0, '0');
                    }
                }
                (d, true, sign.to_string())
            }
            'o' | 'x' | 'X' => {
                let mut d = match conv {
                    'o' => format!("{i:o}"),
                    'x' => format!("{i:x}"),
                    _ => format!("{i:X}"),
                };
                if let Some(p) = prec {
                    while d.len() < p {
                        d.insert(0, '0');
                    }
                }
                let pre = if alt {
                    match conv {
                        'o' => "0o",
                        'x' => "0x",
                        _ => "0X",
                    }
                } else {
                    ""
                };
                (d, true, format!("{sign}{pre}"))
            }
            'f' | 'F' => {
                let p = prec.unwrap_or(6);
                let mut d = format!("{:.*}", p, i as f64);
                if alt && p == 0 {
                    d.push('.');
                }
                (d, true, sign.to_string())
            }
            'c' => {
                let Some(ch) = u32::try_from(i).ok().and_then(char::from_u32) else {
                    return Err(());
                };
                (ch.to_string(), false, String::new())
            }
            's' | 'r' | 'a' => {
                let mut d = i.to_string();
                if let Some(p) = prec {
                    d.truncate(p);
                }
                (d, false, String::new())
            }
            _ => not_ported(TOOL, "a frame pattern with an exponent-form conversion"),
        };
        let len = prefix.chars().count() + body.chars().count();
        if len >= width {
            out.push_str(&prefix);
            out.push_str(&body);
        } else if left {
            out.push_str(&prefix);
            out.push_str(&body);
            out.push_str(&" ".repeat(width - len));
        } else if zero && numeric {
            out.push_str(&prefix);
            out.push_str(&"0".repeat(width - len));
            out.push_str(&body);
        } else {
            out.push_str(&" ".repeat(width - len));
            out.push_str(&prefix);
            out.push_str(&body);
        }
    }
    if !used {
        return Err(());
    }
    Ok(out)
}

/// fnmatch on one name (case-sensitive, as pathlib's POSIX glob).
fn fnmatch(name: &[char], pat: &[char]) -> bool {
    if pat.is_empty() {
        return name.is_empty();
    }
    match pat[0] {
        '*' => (0..=name.len()).any(|i| fnmatch(&name[i..], &pat[1..])),
        '?' => !name.is_empty() && fnmatch(&name[1..], &pat[1..]),
        '[' => {
            // a set, closed by the first ] after its first character; else a literal [
            let mut j = 1;
            if j < pat.len() && pat[j] == '!' {
                j += 1;
            }
            if j < pat.len() && pat[j] == ']' {
                j += 1;
            }
            while j < pat.len() && pat[j] != ']' {
                j += 1;
            }
            if j >= pat.len() {
                return !name.is_empty() && name[0] == '[' && fnmatch(&name[1..], &pat[1..]);
            }
            if name.is_empty() {
                return false;
            }
            let mut set = &pat[1..j];
            let negate = set.first() == Some(&'!');
            if negate {
                set = &set[1..];
            }
            let mut hit = false;
            let mut q = 0;
            while q < set.len() {
                if q + 2 < set.len() && set[q + 1] == '-' {
                    if set[q] <= name[0] && name[0] <= set[q + 2] {
                        hit = true;
                    }
                    q += 3;
                } else {
                    if set[q] == name[0] {
                        hit = true;
                    }
                    q += 1;
                }
            }
            hit != negate && fnmatch(&name[1..], &pat[j + 1..])
        }
        ch => !name.is_empty() && name[0] == ch && fnmatch(&name[1..], &pat[1..]),
    }
}

/// Path(directory).glob(pattern) on Python 3.11: Err(()) for an unacceptable pattern.
fn glob(directory: &str, pattern: &str) -> Result<Vec<String>, ()> {
    let (anchor, parts) = ffskill::os::HERE.parts(pattern);
    if !anchor.is_empty() {
        py_crash("NotImplementedError: Non-relative patterns are unsupported");
    }
    if parts.is_empty() {
        return Err(());
    }
    if parts.iter().any(|p| p == "**") {
        not_ported(TOOL, "a recursive ** glob");
    }
    let mut paths = vec![path_str(directory)];
    for (n, part) in parts.iter().enumerate() {
        let last = n + 1 == parts.len();
        let wild = part.contains('*') || part.contains('?') || part.contains('[');
        let mut next = vec![];
        for p in &paths {
            if !wild {
                let child = path_child(p, part);
                let ok = if last {
                    Path::new(&child).exists()
                } else {
                    Path::new(&child).is_dir()
                };
                if ok {
                    next.push(child);
                }
                continue;
            }
            let Ok(entries) = std::fs::read_dir(if p.is_empty() { "." } else { p }) else {
                continue;
            };
            // names are matched without case where the system compares them so
            let folded = |s: &str| -> Vec<char> {
                if ffskill::os::WINDOWS {
                    s.to_lowercase().chars().collect()
                } else {
                    s.chars().collect()
                }
            };
            let pat = folded(part);
            for e in entries.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                let child = path_child(p, &name);
                if !last && !Path::new(&child).is_dir() {
                    continue;
                }
                if fnmatch(&folded(&name), &pat) {
                    next.push(child);
                }
            }
        }
        paths = next;
    }
    Ok(paths)
}

#[derive(PartialEq, Eq)]
enum Tok {
    S(String),
    N(String),
}

/// natural_key(name): digit runs compared as numbers, the rest case-insensitively.
fn natural_key(name: &str) -> Vec<Tok> {
    let mut out = vec![];
    let mut cur = String::new();
    let mut digits = false;
    for ch in name.chars() {
        let d = ch.is_ascii_digit();
        if d != digits {
            if digits {
                out.push(Tok::N(cur.clone()));
            } else {
                out.push(Tok::S(cur.to_lowercase()));
            }
            cur.clear();
            digits = d;
        }
        cur.push(ch);
    }
    if digits {
        out.push(Tok::N(cur));
    } else {
        out.push(Tok::S(cur.to_lowercase()));
    }
    out
}

fn cmp_tok(a: &Tok, b: &Tok) -> Ordering {
    match (a, b) {
        (Tok::S(x), Tok::S(y)) => x.cmp(y),
        (Tok::N(x), Tok::N(y)) => {
            let (x, y) = (x.trim_start_matches('0'), y.trim_start_matches('0'));
            x.len().cmp(&y.len()).then(x.cmp(y))
        }
        _ => Ordering::Equal,
    }
}

fn cmp_key(a: &[Tok], b: &[Tok]) -> Ordering {
    for (x, y) in a.iter().zip(b) {
        let o = cmp_tok(x, y);
        if o != Ordering::Equal {
            return o;
        }
    }
    a.len().cmp(&b.len())
}

/// frame_paths(directory, pattern, start): the frames and, for a printf pattern, the first index
/// past them.
fn frame_paths(
    directory: &str,
    pattern: &str,
    start: i128,
) -> Result<(Vec<String>, Option<i128>), ()> {
    if !pattern.contains('%') {
        let mut found = glob(directory, pattern)?;
        found.sort_by(|a, b| {
            cmp_key(&natural_key(&path_name(a)), &natural_key(&path_name(b))).then(a.cmp(b))
        });
        return Ok((found, None));
    }
    let dir = path_str(directory);
    let mut frames = vec![];
    let mut i = start;
    loop {
        let p = path_child(&dir, &percent(pattern, i)?);
        if !Path::new(&p).exists() {
            break;
        }
        frames.push(path_str(&p));
        i += 1;
    }
    Ok((frames, Some(i)))
}

/// _frames_after(directory, pattern, index): files matching the printf pattern above `index`.
fn frames_after(directory: &str, pattern: &str, index: i128) -> Vec<String> {
    // re.search(r"%0?(\d*)d", pattern)
    let b: Vec<char> = pattern.chars().collect();
    let mut hit = None;
    for s in 0..b.len() {
        if b[s] != '%' {
            continue;
        }
        let mut j = s + 1;
        if j < b.len() && b[j] == '0' {
            j += 1;
        }
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
        }
        if j < b.len() && b[j] == 'd' {
            hit = Some((s, j + 1));
            break;
        }
        // `0?` may give back its zero to `\d*`: the same end either way
    }
    let Some((s, e)) = hit else { return vec![] };
    let pre: String = b[..s].iter().collect();
    let post: String = b[e..].iter().collect();
    let Ok(entries) = std::fs::read_dir(directory) else {
        return vec![];
    };
    let mut found: Vec<(String, String)> = vec![];
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let Some(mid) = name
            .strip_prefix(pre.as_str())
            .and_then(|r| r.strip_suffix(post.as_str()))
        else {
            continue;
        };
        if name.len() < pre.len() + post.len()
            || mid.is_empty()
            || !mid.chars().all(|c| c.is_ascii_digit())
        {
            continue;
        }
        let n = mid.trim_start_matches('0');
        let num = if n.is_empty() { "0" } else { n }.to_string();
        let idx = index.to_string();
        let above = num.len() > idx.len() || (num.len() == idx.len() && num > idx);
        if above {
            found.push((num, path_child(&path_str(directory), &name)));
        }
    }
    found.sort_by(|a, b| {
        a.0.len()
            .cmp(&b.0.len())
            .then(a.0.cmp(&b.0))
            .then(a.1.cmp(&b.1))
    });
    found.into_iter().map(|x| x.1).collect()
}

/// round(i * 1_000_000 / rate) for a rate n/d, halves to even.
fn at_us(i: i128, rate: (i128, i128)) -> i128 {
    let (n, d) = (i * 1_000_000 * rate.1, rate.0);
    let (q, r) = (n.div_euclid(d), n.rem_euclid(d));
    match (2 * r).cmp(&d) {
        Ordering::Greater => q + 1,
        Ordering::Equal => q + (q & 1),
        Ordering::Less => q,
    }
}

fn frame_durations(count: usize, rate: (i128, i128)) -> Vec<i128> {
    (0..count as i128)
        .map(|i| at_us(i + 1, rate) - at_us(i, rate))
        .collect()
}

fn concat_list(frames: &[String], rate: (i128, i128)) -> String {
    let mut lines = vec![];
    let framerate = format!("option framerate {}/{}", rate.0, rate.1);
    for (f, us) in frames.iter().zip(frame_durations(frames.len(), rate)) {
        lines.push(concat_list_line(f));
        lines.push(framerate.clone());
        lines.push(format!("duration {}.{:06}", us / 1_000_000, us % 1_000_000));
    }
    lines.push(concat_list_line(frames.last().unwrap()));
    lines.push(framerate);
    lines.join("\n")
}

/// undecodable_frames(list, frames, rate): the frames that do not decode; None when unchecked.
fn undecodable_frames(list: &str, frames: &[String], rate: (i128, i128)) -> Option<Vec<String>> {
    let cmd: Vec<String> = [
        require_tool("ffprobe").as_str(),
        "-v",
        "error",
        "-f",
        "concat",
        "-safe",
        "0",
        "-i",
        list,
        "-select_streams",
        "v:0",
        "-show_entries",
        "frame=best_effort_timestamp_time",
        "-of",
        "csv=p=0",
    ]
    .map(String::from)
    .to_vec();
    let out = run_quiet(cmd);
    if out.code != 0 {
        return None;
    }
    let r = rate.0 as f64 / rate.1 as f64;
    let mut decoded = std::collections::HashSet::new();
    for line in ffskill::analysis::py_splitlines(&out.stdout) {
        let t = line.trim().trim_end_matches(',');
        if let Some(x) = ffskill::state::parse_py_float(t) {
            let v = x * r;
            if v.is_finite() {
                decoded.insert(v.round_ties_even() as i128);
            }
        }
    }
    if decoded.is_empty() {
        return None;
    }
    Some(
        frames
            .iter()
            .enumerate()
            .filter(|(i, _)| !decoded.contains(&(*i as i128)))
            .map(|(_, f)| f.clone())
            .collect(),
    )
}

fn main() {
    refuse_env(TOOL);
    let opts = options();
    let mut a = parse_opts(TOOL, &opts, false, &["dir", "pattern"]);
    a.vals.insert("crf", Val::Int(18));
    apply_common(TOOL, &opts, &mut a);
    let crf = a.int("crf").unwrap_or(18) as i64;
    let preset = a.str("preset").unwrap();
    let dir = a.str("dir").unwrap();
    let pattern = a.str("pattern").unwrap();
    let start = a.int("start_number").unwrap_or(0);
    let (width, height) = (a.int("width"), a.int("height"));

    for (flag, value) in [("--width", width), ("--height", height)] {
        if let Some(v) = value
            && v < 1
        {
            die(format!(
                "{flag} must be a positive number of pixels, got {v}"
            ));
        }
    }
    let fps = a.rate("fps").map(|r| r.value).unwrap_or(30.0);
    let Some(rate) = exact_rate_opt(fps) else {
        die(format!(
            "--fps: frame rate {} is not usable for a timeline",
            py_float(fps)
        ))
    };
    if std::env::var("FFMPEG_SKILL_REPLAY_SEQUENCE_FRAMES").is_ok_and(|v| !v.is_empty()) {
        not_ported(TOOL, "$FFMPEG_SKILL_REPLAY_SEQUENCE_FRAMES");
    }
    if !Path::new(&dir).is_dir() {
        die(format!("--dir not found or not a directory: {dir}"));
    }
    let Ok((frames, next_index)) = frame_paths(&dir, &pattern, start) else {
        die(format!("bad frame pattern '{pattern}'"))
    };
    let mut resolved = vec![];
    for f in &frames {
        if std::fs::metadata(f).is_err() {
            not_ported(TOOL, "a frame that cannot be resolved (a broken link)");
        }
        resolved.push(realpath(f));
    }
    for r in &resolved {
        if !Path::new(r).is_file() {
            refuse(
                "input",
                "media_path_not_a_file",
                format!("{} is not a regular image file", repr(r)),
                None,
                json!({"path": r}),
            );
        }
    }
    match next_index {
        None => {
            if frames.is_empty() {
                die(format!("no files in {dir} match glob '{pattern}'"));
            }
            info(&format!(
                "found {} frames matching '{pattern}'",
                frames.len()
            ));
        }
        Some(next) => {
            if frames.is_empty() {
                let first = percent(&pattern, start).unwrap_or_default();
                die(format!(
                    "first frame not found: {} (check --pattern / --start-number)",
                    path_child(&dir, &first)
                ));
            }
            info(&format!(
                "found {} consecutive frames from index {start}",
                frames.len()
            ));
            let later = frames_after(&dir, &pattern, next);
            if !later.is_empty() {
                let missing = percent(&pattern, next).unwrap_or_default();
                let first = path_name(&later[0]);
                warn(
                    &format!(
                        "frame {missing} is missing; {} later frame(s) (from {first}) are NOT in the sequence -- fill the gap or rename them",
                        later.len()
                    ),
                    "sequence_gap",
                    vec![
                        ("missing", json!(missing)),
                        ("frames_left_out", json!(later.len())),
                        ("first_left_out", json!(first)),
                    ],
                );
            }
        }
    }

    let name = path_name(&dir);
    let named = if ["", ".", ".."].contains(&name.as_str()) {
        realpath(&dir)
    } else {
        path_str(&dir)
    };
    let base = named.trim_end_matches(['/', '\\']).to_string();
    let base = if base.is_empty() {
        "sequence".to_string()
    } else {
        base
    };
    let output = a
        .str("output")
        .filter(|o| !o.is_empty())
        .unwrap_or_else(|| default_output_ext(&base, "sequence", "mp4"));
    let sources: Vec<String> = frames.iter().chain(resolved.iter()).cloned().collect();
    refuse_output_is_input(&output, &sources, "the result would replace the source");

    let frame_meta = probe(&resolved[0], Role::Input);
    if !truthy(&frame_meta["video"]) {
        die(format!("{} is not a readable image", frames[0]));
    }
    let (sw, sh) = display_size(&frame_meta["video"]);
    if let Some(n) = square_pixels_note(&frame_meta["video"], "the first frame") {
        note(n);
    }
    let (out_w, out_h) = match (width, height) {
        (Some(w), Some(h)) => (even(w as f64), even(h as f64)),
        (Some(w), None) => {
            if sw == 0 {
                py_crash("ZeroDivisionError: division by zero");
            }
            let w = even(w as f64);
            (w, even(w as f64 * sh as f64 / sw as f64))
        }
        (None, Some(h)) => {
            if sh == 0 {
                py_crash("ZeroDivisionError: division by zero");
            }
            let h = even(h as f64);
            (even(h as f64 * sw as f64 / sh as f64), h)
        }
        (None, None) => (even(sw as f64), even(sh as f64)),
    };

    let tmp = make_temp_dir("ffmpeg-skill-sequence-");
    let list = ffskill::os::path_join(&tmp, "frames.txt");
    let text = concat_list(&resolved, rate);
    if ffskill::os::write_text(&list, text).is_err() {
        not_ported(TOOL, "a frame list that cannot be written");
    }
    match undecodable_frames(&list, &frames, rate) {
        None => note(
            "the frames could not be checked before the encode (ffprobe failed on the frame list); a frame that does not decode would be left out of the video",
        ),
        Some(bad) if !bad.is_empty() => {
            let mut names = bad
                .iter()
                .take(5)
                .map(|f| path_name(f))
                .collect::<Vec<_>>()
                .join(", ");
            if bad.len() > 5 {
                names.push_str(&format!(" and {} more", bad.len() - 5));
            }
            refuse(
                "input",
                "still_unreadable",
                format!(
                    "{} of {} frames do not decode as an image ({names}); they would be missing from the video. Replace or remove them",
                    bad.len(),
                    frames.len()
                ),
                None,
                json!({"path": bad[0], "frames": bad, "frames_unreadable": bad.len(), "frames_total": frames.len()}),
            );
        }
        _ => {}
    }
    let mut cmd = ffmpeg_base();
    cmd.extend([
        "-f".into(),
        "concat".into(),
        "-safe".into(),
        "0".into(),
        "-i".into(),
        list.clone(),
    ]);
    cmd.extend([
        "-vf".into(),
        format!("scale={out_w}:{out_h},setsar=1,fps={}/{}", rate.0, rate.1),
    ]);
    cmd.extend(video_args_for_source(crf, &preset, &frame_meta));
    let total: i128 = frame_durations(frames.len(), rate).iter().sum();
    cmd.extend([
        "-t".into(),
        format!("{}.{:06}", total / 1_000_000, total % 1_000_000),
        "-an".into(),
        output.clone(),
    ]);
    run_ffmpeg(cmd, true);
    remove_temp_dir(&tmp);

    let result = probe(&output, Role::Output);
    let v = result_video(&result);
    let fps_out = v["fps"].as_f64().unwrap_or_else(|| {
        py_crash("TypeError: unsupported format string passed to NoneType.__format__")
    });
    info(&format!(
        "wrote {output} ({}, {}x{}, {}fps)",
        fmt_secs(result["duration"].as_f64()),
        py_str(&v["width"]),
        py_str(&v["height"]),
        g(fps_out)
    ));
    emit(&output, vec![]);
}
