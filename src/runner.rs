//! Running ffmpeg and ffprobe the way ffmpeg-skill's runner does: the binaries found on PATH and
//! checked once, every input guarded (URL, playlist, a dash-named file, the protocol whitelist),
//! every ffmpeg command checked before it runs (output is input, the output's folder and
//! extension, what the container holds, the build's encoders and filters, an existing output),
//! recorded, echoed, skipped under --dry-run, written beside an existing output and moved over it
//! only on success, retried with an even scale for an odd-sized picture, and killed past
//! --timeout. run_keeping_subtitles() keeps a source's subtitle and data streams where the
//! container takes them.

use crate::bounds::{
    owned_replaceable, record_checked, refuse_changed_output, refuse_input_outside,
    refuse_output_outside, remember, report_owned_targets,
};
use crate::py::{cmdline, g, repr, round_int};
use crate::state::{
    DieOpts, PROBE_TIMEOUT, die, die_with, info, not_ported, record_fallback, refuse, st,
};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub struct Output {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
    /// stdout as the bytes the child wrote (a raw PCM or picture pipe)
    pub raw: Vec<u8>,
}

impl Output {
    pub fn ok(&self) -> bool {
        self.code == 0
    }
}

/// os.path.realpath: links followed one component at a time, a link to a file that is not there
/// included; what does not exist is kept as named.
pub fn realpath(p: &str) -> String {
    fn walk(
        mut path: String,
        rest: &str,
        seen: &mut Vec<(String, Option<String>)>,
    ) -> (String, bool) {
        let mut rest: Vec<&str> = rest.split('/').rev().collect();
        while let Some(name) = rest.pop() {
            match name {
                "" | "." => continue,
                ".." => {
                    path = match path.rfind('/') {
                        Some(0) | None => "/".into(),
                        Some(i) => path[..i].to_string(),
                    };
                    continue;
                }
                _ => {}
            }
            let next = format!("{}/{name}", path.trim_end_matches('/'));
            let Ok(link) = std::fs::read_link(&next) else {
                path = next;
                continue;
            };
            match seen.iter().find(|(l, _)| *l == next) {
                Some((_, Some(done))) => {
                    path = done.clone();
                    continue;
                }
                Some((_, None)) => {
                    // a loop of links: the rest is kept as named
                    rest.reverse();
                    let tail = rest.join("/");
                    return (
                        if tail.is_empty() {
                            next
                        } else {
                            format!("{next}/{tail}")
                        },
                        false,
                    );
                }
                None => {}
            }
            seen.push((next.clone(), None));
            let link = link.to_string_lossy().into_owned();
            let from = if link.starts_with('/') {
                "/".to_string()
            } else {
                path.clone()
            };
            let (to, ok) = walk(from, &link, seen);
            if !ok {
                rest.reverse();
                let tail = rest.join("/");
                return (
                    if tail.is_empty() {
                        to
                    } else {
                        format!("{to}/{tail}")
                    },
                    false,
                );
            }
            if let Some(e) = seen.iter_mut().find(|(l, _)| *l == next) {
                e.1 = Some(to.clone());
            }
            path = to;
        }
        (path, true)
    }
    let full = crate::bounds::as_file(p);
    abspath(&walk("/".into(), &full, &mut vec![]).0)
}

/// os.path.abspath: absolute and normalised, links not followed.
pub fn abspath(p: &str) -> String {
    let path = Path::new(p);
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("/"))
            .join(path)
    };
    let mut out = PathBuf::from("/");
    for c in abs.components() {
        match c {
            std::path::Component::ParentDir => {
                out.pop();
            }
            std::path::Component::Normal(x) => out.push(x),
            _ => {}
        }
    }
    out.to_string_lossy().into_owned()
}

/// os.path.splitext(p)[1]: ".mp4", or "" (a leading dot of the name is not an extension).
pub fn ext_of(p: &str) -> String {
    let name = p.rsplit('/').next().unwrap_or(p);
    let stripped = name.trim_start_matches('.');
    match stripped.rfind('.') {
        Some(i) => stripped[i..].to_string(),
        None => String::new(),
    }
}

/// os.path.dirname
pub fn dirname(p: &str) -> String {
    match p.rfind('/') {
        Some(0) => "/".into(),
        Some(i) => p[..i].trim_end_matches('/').to_string(),
        None => String::new(),
    }
}

pub fn basename(p: &str) -> String {
    p.rsplit('/').next().unwrap_or(p).to_string()
}

/// The absolute path of `name` on PATH (shutil.which), or None.
pub fn which(name: &str) -> Option<String> {
    let path = std::env::var("PATH").ok()?;
    for dir in path.split(':') {
        if dir.is_empty() || dir == "." || !dir.starts_with('/') {
            continue; // the working directory is never searched (runner.safe_which)
        }
        let p = Path::new(dir).join(name);
        if let Ok(m) = std::fs::metadata(&p) {
            use std::os::unix::fs::PermissionsExt;
            if m.is_file() && m.permissions().mode() & 0o111 != 0 {
                return Some(p.to_string_lossy().into_owned());
            }
        }
    }
    None
}

fn missing_tool(name: &str) -> ! {
    die_with(
        "missing_tool",
        format!(
            "'{name}' was not found on PATH.\nInstall FFmpeg (which includes ffprobe) for Linux:\n  Debian/Ubuntu: sudo apt install ffmpeg\n  Fedora:        sudo dnf install ffmpeg\n  Arch:          sudo pacman -S ffmpeg"
        ),
        DieOpts {
            code: Some(127),
            ..Default::default()
        },
    )
}

/// The probe time limit: 120 s, or --timeout when that is lower.
pub fn probe_limit() -> f64 {
    let t = st().timeout;
    if t > 0.0 {
        t.min(PROBE_TIMEOUT)
    } else {
        PROBE_TIMEOUT
    }
}

/// (major, minor) of the build on PATH from `ffprobe -version`, (0, 0) when unreadable; read once.
pub fn ffmpeg_version() -> (i64, i64) {
    if let Some((v, _)) = st().ffmpeg_version {
        return v;
    }
    let mut found = ((0, 0), false);
    if let Some(exe) = which("ffprobe") {
        let out = capture_plain(&[exe, "-version".into()], Some(probe_limit()), false);
        if let Some(o) = out {
            let text = o.stdout;
            let re_rel = text.find("ffprobe version").and_then(|i| {
                let rest = text[i + "ffprobe version".len()..].trim_start();
                let rest = rest.strip_prefix('n').unwrap_or(rest);
                let (a, b) = rest.split_once('.')?;
                let minor: String = b.chars().take_while(char::is_ascii_digit).collect();
                Some((a.parse::<i64>().ok()?, minor.parse::<i64>().ok()?))
            });
            if let Some(v) = re_rel {
                found = (v, true);
            } else if let Some(line) = text.lines().find(|l| l.starts_with("libavutil")) {
                let n: String = line["libavutil".len()..]
                    .trim_start()
                    .chars()
                    .take_while(char::is_ascii_digit)
                    .collect();
                if let Ok(n) = n.parse::<i64>()
                    && n - 52 >= 4
                {
                    found = ((n - 52, 0), false);
                }
            }
        }
    }
    st().ffmpeg_version = Some(found);
    found.0
}

/// The absolute path of ffmpeg/ffprobe, its build checked (refused below 6.1), or a missing_tool exit.
pub fn require_tool(name: &str) -> String {
    let Some(path) = which(name) else {
        missing_tool(name)
    };
    let v = ffmpeg_version();
    let release = st().ffmpeg_version.map(|x| x.1).unwrap_or(false);
    if v != (0, 0) && (v.0 < 6 || (release && v < (6, 1))) {
        die_with(
            "missing_tool",
            format!(
                "FFmpeg {}.{} (read from ffprobe -version) is not supported since ffmpeg-skill 3.0.0 (5.x was deprecated in 2.14.0): a newer build is needed, FFmpeg 6.1 or later. On Linux:\n  Your distribution's own package may be older than that (Ubuntu 22.04 ships 4.4, Debian 12 ships 5.1).",
                v.0, v.1
            ),
            DieOpts {
                code: Some(127),
                reason: Some("ffmpeg_unsupported".into()),
                details: Some(json!({"version": format!("{}.{}", v.0, v.1), "required": "6.1"})),
                ..Default::default()
            },
        );
    }
    if v == (0, 0) || !release || !(6..=9).contains(&v.0) {
        not_ported(
            "ffmpeg-skill",
            "the untested-build warning (an FFmpeg outside 6.x-9.x or a git build)",
        );
    }
    path
}

fn read_all(mut r: impl Read + Send + 'static) -> std::thread::JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut buf = vec![];
        let _ = r.read_to_end(&mut buf);
        buf
    })
}

/// Run a child to its end with an optional time limit; None when it was killed at the limit.
/// `progress`: print percent / ETA on stderr from ffmpeg's -progress lines on stdout.
pub fn capture_plain(cmd: &[String], limit: Option<f64>, progress: bool) -> Option<Output> {
    capture_env(cmd, limit, progress, &[])
}

/// capture_plain() with variables added to the child's environment.
fn capture_env(
    cmd: &[String],
    limit: Option<f64>,
    progress: bool,
    env: &[(&str, String)],
) -> Option<Output> {
    let (out, stopped) = capture_child(cmd, limit, progress, env, false);
    stopped.is_none().then_some(out)
}

/// A child run to its end, and Some(it ended on SIGTERM) when it was stopped at `limit`. `sibling`:
/// one of this skill's tools, which stops its own ffmpeg and cleans up when it is asked to.
fn capture_child(
    cmd: &[String],
    limit: Option<f64>,
    progress: bool,
    env: &[(&str, String)],
    sibling: bool,
) -> (Output, Option<bool>) {
    use crate::signals;
    if signals::pending() != 0 && !signals::reports() {
        interrupted(&[]);
    }
    let mut child = match Command::new(&cmd[0])
        .args(&cmd[1..])
        .envs(env.iter().map(|(k, v)| (*k, v.as_str())))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(c) => c,
        Err(_) => missing_tool(&basename(&cmd[0])),
    };
    let err_h = read_all(child.stderr.take().unwrap());
    let stdout = child.stdout.take().unwrap();
    let total = st().duration_hint.unwrap_or(0.0);
    let t0 = Instant::now();
    let out_h = if progress {
        std::thread::spawn(move || {
            use std::io::BufRead;
            let mut last = String::new();
            for line in std::io::BufReader::new(stdout)
                .lines()
                .map_while(Result::ok)
            {
                let v = line
                    .strip_prefix("out_time_us=")
                    .or_else(|| line.strip_prefix("out_time_ms="));
                if let Some(Ok(us)) = v.map(str::parse::<i64>) {
                    let done = us as f64 / 1_000_000.0;
                    let elapsed = t0.elapsed().as_secs_f64();
                    let msg = if total > 0.0 {
                        let pct = (done / total * 100.0).min(99.9);
                        let eta = if pct > 0.5 {
                            elapsed / pct * (100.0 - pct)
                        } else {
                            0.0
                        };
                        format!("\r  {pct:5.1}%  {done:7.1}s / {total:.1}s  ETA {eta:4.0}s")
                    } else {
                        format!("\r  {done:7.1}s encoded")
                    };
                    if msg != last {
                        eprint!("{msg}");
                        last = msg;
                    }
                }
            }
            if !last.is_empty() {
                eprint!("\r{}\r", " ".repeat(last.len()));
            }
            vec![]
        })
    } else {
        read_all(stdout)
    };
    let mut stopped = None;
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) => {}
            Err(_) => break child.wait().unwrap(),
        }
        if signals::pending() != 0 {
            signals::stop_child(&mut child, sibling);
            continue;
        }
        if let Some(l) = limit
            && t0.elapsed().as_secs_f64() > l
        {
            stopped = Some(sibling && signals::stop_child(&mut child, true));
            let _ = child.kill();
            break child.wait().unwrap();
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    if signals::pending() != 0 && !signals::reports() {
        interrupted(cmd);
    }
    let raw = out_h.join().unwrap_or_default();
    let stdout = String::from_utf8_lossy(&raw).into_owned();
    let stderr = String::from_utf8_lossy(&err_h.join().unwrap_or_default()).into_owned();
    use std::os::unix::process::ExitStatusExt;
    let code = status
        .code()
        .unwrap_or_else(|| -status.signal().unwrap_or(1));
    let out = Output {
        code,
        stdout,
        stderr,
        raw,
    };
    (out, stopped)
}

/// runner._on_signal(): the stopped command's partial output removed, and what is kept said.
fn interrupted(cmd: &[String]) -> ! {
    if !cmd.is_empty() {
        cleanup_partial_output(cmd);
    }
    let signum = crate::signals::pending();
    let (kept, clause) = kept_clause();
    die_with(
        "interrupted",
        format!(
            "interrupted by {}: the running command was stopped and its partial output removed; {clause}",
            if signum == crate::signals::SIGINT {
                "SIGINT"
            } else {
                "SIGTERM"
            }
        ),
        DieOpts {
            code: Some(128 + signum),
            extra: kept
                .map(|k| ("output".to_string(), json!(k)))
                .into_iter()
                .collect(),
            ..Default::default()
        },
    )
}

/// runner.kept_output() and kept_clause(): the delivered file a stopped run leaves, and how its
/// message ends.
fn kept_clause() -> (Option<String>, String) {
    let (delivered, watched, written, temps) = {
        let s = st();
        let mut w: Vec<String> = s.written.iter().cloned().collect();
        w.sort();
        (
            s.delivered.clone(),
            s.watched.clone(),
            w,
            s.temp_dirs.clone(),
        )
    };
    let mut kept: Vec<(String, bool)> = delivered
        .into_iter()
        .filter(|(p, _)| Path::new(p).is_file())
        .collect();
    if let Some((p, before)) = watched {
        let now = crate::stagecache::owned_identity(&p);
        if now.is_some() && now != before && !kept.iter().any(|k| k.0 == p) {
            kept.push((p, false));
        }
    }
    if kept.is_empty() {
        let temps: Vec<String> = temps.iter().map(|d| format!("{}/", realpath(d))).collect();
        let left: Vec<String> = written
            .into_iter()
            .filter(|p| Path::new(p).is_file() && !temps.iter().any(|d| p.starts_with(d)))
            .collect();
        if left.is_empty() {
            return (None, "nothing was written".into());
        }
        let said = format!(
            "{} had already been written by this run before the stop and {} still on disk",
            left.join(", "),
            if left.len() == 1 { "is" } else { "are" }
        );
        return (None, said);
    }
    let names: Vec<&str> = kept.iter().map(|k| k.0.as_str()).collect();
    let said = format!(
        "{} had already been written by this run and {} kept, without the step that was stopped (pass --overwrite to make it again)",
        names.join(", "),
        if names.len() == 1 { "is" } else { "are" }
    );
    let main = kept.iter().rfind(|k| !k.1).or(kept.last());
    (main.map(|k| k.0.clone()), said)
}

fn is_ffmpeg(cmd: &[String]) -> bool {
    basename(&cmd[0]).starts_with("ffmpeg")
}

fn is_ffprobe(cmd: &[String]) -> bool {
    basename(&cmd[0]).starts_with("ffprobe")
}

/// The time limit of one command: a probe's 120 s (or --timeout when lower), ffmpeg's --timeout.
pub fn limit_for(cmd: &[String]) -> Option<f64> {
    let t = st().timeout;
    if !is_ffmpeg(cmd) {
        return if t > 0.0 {
            Some(t.min(PROBE_TIMEOUT))
        } else {
            None
        };
    }
    if t > 0.0 { Some(t) } else { None }
}

pub fn timed_out(cmd: &[String], seconds: f64) -> ! {
    cleanup_partial_output(cmd);
    let advice = if is_ffmpeg(cmd) || seconds < PROBE_TIMEOUT {
        "Raise --timeout (or FFMPEG_SKILL_TIMEOUT) if the job is genuinely that long, or check the input for a stall".to_string()
    } else {
        format!(
            "A probe is limited to {} s whatever --timeout says, so this is a stall, not a long job: check that the input is readable (a network share, a file still being written)",
            g(PROBE_TIMEOUT)
        )
    };
    let (output, kept) = kept_clause();
    die_with(
        "timeout",
        format!(
            "{} exceeded the {} s time limit and was killed; {kept}. {advice}",
            basename(&cmd[0]),
            g(seconds)
        ),
        DieOpts {
            code: Some(124),
            extra: output
                .map(|k| ("output".to_string(), json!(k)))
                .into_iter()
                .collect(),
            ..Default::default()
        },
    )
}

/// One attempt of a command, under its time limit (and with progress for ffmpeg under --progress).
fn execute(cmd: &[String]) -> Output {
    let limit = limit_for(cmd);
    let progress = st().progress && is_ffmpeg(cmd) && cmd.last().map(String::as_str) != Some("-");
    let full: Vec<String> = if progress {
        let mut f = vec![
            cmd[0].clone(),
            "-progress".into(),
            "pipe:1".into(),
            "-nostats".into(),
        ];
        f.extend_from_slice(&cmd[1..]);
        f
    } else {
        cmd.to_vec()
    };
    let Some(out) = capture_plain(&full, limit, progress) else {
        timed_out(cmd, limit.unwrap_or(0.0))
    };
    if is_ffmpeg(cmd) {
        let marker = out
            .stderr
            .lines()
            .find(|l| incomplete_input(l).is_some())
            .map(str::to_string);
        if let Some(m) = marker
            && !cmd
                .windows(2)
                .any(|w| w[0] == "-err_detect" && w[1] == "ignore_err")
        {
            cleanup_partial_output(cmd);
            let inputs = inputs_of(cmd).join(", ");
            let shown: String = m.chars().take(500).collect();
            fail(
                cmd,
                out.code,
                &format!("inputs: {inputs}\n{shown}"),
                incomplete_input(&m),
            );
        }
        if out.code != 0 {
            cleanup_partial_output(cmd);
        } else {
            remember_output(cmd);
        }
    }
    out
}

/// "File ended prematurely..." / "... partial file": the run read an incomplete input.
fn incomplete_input(line: &str) -> Option<String> {
    if let Some(i) = line.find("File ended prematurely") {
        let rest = &line[i..];
        let end = if rest["File ended prematurely".len()..].starts_with(" at pos.") {
            rest.find(['\r', '\n']).unwrap_or(rest.len())
        } else {
            "File ended prematurely".len()
        };
        return Some(rest[..end].to_string());
    }
    if let Some(i) = line.find(": partial file") {
        let head = &line[..i];
        // (stream \d+, offset|root atom offset) 0x[0-9a-fA-F]+
        if let Some(j) = head
            .rfind(" 0x")
            .or_else(|| head.rfind("offset 0x").map(|k| k + 6))
        {
            let hex = &head[j + 3..];
            let before = &head[..j];
            if !hex.is_empty()
                && hex.chars().all(|c| c.is_ascii_hexdigit())
                && (before.ends_with("root atom offset")
                    || (before.ends_with(" offset") && before.contains("stream ")))
            {
                let start = if before.ends_with("root atom offset") {
                    j - "root atom offset".len()
                } else {
                    before.rfind("stream ").unwrap()
                };
                return Some(line[start..i + ": partial file".len()].to_string());
            }
        }
    }
    None
}

/// The `-i` values of a command.
pub fn inputs_of(cmd: &[String]) -> Vec<String> {
    let mut v = vec![];
    for i in 0..cmd.len().saturating_sub(1) {
        if cmd[i] == "-i" {
            v.push(cmd[i + 1].clone());
        }
    }
    v
}

/// What follows the last input's path, before the output.
fn output_opts(cmd: &[String]) -> Vec<String> {
    let last = (0..cmd.len().saturating_sub(1))
        .filter(|i| cmd[*i] == "-i")
        .max()
        .map(|i| i as i64)
        .unwrap_or(-1);
    let from = (last + 2) as usize;
    if from >= cmd.len() {
        return vec![];
    }
    cmd[from..cmd.len() - 1].to_vec()
}

// ---- input guards ----------------------------------------------------------------------------

/// A value ffmpeg would open through a protocol (`http:`, `file:`, `x:` off Windows).
pub fn looks_like_url(v: &str) -> bool {
    if v.starts_with("subfile,") && v["subfile,".len()..].contains(':') {
        return true;
    }
    let b = v.as_bytes();
    if b.is_empty() || !b[0].is_ascii_alphabetic() {
        return false;
    }
    let mut i = 1;
    while i < b.len() && (b[i].is_ascii_alphanumeric() || b"+.-".contains(&b[i])) {
        i += 1;
    }
    i < b.len() && b[i] == b':' && !v.starts_with("pipe:")
}

fn url_scheme(v: &str) -> String {
    if v.starts_with("subfile,") && v["subfile,".len()..].contains(':') {
        return "subfile".into();
    }
    v.split(':').next().unwrap_or("").to_lowercase()
}

fn manifest_kind(path: &str) -> Option<&'static str> {
    let mut f = std::fs::File::open(path).ok()?;
    let mut buf = vec![];
    let mut chunk = vec![0u8; 65536];
    while buf.len() < 5_000_000 {
        let n = f.read(&mut chunk).ok()?;
        if n == 0 {
            break;
        }
        if let Some(nul) = chunk[..n].iter().position(|b| *b == 0) {
            buf.extend_from_slice(&chunk[..nul]);
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
    }
    buf.truncate(5_000_000);
    let low: Vec<u8> = buf.to_ascii_lowercase();
    let has = |hay: &[u8], needle: &[u8]| hay.windows(needle.len()).any(|w| w == needle);
    if has(&low, b"<mpd") && (has(&low, b"dash:profile") || has(&low, b"3gpp:pss:profile:dash1")) {
        return Some("DASH");
    }
    if has(&buf, b"<CompositionPlaylist") && has(&buf, b"ContentTitle>") {
        return Some("IMF");
    }
    None
}

fn refuse_playlist(value: &str) {
    let p = Path::new(value);
    if p.exists() && !p.is_file() && !p.is_dir() {
        refuse(
            "input",
            "media_path_not_a_file",
            format!(
                "{} is not a regular file (a pipe or a device); this skill takes media files only",
                repr(value)
            ),
            None,
            json!({"path": value}),
        );
    }
    let mut head: Vec<u8> = vec![];
    if p.is_file()
        && let Ok(mut f) = std::fs::File::open(p)
    {
        let mut b = [0u8; 16];
        let n = f.read(&mut b).unwrap_or(0);
        head = b[..n].to_vec();
        if head.starts_with(&[0xef, 0xbb, 0xbf]) {
            head.drain(..3);
        }
        while head.first().is_some_and(|c| b" \t\r\n".contains(c)) {
            head.remove(0);
        }
        // lstrip of the BOM bytes and blanks in any order
        while head
            .first()
            .is_some_and(|c| [0xef, 0xbb, 0xbf, b' ', b'\t', b'\r', b'\n'].contains(c))
        {
            head.remove(0);
        }
    }
    let low = value.to_lowercase();
    let kind = if [".m3u8", ".m3u", ".ffconcat", ".mpd"]
        .iter()
        .any(|s| low.ends_with(s))
        || head.starts_with(b"#EXTM3U")
        || head.starts_with(b"ffconcat")
    {
        Some("HLS, DASH or ffconcat")
    } else if p.is_file() {
        manifest_kind(value)
    } else {
        None
    };
    if let Some(k) = kind {
        refuse(
            "input",
            "media_path_is_playlist",
            format!(
                "{} is a playlist ({k}), which ffmpeg would follow to the files or URLs it names; this skill takes media files only. Pass the media file itself",
                repr(value)
            ),
            None,
            json!({"path": value}),
        );
    }
}

pub fn refuse_url_media(cmd: &[String]) {
    let ffprobe = is_ffprobe(cmd);
    if !is_ffmpeg(cmd) && !ffprobe {
        return;
    }
    let mut fmt: Option<&str> = None;
    let mut values: Vec<String> = vec![];
    for i in 1..cmd.len().saturating_sub(1) {
        let a = cmd[i].as_str();
        if a == "-f" {
            fmt = Some(cmd[i + 1].as_str());
        } else if a == "-i" {
            if fmt != Some("lavfi") {
                values.push(cmd[i + 1].clone());
            }
            if fmt.is_none() {
                refuse_playlist(&cmd[i + 1]);
            }
            fmt = None;
        }
    }
    let last = cmd.last().unwrap();
    if !last.starts_with('-') {
        values.push(last.clone());
        if ffprobe {
            refuse_playlist(last);
        }
    } else if ffprobe && last != "-" && Path::new(last).symlink_metadata().is_ok() {
        refuse_playlist(last);
        refuse_input_outside(last);
    }
    for v in &values {
        if looks_like_url(v) {
            let scheme = url_scheme(v);
            refuse(
                "input",
                "media_path_is_url",
                format!(
                    "{} would be opened by ffmpeg as a URL ({scheme}:), not as a local file; this skill reads and writes local files only. Pass a plain path (a local name containing a colon works as ./name)",
                    repr(v)
                ),
                None,
                json!({"path": v, "scheme": scheme}),
            );
        }
    }
    for (i, v) in values.iter().enumerate() {
        let last_one = i + 1 == values.len() && v == last;
        if last_one && ffprobe && cmd[1..cmd.len() - 1].iter().any(|a| a == "-i") {
            continue; // an option's value after an ffprobe -i
        }
        if last_one && !ffprobe {
            refuse_output_outside(v);
        } else {
            refuse_input_outside(v);
        }
    }
}

/// A relative name starting with a dash, written ./name so a command reads it as a file.
pub fn file_arg(p: &str) -> String {
    if p.starts_with('-') && p != "-" {
        format!("./{p}")
    } else {
        p.to_string()
    }
}

const IMAGE2_EXT: [&str; 10] = [
    ".png", ".jpg", ".jpeg", ".webp", ".bmp", ".tif", ".tiff", ".gif", ".avif", ".heic",
];

/// -f wav for a RIFF/WAVE file, -f image2 -pattern_type none for a still with a % in its name.
pub fn input_format_args(path: &str) -> Vec<String> {
    if !looks_like_url(path)
        && Path::new(path).is_file()
        && let Ok(mut f) = std::fs::File::open(path)
    {
        let mut b = [0u8; 12];
        let n = f.read(&mut b).unwrap_or(0);
        if n >= 12 && &b[..4] == b"RIFF" && &b[8..12] == b"WAVE" {
            return vec!["-f".into(), "wav".into()];
        }
    }
    if path.contains('%') && IMAGE2_EXT.contains(&ext_of(path).to_lowercase().as_str()) {
        return ["-f", "image2", "-pattern_type", "none"]
            .map(String::from)
            .to_vec();
    }
    vec![]
}

fn guard_input_formats(cmd: Vec<String>) -> Vec<String> {
    if is_ffprobe(&cmd) && !cmd[1..cmd.len().saturating_sub(1)].contains(&"-i".to_string()) {
        let head = &cmd[..cmd.len() - 1];
        if !head.contains(&"-pattern_type".to_string()) && !head.contains(&"-f".to_string()) {
            let mut out = head.to_vec();
            out.extend(input_format_args(cmd.last().unwrap()));
            out.push(cmd.last().unwrap().clone());
            return out;
        }
        return cmd;
    }
    if !is_ffmpeg(&cmd) && !is_ffprobe(&cmd) {
        return cmd;
    }
    let mut out: Vec<String> = vec![];
    let mut since = 0;
    let mut i = 0;
    while i < cmd.len() {
        if cmd[i] == "-i" && i + 1 < cmd.len() {
            let opts = &out[since..];
            if !opts.contains(&"-pattern_type".to_string()) && !opts.contains(&"-f".to_string()) {
                out.extend(input_format_args(&cmd[i + 1]));
            }
            out.push(cmd[i].clone());
            out.push(cmd[i + 1].clone());
            since = out.len();
            i += 2;
            continue;
        }
        out.push(cmd[i].clone());
        i += 1;
    }
    out
}

fn guard_input_protocols(cmd: Vec<String>) -> Vec<String> {
    if !is_ffmpeg(&cmd) && !is_ffprobe(&cmd) {
        return cmd;
    }
    let n = cmd.len();
    let at: HashSet<usize> = if is_ffprobe(&cmd) && !cmd[1..n - 1].contains(&"-i".to_string()) {
        if n > 1 && !cmd[n - 1].starts_with('-') {
            [n - 1].into()
        } else {
            HashSet::new()
        }
    } else {
        (1..n - 1).filter(|i| cmd[*i] == "-i").collect()
    };
    let mut lead = 1;
    while lead < n - 1
        && (["-hide_banner", "-nostdin", "-y", "-n"].contains(&cmd[lead].as_str())
            || (["-v", "-loglevel"].contains(&cmd[lead].as_str()) && !at.contains(&(lead + 1))))
    {
        lead += if ["-v", "-loglevel"].contains(&cmd[lead].as_str()) {
            2
        } else {
            1
        };
    }
    let mut out: Vec<String> = cmd[..lead].to_vec();
    let mut since = lead;
    for (i, a) in cmd.iter().enumerate().skip(lead) {
        if at.contains(&i) {
            let opts = out[since..].to_vec();
            if let Some(k) = opts[..opts.len().saturating_sub(1)]
                .iter()
                .position(|x| x == "-protocol_whitelist")
            {
                out[since + k + 1] = "file".into();
            } else {
                out.splice(
                    since..since,
                    ["-protocol_whitelist".to_string(), "file".to_string()],
                );
            }
        }
        out.push(a.clone());
        if (i >= 1 && at.contains(&(i - 1))) || (at.contains(&i) && a != "-i") {
            since = out.len();
        }
    }
    out
}

pub fn guard_input_names(cmd: Vec<String>) -> Vec<String> {
    let mut cmd = cmd;
    if is_ffprobe(&cmd) {
        let last = cmd.len() - 1;
        if cmd.len() > 1
            && cmd[last].starts_with('-')
            && cmd[last] != "-"
            && Path::new(&cmd[last]).symlink_metadata().is_ok()
        {
            cmd[last] = file_arg(&cmd[last]);
        }
    } else if is_ffmpeg(&cmd) {
        for i in 1..cmd.len() - 1 {
            if cmd[i] == "-i" {
                cmd[i + 1] = file_arg(&cmd[i + 1]);
            }
        }
    }
    guard_input_protocols(guard_input_formats(cmd))
}

/// A probe or analysis command (not ffmpeg's write): guarded and run, never recorded or echoed.
pub fn run_quiet(cmd: Vec<String>) -> Output {
    refuse_url_media(&cmd);
    let cmd = guard_input_names(cmd);
    execute(&cmd)
}

/// runner._ffprobe: a short question to ffprobe, stderr dropped, the probe limit; None when it
/// could not run or did not answer in time.
pub fn ffprobe_quiet(args: &[&str]) -> Option<Output> {
    let exe = which("ffprobe")?;
    let mut cmd = vec![exe];
    cmd.extend(args.iter().map(|s| s.to_string()));
    let cmd = guard_input_protocols(cmd);
    capture_plain(&cmd, Some(probe_limit()), false)
}

// ---- the build's lists -------------------------------------------------------------------------

fn read_ff_list(flag: &str) -> HashSet<String> {
    let tool = if st().dry_run { "ffprobe" } else { "ffmpeg" };
    let Some(exe) = which(tool) else {
        return HashSet::new();
    };
    let Some(out) = capture_plain(
        &[exe, "-hide_banner".into(), flag.into()],
        Some(probe_limit()),
        false,
    ) else {
        return HashSet::new();
    };
    let mut names = HashSet::new();
    for line in out.stdout.lines() {
        if flag == "-encoders" || flag == "-decoders" {
            // ^\s*[VAS][.\w]{5}\s+(\S+)
            let t = line.trim_start();
            let b = t.as_bytes();
            if b.len() > 7
                && b"VAS".contains(&b[0])
                && b[1..6]
                    .iter()
                    .all(|c| *c == b'.' || c.is_ascii_alphanumeric() || *c == b'_')
                && (b[6] == b' ' || b[6] == b'\t')
                && let Some(name) = t[6..].split_whitespace().next()
            {
                names.insert(name.to_string());
            }
        } else {
            // ^\s*(?:[A-Z.|]{1,6}\s+)?([A-Za-z0-9_]+)\s+\S*->\S*
            let words: Vec<&str> = line.split_whitespace().collect();
            let ok_name =
                |w: &str| !w.is_empty() && w.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
            let io = |w: &str| w.contains("->");
            if words.len() >= 3
                && words[0].len() <= 6
                && words[0]
                    .chars()
                    .all(|c| c.is_ascii_uppercase() || c == '.' || c == '|')
                && ok_name(words[1])
                && io(words[2])
            {
                names.insert(words[1].to_string());
            } else if words.len() >= 2 && ok_name(words[0]) && io(words[1]) {
                names.insert(words[0].to_string());
            }
        }
    }
    names
}

pub fn ffmpeg_encoders() -> HashSet<String> {
    if let Some(e) = st().encoders.clone() {
        return e;
    }
    let e = read_ff_list("-encoders");
    st().encoders = Some(e.clone());
    e
}

/// alpha.ffmpeg_decoders(): the build's decoders, read each time (empty when unread).
pub fn ffmpeg_decoders() -> HashSet<String> {
    read_ff_list("-decoders")
}

pub fn ffmpeg_filters() -> HashSet<String> {
    if let Some(e) = st().filters.clone() {
        return e;
    }
    let e = read_ff_list("-filters");
    st().filters = Some(e.clone());
    e
}

const COMMON_OUTPUT_EXT: [&str; 40] = [
    ".mp4", ".mov", ".mkv", ".mka", ".webm", ".m4v", ".m4a", ".avi", ".ts", ".mts", ".m2ts",
    ".mxf", ".3gp", ".wmv", ".wma", ".gif", ".png", ".jpg", ".jpeg", ".webp", ".bmp", ".tif",
    ".tiff", ".wav", ".flac", ".mp3", ".aac", ".ogg", ".opus", ".aif", ".aiff", ".caf", ".srt",
    ".ass", ".vtt", ".nut", ".mpg", ".mpeg", ".flv", ".y4m",
];

fn muxer_extensions() -> Option<HashSet<String>> {
    if let Some(m) = st().muxer_exts.clone() {
        return m;
    }
    let found = (|| {
        let exe = which("ffmpeg")?;
        let listing = capture_plain(
            &[exe.clone(), "-hide_banner".into(), "-muxers".into()],
            Some(probe_limit()),
            false,
        )?;
        if listing.code != 0 {
            return None;
        }
        let body = listing
            .stdout
            .split_once("--")
            .map(|x| x.1)
            .unwrap_or(&listing.stdout)
            .to_string();
        let mut names = vec![];
        for line in body.lines() {
            // ^\s*D?E[d ]?\s+(\S+)
            let t = line.trim_start();
            let t2 = t.strip_prefix('D').unwrap_or(t);
            let Some(rest) = t2.strip_prefix('E') else {
                continue;
            };
            let rest = rest.strip_prefix('d').unwrap_or(rest);
            if !rest.starts_with([' ', '\t']) {
                continue;
            }
            if let Some(n) = rest.split_whitespace().next() {
                names.push(n.to_string());
            }
        }
        if names.is_empty() {
            return None;
        }
        let mut exts = HashSet::new();
        for name in names {
            let first = name.split(',').next().unwrap_or(&name).to_string();
            let shown = capture_plain(
                &[
                    exe.clone(),
                    "-hide_banner".into(),
                    "-h".into(),
                    format!("muxer={first}"),
                ],
                Some(probe_limit()),
                false,
            )?;
            if shown.code != 0 || !shown.stdout.contains("Muxer ") {
                return None;
            }
            for line in shown.stdout.lines() {
                if let Some(rest) = line.trim_start().strip_prefix("Common extensions:") {
                    let rest = rest.trim().trim_end_matches('.');
                    for e in rest.split(',') {
                        let e = e.trim().to_lowercase();
                        if !e.is_empty() {
                            exts.insert(format!(".{e}"));
                        }
                    }
                }
            }
        }
        if exts.is_empty() { None } else { Some(exts) }
    })();
    st().muxer_exts = Some(found.clone());
    found
}

// ---- output checks -----------------------------------------------------------------------------

/// Two paths name one file: the same resolved path, or the same device and inode.
pub fn same_file(a: &str, b: &str) -> bool {
    if realpath(a) == realpath(b) {
        return true;
    }
    use std::os::unix::fs::MetadataExt;
    match (std::fs::metadata(a), std::fs::metadata(b)) {
        (Ok(x), Ok(y)) => x.dev() == y.dev() && x.ino() == y.ino(),
        _ => false,
    }
}

fn check_no_overwrite_input(cmd: &[String]) {
    let output = cmd.last().unwrap();
    if output.starts_with('-') || output.starts_with("pipe:") {
        return;
    }
    let real = realpath(output);
    for inp in inputs_of(cmd) {
        if same_file(&inp, output) {
            refuse(
                "input",
                "output_is_input",
                format!(
                    "refusing to run: output {} is the same file as input {} (would overwrite it while ffmpeg is still reading it) -- choose a different --output/-o path",
                    repr(output),
                    repr(&inp)
                ),
                None,
                json!({"output": output, "input": inp, "resolved": real}),
            );
        }
    }
}

pub fn check_output_path(cmd: &[String]) {
    let output = cmd.last().unwrap();
    if output == "-" || output.starts_with("pipe:") {
        return;
    }
    if output.starts_with('-') {
        refuse(
            "input",
            "output_looks_like_option",
            format!(
                "output {} starts with '-', which ffmpeg would read as an option; pass ./{output} for a file of that name",
                repr(output)
            ),
            None,
            json!({"output": output}),
        );
    }
    if looks_like_url(output) {
        refuse(
            "input",
            "media_path_is_url",
            format!(
                "output {} would be opened by ffmpeg as a URL, not as a local file; pass a plain path (a local name containing a colon works as ./name)",
                repr(output)
            ),
            None,
            json!({"path": output, "scheme": output.split(':').next().unwrap_or("").to_lowercase()}),
        );
    }
    refuse_output_outside(output);
    let low = output.to_lowercase();
    let playlist = low.ends_with(".m3u8") || low.ends_with(".m3u") || low.ends_with(".mpd");
    let numbered = {
        // %0?\d*d[^/\\]*\.(png|jpe?g|...)$
        let exts = [
            "png", "jpg", "jpeg", "bmp", "tif", "tiff", "webp", "dpx", "exr", "tga", "ppm", "pgm",
            "jp2",
        ];
        let e = ext_of(&low);
        let tail_ok = exts.iter().any(|x| e == format!(".{x}"));
        tail_ok
            && low.match_indices('%').any(|(i, _)| {
                let rest = &low[i + 1..];
                let rest = rest.strip_prefix('0').unwrap_or(rest);
                let rest = rest.trim_start_matches(|c: char| c.is_ascii_digit());
                rest.starts_with('d') && !rest[1..].contains(['/', '\\'])
            })
    };
    let staged_dir = numbered && st().written.contains(&realpath(&dirname(&abspath(output))));
    if (playlist || numbered) && !staged_dir && !cmd.contains(&"-update".to_string()) {
        refuse(
            "input",
            "output_extension_unsupported",
            format!(
                "output {} would make ffmpeg write files it names itself (segments, numbered frames), over any that exist; this skill writes one file per -o",
                repr(output)
            ),
            None,
            json!({"output": output}),
        );
    }
    if Path::new(output).is_dir() {
        let joined = if output.ends_with('/') {
            format!("{output}result.mp4")
        } else {
            format!("{output}/result.mp4")
        };
        refuse(
            "input",
            "output_is_directory",
            format!(
                "output {} is a directory; pass a file path (e.g. {})",
                repr(output),
                repr(&joined)
            ),
            None,
            json!({"output": output}),
        );
    }
    let parent = dirname(&abspath(output));
    if !Path::new(&parent).is_dir() {
        refuse(
            "input",
            "output_dir_missing",
            format!(
                "output directory {} does not exist; create it first (this tool never creates directories)",
                repr(&parent)
            ),
            None,
            json!({"output": output, "directory": parent}),
        );
    }
    let c = std::ffi::CString::new(parent.clone()).unwrap_or_default();
    if unsafe { access(c.as_ptr(), 2) } != 0 {
        refuse(
            "input",
            "output_dir_not_writable",
            format!("output directory {} is not writable", repr(&parent)),
            None,
            json!({"output": output, "directory": parent}),
        );
    }
}

unsafe extern "C" {
    fn access(path: *const std::os::raw::c_char, mode: i32) -> i32;
}

/// The readable check for an input (os.access R_OK).
pub fn readable(p: &str) -> bool {
    let c = std::ffi::CString::new(p).unwrap_or_default();
    unsafe { access(c.as_ptr(), 4) == 0 }
}

/// The audio extensions ffmpeg-skill reads (probe.AUDIO_MEDIA_EXT).
pub const AUDIO_MEDIA_EXT: [&str; 12] = [
    ".wav", ".flac", ".mp3", ".m4a", ".aac", ".ogg", ".opus", ".aif", ".aiff", ".caf", ".mka",
    ".wma",
];
/// The audio extensions it writes, with their codec (decision.AUDIO_CODECS), in order.
pub const AUDIO_CODECS: [&str; 12] = [
    ".wav", ".flac", ".mp3", ".m4a", ".aac", ".ogg", ".opus", ".aif", ".aiff", ".caf", ".mka", "",
];

fn audio_codecs_list() -> Vec<&'static str> {
    AUDIO_CODECS
        .iter()
        .copied()
        .filter(|x| !x.is_empty())
        .collect()
}

fn check_output_extension(cmd: &[String]) {
    let output = cmd.last().unwrap();
    if output == "-" || output.starts_with("pipe:") {
        return;
    }
    let forced = output_opts(cmd).contains(&"-f".to_string());
    let ext = ext_of(output);
    if ext.len() > 1 {
        let low = ext.to_lowercase();
        // a WMA stream copy is the one command let through; these tools encode
        refuse_unwritten_output(output);
        if !forced && !COMMON_OUTPUT_EXT.contains(&low.as_str()) {
            let known = muxer_extensions();
            if let Some(k) = known
                && !k.contains(&low)
            {
                refuse(
                    "input",
                    "output_extension_unknown",
                    format!(
                        "output {}: this ffmpeg build has no muxer for the extension {low}, so it cannot tell which container to write",
                        repr(output)
                    ),
                    Some(format!(
                        "name -o with an extension the tool writes: .mp4, .mov or .mkv for video; for a tool that writes sound, {}; for one that writes a picture, .png or .jpg",
                        audio_codecs_list().join(", ")
                    )),
                    json!({"output": output, "extension": low}),
                );
            }
        }
        return;
    }
    if forced {
        return;
    }
    refuse(
        "input",
        "output_extension_missing",
        format!(
            "output {} has no file extension, so ffmpeg cannot tell which container to write; name it with one (for example {})",
            repr(output),
            repr(&format!("{output}.mp4"))
        ),
        None,
        json!({"output": output}),
    );
}

/// False only when every input is a file that was read and holds no `kind` stream.
fn an_input_has(cmd: &[String], kind: &str) -> bool {
    if cmd
        .iter()
        .any(|t| ["-filter_complex", "-lavfi", "-filter_complex_script"].contains(&t.as_str()))
    {
        return true;
    }
    let paths = inputs_of(cmd);
    if paths.is_empty() {
        return true;
    }
    for i in 0..cmd.len() - 1 {
        if cmd[i] == "-f" && (cmd[i + 1] == "lavfi" || cmd[i + 1] == "concat") {
            return true;
        }
    }
    for path in paths {
        if !Path::new(&path).is_file() {
            return true;
        }
        let mut args: Vec<String> = [
            "-v",
            "error",
            "-select_streams",
            kind,
            "-show_entries",
            "stream=index",
            "-of",
            "csv=p=0",
        ]
        .map(String::from)
        .to_vec();
        args.extend(input_format_args(&path));
        args.push(file_arg(&path));
        let exe = which("ffprobe").unwrap_or_else(|| "ffprobe".into());
        let mut full = vec![exe];
        full.extend(args);
        let full = guard_input_protocols(full);
        let limit = probe_limit();
        let Some(out) = capture_plain(&full, Some(limit), false) else {
            die_with(
                "timeout",
                format!(
                    "ffprobe did not finish reading {path} within {} s and was killed; nothing was written",
                    g(limit)
                ),
                DieOpts {
                    code: Some(124),
                    extra: vec![("output".into(), json!(cmd.last().unwrap()))],
                    ..Default::default()
                },
            )
        };
        if out.code != 0 || !out.stdout.trim().is_empty() {
            return true;
        }
    }
    false
}

/// (video encoders it holds, sound encoders it holds, what to say, the way out) by extension.
/// (video encoders it holds, sound encoders it holds, what to say, the way out)
type ContainerRule = (
    fn(&str) -> bool,
    fn(&str) -> bool,
    &'static str,
    &'static str,
);

fn container_rule(ext: &str) -> Option<ContainerRule> {
    const NO_PTS_HINT: &str = "name a .mp4, .mov or .mkv output";
    fn webm_v(e: &str) -> bool {
        matches!(
            e,
            "libvpx"
                | "libvpx-vp9"
                | "vp8"
                | "vp9"
                | "libaom-av1"
                | "libsvtav1"
                | "librav1e"
                | "av1"
        ) || ["vp8_", "vp9_", "av1_"].iter().any(|p| {
            e.strip_prefix(p).is_some_and(|r| {
                !r.is_empty() && r.chars().all(|c| c.is_alphanumeric() || c == '_')
            })
        })
    }
    fn webm_a(e: &str) -> bool {
        matches!(e, "libopus" | "opus" | "libvorbis" | "vorbis")
    }
    fn mxf_v(e: &str) -> bool {
        matches!(e, "mpeg2video" | "dnxhd")
    }
    fn mxf_a(e: &str) -> bool {
        e.strip_prefix("pcm_")
            .is_some_and(|r| !r.is_empty() && r.chars().all(|c| c.is_alphanumeric() || c == '_'))
    }
    fn any(_: &str) -> bool {
        true
    }
    fn gpu_or_x26x(e: &str) -> bool {
        matches!(e, "libx264" | "libx265")
            || ["h264_", "hevc_"].iter().any(|p| {
                e.strip_prefix(p).is_some_and(|r| {
                    !r.is_empty() && r.chars().all(|c| c.is_alphanumeric() || c == '_')
                })
            })
    }
    fn avi_v(e: &str) -> bool {
        !gpu_or_x26x(e)
    }
    fn wmv_v(e: &str) -> bool {
        !(gpu_or_x26x(e)
            || e.strip_prefix("prores")
                .is_some_and(|r| r.chars().all(|c| c.is_alphanumeric() || c == '_')))
    }
    fn mpg_a(e: &str) -> bool {
        matches!(
            e,
            "mp2" | "libtwolame" | "libmp3lame" | "mp3" | "ac3" | "dca" | "pcm_dvd" | "pcm_s16be"
        )
    }
    let _ = NO_PTS_HINT;
    Some(match ext {
        ".webm" => (
            webm_v,
            webm_a,
            "WebM, which holds only VP8/VP9/AV1 video and Opus/Vorbis sound",
            "name a .mp4, .mov or .mkv output (Matroska holds what WebM refuses); a transparent VP9 WebM is --keep-alpha --alpha-codec vp9 or export.py --preset vp9-alpha",
        ),
        ".mxf" => (
            mxf_v,
            mxf_a,
            "MXF, which holds MPEG-2/DNxHD video and PCM sound (the tools' B-frame H.264 is stored without its reorder, so a read-back loses a frame)",
            "name a .mov (--codec prores) or .mkv output; cut.py without --accurate keeps an MXF's own streams",
        ),
        ".avi" => (
            avi_v,
            any,
            "AVI, which stores no presentation time for B-frame H.264/HEVC, so a reader that seeks (ffmpeg -ss 0 included) can decode no picture from it",
            "name a .mp4, .mov or .mkv output",
        ),
        ".wmv" | ".asf" => (
            wmv_v,
            any,
            "ASF, which stores no presentation time for B-frame H.264/HEVC, so a reader that seeks (ffmpeg -ss 0 included) can decode no picture from it",
            "name a .mp4, .mov or .mkv output",
        ),
        ".mpg" | ".mpeg" => (
            any,
            mpg_a,
            "MPEG-PS, which holds MP1/MP2/MP3, AC-3, DTS and DVD PCM sound",
            "name a .mp4, .mov, .mkv or .ts output",
        ),
        ".flv" => (
            avi_v,
            any,
            "FLV, where a seek to the start of B-frame H.264/HEVC fails, so a reader that seeks (ffmpeg -ss 0 included) decodes no picture from it",
            "name a .mp4, .mov or .mkv output",
        ),
        _ => return None,
    })
}

/// -c / -c:v / -codec:a:0 / -vcodec: (stream kind or "" for all)
fn codec_option(tok: &str) -> Option<String> {
    if tok == "-vcodec" {
        return Some("v".into());
    }
    if tok == "-acodec" {
        return Some("a".into());
    }
    let rest = tok
        .strip_prefix("-c")
        .or_else(|| tok.strip_prefix("-codec"))?;
    if rest.is_empty() {
        return Some(String::new());
    }
    let rest = rest.strip_prefix(':')?;
    let (kind, tail) = rest.split_at(1.min(rest.len()));
    if !(kind == "v" || kind == "a") {
        return None;
    }
    if tail.is_empty() {
        return Some(kind.into());
    }
    let digits = tail.strip_prefix(':')?;
    if !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()) {
        Some(kind.into())
    } else {
        None
    }
}

/// runner._copies_reordered_video(cmd): an input from another container than the output's has
/// B-frame video (ffprobe's has_b_frames).
fn copies_reordered_video(cmd: &[String]) -> bool {
    let out_rule = container_rule(&ext_of(cmd.last().unwrap()).to_lowercase()).map(|r| r.2);
    for path in inputs_of(cmd) {
        if !Path::new(&path).is_file() {
            continue;
        }
        if container_rule(&ext_of(&path).to_lowercase()).map(|r| r.2) == out_rule {
            continue;
        }
        let Some(exe) = which("ffprobe") else {
            continue;
        };
        let q = guard_input_protocols(vec![
            exe,
            "-v".into(),
            "error".into(),
            "-select_streams".into(),
            "V:0".into(),
            "-show_entries".into(),
            "stream=has_b_frames".into(),
            "-of".into(),
            "csv=p=0".into(),
            file_arg(&path),
        ]);
        if let Some(out) = capture_plain(&q, Some(probe_limit()), false) {
            let t = out.stdout.trim();
            if !t.is_empty() && t != "0" {
                return true;
            }
        }
    }
    false
}

fn check_container_codecs(cmd: &[String]) {
    let output = cmd.last().unwrap();
    let ext = ext_of(output).to_lowercase();
    let Some((vrule, arule, said, hint)) = container_rule(&ext) else {
        return;
    };
    let mut refused: Vec<(String, String)> = vec![];
    for i in 0..cmd.len().saturating_sub(2) {
        let Some(stream) = codec_option(&cmd[i]) else {
            continue;
        };
        let value = &cmd[i + 1];
        if value != "copy" && !stream.is_empty() {
            let ok = if stream == "v" {
                vrule(value)
            } else {
                arule(value)
            };
            if !ok {
                refused.push((stream.clone(), value.clone()));
            }
        } else if value == "copy"
            && stream != "a"
            && hint == "name a .mp4, .mov or .mkv output"
            && copies_reordered_video(cmd)
        {
            refused.push(("v".into(), "a copy of B-frame video".into()));
        }
    }
    let mut seen: Vec<(String, String)> = vec![];
    for r in refused {
        if !seen.contains(&r) {
            seen.push(r);
        }
    }
    let values: Vec<String> = seen
        .into_iter()
        .filter(|(s, _)| an_input_has(cmd, s))
        .map(|(_, v)| v)
        .collect();
    if !values.is_empty() {
        let container = output.rsplit('.').next().unwrap_or("").to_lowercase();
        refuse(
            "input",
            "output_container_codecs",
            format!(
                "output {} is {said}; this tool writes {} for it",
                repr(output),
                values.join(" and ")
            ),
            Some(hint.into()),
            json!({"output": output, "container": container, "encoders": values}),
        );
    }
}

fn check_picture_into_audio_extension(cmd: &[String]) {
    let output = cmd.last().unwrap();
    let ext = ext_of(output).to_lowercase();
    if !AUDIO_MEDIA_EXT.contains(&ext.as_str()) {
        return;
    }
    if output_opts(cmd).contains(&"-vn".to_string()) {
        return;
    }
    let mut encoders: Vec<String> = vec![];
    for i in 0..cmd.len().saturating_sub(2) {
        if codec_option(&cmd[i]).as_deref() == Some("v") && cmd[i + 1] != "copy" {
            encoders.push(cmd[i + 1].clone());
        }
    }
    if encoders.is_empty() || !an_input_has(cmd, "v") {
        return;
    }
    let mut uniq: Vec<String> = vec![];
    for e in &encoders {
        if !uniq.contains(e) {
            uniq.push(e.clone());
        }
    }
    refuse(
        "input",
        "output_extension_audio_only",
        format!(
            "output {}: {ext} holds sound only, and this run writes a picture ({})",
            repr(output),
            encoders[0]
        ),
        Some("name a video file (.mp4, .mov, .mkv); for the sound alone, cut.py or audio.py with an audio extension extracts it".into()),
        json!({"output": output, "extension": ext, "encoders": uniq}),
    );
}

/// The filter names of one graph, in order, once each (runner.graph_filter_names).
pub fn graph_filter_names(graph: &str) -> Vec<String> {
    let mut parts: Vec<String> = vec![];
    let mut cur = String::new();
    let mut quoted = false;
    let chars: Vec<char> = graph.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let ch = chars[i];
        if ch == '\\' && i + 1 < chars.len() {
            cur.push(ch);
            cur.push(chars[i + 1]);
            i += 2;
            continue;
        }
        if ch == '\'' {
            quoted = !quoted;
        } else if (ch == ',' || ch == ';') && !quoted {
            parts.push(std::mem::take(&mut cur));
            i += 1;
            continue;
        }
        cur.push(ch);
        i += 1;
    }
    parts.push(cur);
    let mut names: Vec<String> = vec![];
    for part in parts {
        let mut p = part.trim().to_string();
        while p.starts_with('[') {
            match p.find(']') {
                Some(end) => p = p[end + 1..].trim_start().to_string(),
                None => break,
            }
        }
        let m: String = p
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();
        if m.is_empty() {
            continue;
        }
        if m.len() < p.len() && !"=@[ \t".contains(p[m.len()..].chars().next().unwrap()) {
            continue;
        }
        if m != "sws_flags" && !names.contains(&m) {
            names.push(m);
        }
    }
    names
}

pub fn gpu_family(enc: &str) -> bool {
    enc.ends_with("_videotoolbox") || enc.ends_with("_nvenc")
}

fn check_build_components(cmd: &[String]) {
    let last_input = (0..cmd.len() - 1)
        .filter(|i| cmd[*i] == "-i")
        .max()
        .map(|i| i as i64)
        .unwrap_or(-1);
    let mut encoders: Vec<String> = vec![];
    let mut streams: Vec<(String, HashSet<String>)> = vec![];
    let mut filters: Vec<String> = vec![];
    let opts: HashSet<String> = output_opts(cmd).into_iter().collect();
    for i in 1..cmd.len() - 1 {
        let (tok, value) = (&cmd[i], &cmd[i + 1]);
        if [
            "-vf",
            "-af",
            "-filter:v",
            "-filter:a",
            "-filter_complex",
            "-lavfi",
        ]
        .contains(&tok.as_str())
        {
            for n in graph_filter_names(value) {
                if !filters.contains(&n) {
                    filters.push(n);
                }
            }
            continue;
        }
        // ^-(?:c|codec):([vas])(?::\d+)?$|^-([vas])codec$
        let kind = if let Some(k) = tok.strip_suffix("codec").and_then(|t| t.strip_prefix('-')) {
            (k.len() == 1 && "vas".contains(k)).then(|| k.to_string())
        } else {
            tok.strip_prefix("-c:")
                .or_else(|| tok.strip_prefix("-codec:"))
                .and_then(|r| {
                    let (k, tail) = r.split_at(1.min(r.len()));
                    let tail_ok = tail.is_empty()
                        || tail.strip_prefix(':').is_some_and(|d| {
                            !d.is_empty() && d.chars().all(|c| c.is_ascii_digit())
                        });
                    ("vas".contains(k) && !k.is_empty() && tail_ok).then(|| k.to_string())
                })
        };
        if (i as i64) > last_input
            && let Some(k) = kind
            && value != "copy"
            && !gpu_family(value)
        {
            if !encoders.contains(value) {
                encoders.push(value.clone());
            }
            match streams.iter_mut().find(|(n, _)| n == value) {
                Some((_, s)) => {
                    s.insert(k);
                }
                None => streams.push((value.clone(), [k].into())),
            }
        }
    }
    let no_stream = |k: &str| match k {
        "v" => "-vn",
        "a" => "-an",
        _ => "-sn",
    };
    for (what, wanted, reason) in [
        ("encoder", &encoders, "encoder_missing"),
        ("filter", &filters, "filter_missing"),
    ] {
        if wanted.is_empty() {
            continue;
        }
        let have = if what == "encoder" {
            ffmpeg_encoders()
        } else {
            ffmpeg_filters()
        };
        if have.is_empty() {
            continue;
        }
        let mut missing: Vec<String> = wanted
            .iter()
            .filter(|n| !have.contains(*n))
            .cloned()
            .collect();
        if what == "encoder" {
            missing.retain(|name| {
                streams
                    .iter()
                    .find(|(n, _)| n == name)
                    .map(|(_, ks)| {
                        ks.iter()
                            .any(|k| !opts.contains(no_stream(k)) && an_input_has(cmd, k))
                    })
                    .unwrap_or(false)
            });
        }
        if let Some(name) = missing.first() {
            let base = format!(
                "this ffmpeg build has no {name} filter: `python3 scripts/_contract.py doctor` lists what it has and how to get a fuller build"
            );
            let hint = if what == "filter" {
                base
            } else {
                base.replacen(
                    &format!("no {name} filter"),
                    &format!("no {name} encoder"),
                    1,
                )
            };
            let also = if missing.len() > 1 {
                format!(" (also missing: {})", missing[1..].join(", "))
            } else {
                String::new()
            };
            die_with(
                "ffmpeg",
                format!(
                    "this ffmpeg build has no {name} {what}, which the command this run builds needs{also}"
                ),
                DieOpts {
                    hint: Some(hint),
                    reason: Some(reason.into()),
                    details: Some(json!({"name": name})),
                    ..Default::default()
                },
            );
        }
    }
}

fn mtime_ns(m: &std::fs::Metadata) -> i128 {
    use std::os::unix::fs::MetadataExt;
    m.mtime() as i128 * 1_000_000_000 + m.mtime_nsec() as i128
}

/// {size, mtime_ns} of a regular file (emit.file_identity).
pub fn file_identity(p: &str) -> Option<Value> {
    let m = std::fs::metadata(p).ok()?;
    if !m.is_file() {
        return None;
    }
    Some(json!({"size": m.len(), "mtime_ns": mtime_ns(&m) as i64}))
}

pub fn check_existing_output(cmd: &[String]) {
    let output = cmd.last().unwrap();
    if output == "-" || output.starts_with("pipe:") || output.starts_with('-') {
        return;
    }
    refuse_existing_outputs(std::slice::from_ref(output));
}

/// refuse_existing_outputs(paths): every file a run writes, each inside the allowed directories,
/// and refused together when one is there already and --overwrite was not given.
pub fn refuse_existing_outputs(paths: &[String]) {
    let (mut existing, mut facts): (Vec<String>, Vec<Value>) = (vec![], vec![]);
    for output in paths.iter().filter(|p| !p.is_empty()) {
        refuse_output_outside(output);
        let real = realpath(output);
        let m = std::fs::metadata(output).ok().filter(|m| m.is_file());
        record_checked(output, m.is_some());
        let Some(m) = m else { continue };
        if st().written.contains(&real) {
            continue;
        }
        let (size, mt) = (m.len(), mtime_ns(&m));
        st().preexisting.insert(real.clone(), (size, mt));
        if !existing.contains(output) {
            existing.push(output.clone());
            facts.push(
                json!({"path": output, "resolved": real, "size": size, "mtime_ns": mt as i64}),
            );
        }
    }
    let overwrite = st().overwrite;
    if !overwrite {
        // a file the batch running this step delivered, unchanged since, is the run's own
        let keep: Vec<bool> = existing.iter().map(|p| !owned_replaceable(p)).collect();
        let (mut a, mut b) = (keep.iter(), keep.iter());
        existing.retain(|_| *a.next().unwrap());
        facts.retain(|_| *b.next().unwrap());
    }
    if existing.is_empty() || overwrite {
        report_owned_targets(paths);
        return;
    }
    let names: Vec<String> = existing.iter().map(|p| repr(p)).collect();
    let msg = if names.len() == 1 {
        format!(
            "refusing to overwrite existing output {}: pass --overwrite to replace it, or choose another -o path",
            names[0]
        )
    } else {
        format!(
            "refusing to overwrite existing outputs {}: pass --overwrite to replace them, or choose another -o path",
            names.join(", ")
        )
    };
    refuse(
        "input",
        "output_exists",
        msg,
        Some("pass --overwrite, or choose another -o path".into()),
        json!({"outputs": facts}),
    );
}

fn cleanup_partial_output(cmd: &[String]) {
    if !is_ffmpeg(cmd) {
        return;
    }
    let output = cmd.last().unwrap();
    if output.starts_with('-') || output.starts_with("pipe:") || !Path::new(output).exists() {
        return;
    }
    let before = st().preexisting.get(&realpath(output)).copied();
    if let Some(b) = before
        && let Ok(m) = std::fs::metadata(output)
        && (m.len(), mtime_ns(&m)) == b
    {
        return;
    }
    let _ = std::fs::remove_file(output);
}

fn remember_output(cmd: &[String]) {
    let output = cmd.last().unwrap();
    if output == "-" || output.starts_with("pipe:") || output.starts_with('-') {
        return;
    }
    remember(output);
}

/// ffmpeg's own words for a failure a caller can act on: (reason, hint, details).
pub fn classify_ffmpeg_failure(stderr: &str) -> Option<(String, String, Value)> {
    let doctor =
        "`python3 scripts/_contract.py doctor` lists what it has and how to get a fuller build";
    if stderr.contains("No space left on device") {
        return Some(("disk_full".into(), "the disk the output is written to is full: free space there (or write elsewhere with -o) and run again".into(), json!({})));
    }
    let quoted = |pre: &str, post: char| -> Option<String> {
        let i = stderr.find(pre)?;
        let rest = &stderr[i + pre.len()..];
        Some(rest[..rest.find(post)?].to_string())
    };
    let word = |pre: &str, post: &str| -> Option<String> {
        // pre '?([\w-]+)'? post
        let mut from = 0;
        while let Some(i) = stderr[from..].find(pre) {
            let rest = &stderr[from + i + pre.len()..];
            let r = rest.strip_prefix('\'').unwrap_or(rest);
            let name: String = r
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_' || *c == '-')
                .collect();
            let after = r[name.len()..]
                .strip_prefix('\'')
                .unwrap_or(&r[name.len()..]);
            if !name.is_empty() && after.starts_with(post) {
                return Some(name);
            }
            from += i + pre.len();
        }
        None
    };
    let enc = quoted("Unknown encoder '", '\'')
        .or_else(|| word("Encoder ", " not found"))
        .or_else(|| word("Requested encoder ", " not found"));
    if stderr.contains("Unknown encoder '") || enc.is_some() {
        let name = enc.unwrap_or_default();
        let hint = format!(
            "this ffmpeg build has no {} encoder: {doctor}",
            if name.is_empty() { "that" } else { &name }
        );
        let d = if name.is_empty() {
            json!({})
        } else {
            json!({"name": name})
        };
        return Some(("encoder_missing".into(), hint, d));
    }
    let filt = quoted("No such filter: '", '\'').or_else(|| word("Filter ", " not found"));
    if let Some(name) = filt {
        let hint = format!("this ffmpeg build has no {name} filter: {doctor}");
        return Some(("filter_missing".into(), hint, json!({"name": name})));
    }
    if stderr.contains("moov atom not found")
        || stderr.lines().any(|l| incomplete_input(l).is_some())
    {
        return Some(("input_incomplete".into(), "the input is incomplete: copy it again from its source; if the recording itself was cut off but has its index, `export --preset copy --repair` writes the part that is there so it can be edited; a missing index cannot be rebuilt".into(), json!({})));
    }
    if stderr.contains("Invalid data found when processing input") {
        return Some(("input_unreadable".into(), "ffmpeg cannot read the input as media: check that it plays and finished copying; `check.py --content` names damaged spans in a file that does".into(), json!({})));
    }
    None
}

/// The failure of an ffmpeg command (runner._fail): kind ffmpeg, exit 1, stderr's last 15 lines.
pub fn fail(cmd: &[String], returncode: i32, stderr: &str, diagnostic: Option<String>) -> ! {
    let lines: Vec<&str> = stderr.trim().lines().collect();
    let tail = lines[lines.len().saturating_sub(15)..].join("\n");
    let mut stderr = stderr.to_string();
    if diagnostic.is_none() {
        let mut paths: Vec<String> = inputs_of(cmd);
        paths.push(cmd.last().unwrap().clone());
        let mut forms = vec![];
        for p in paths {
            for f in [p.clone(), basename(&p)] {
                if !f.is_empty() && f != "-" && classify_ffmpeg_failure(&f).is_some() {
                    forms.push(f);
                }
            }
        }
        if !forms.is_empty() {
            not_ported(
                "ffmpeg-skill",
                "a file name that reads as an ffmpeg failure",
            );
        }
    }
    let cls = classify_ffmpeg_failure(diagnostic.as_deref().unwrap_or(&stderr));
    stderr.clear();
    let what = &cmd[0];
    let head = if returncode == 0 {
        "reported an error despite exit 0".to_string()
    } else {
        format!("failed ({returncode})")
    };
    let mut opts = DieOpts {
        extra: vec![("ffmpeg_returncode".into(), json!(returncode))],
        ..Default::default()
    };
    if let Some((reason, hint, details)) = cls {
        opts.hint = Some(hint);
        opts.reason = Some(reason);
        opts.details = Some(details);
    }
    die_with("ffmpeg", format!("command {head}: {what}\n{tail}"), opts)
}

/// The odd-size retry: the same command with an even scale at the end of its -vf.
fn odd_dimension_retry(cmd: &[String], stderr: &str) -> Option<Vec<String>> {
    const EVEN: &str = "scale=trunc(iw/2)*2:trunc(ih/2)*2";
    if !stderr.contains("not divisible by 2") || cmd.iter().any(|a| a.contains(EVEN)) {
        return None;
    }
    if cmd.contains(&"-filter_complex".to_string()) {
        return None;
    }
    let mut new = cmd.to_vec();
    if let Some(i) = new.iter().position(|a| a == "-vf") {
        new[i + 1] = format!("{},{EVEN}", new[i + 1]);
        return Some(new);
    }
    if let Some(i) = new.iter().position(|a| a == "-c:v")
        && new[i + 1] == "copy"
    {
        return None;
    }
    let out = new.pop().unwrap();
    new.extend(["-vf".into(), EVEN.into(), out]);
    Some(new)
}

/// The encoder line's BT.709 matrix -vf folded into the tool's own -vf (color.fold_bt709_matrix,
/// for the one-input commands these tools build).
fn fold_matrix(cmd: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    let mut conv: Option<String> = None;
    let mut at: Option<usize> = None;
    let mut i = 0;
    while i < cmd.len() {
        if cmd[i] == "-vf" && i + 1 < cmd.len() && crate::decision::is_matrix_filter(&cmd[i + 1]) {
            conv = conv.or(Some(cmd[i + 1].clone()));
            at = at.or(Some(out.len()));
            i += 2;
            continue;
        }
        out.push(cmd[i].clone());
        i += 1;
    }
    let Some(conv) = conv else {
        return cmd;
    };
    if let Some(graph_at) = out[..out.len() - 1]
        .iter()
        .position(|a| a == "-filter_complex" || a == "-lavfi")
    {
        let inputs: Vec<&String> = (0..out.len() - 1)
            .filter(|k| out[*k] == "-i")
            .map(|k| &out[k + 1])
            .collect();
        let source: Vec<usize> = (0..inputs.len())
            .filter(|n| inputs[*n] == inputs[0])
            .collect();
        // input index -> (its first reference, the labels standing in for it), in first-seen order
        let mut refs: Vec<(usize, String, Vec<String>)> = vec![];
        let graph = out[graph_at + 1].clone();
        let b = graph.as_bytes();
        let mut new = String::new();
        let mut i = 0;
        while i < b.len() {
            // \[(\d+):[vV](?::0)?\]
            let hit = (|| {
                if b[i] != b'[' {
                    return None;
                }
                let mut j = i + 1;
                let s = j;
                while j < b.len() && b[j].is_ascii_digit() {
                    j += 1;
                }
                if j == s || b.get(j) != Some(&b':') || !matches!(b.get(j + 1), Some(b'v' | b'V')) {
                    return None;
                }
                let n: usize = graph[s..j].parse().ok()?;
                let mut k = j + 2;
                if b.get(k) == Some(&b':')
                    && b.get(k + 1) == Some(&b'0')
                    && b.get(k + 2) == Some(&b']')
                {
                    k += 2;
                }
                if b.get(k) != Some(&b']') {
                    return None;
                }
                Some((n, k + 1))
            })();
            match hit {
                Some((n, end)) if source.contains(&n) => {
                    let label = format!(
                        "[bt709src{}]",
                        refs.iter().map(|r| r.2.len()).sum::<usize>()
                    );
                    match refs.iter_mut().find(|r| r.0 == n) {
                        Some(r) => r.2.push(label.clone()),
                        None => refs.push((n, graph[i..end].to_string(), vec![label.clone()])),
                    }
                    new.push_str(&label);
                    i = end;
                }
                Some((_, end)) => {
                    new.push_str(&graph[i..end]);
                    i = end;
                }
                None => {
                    let ch = graph[i..].chars().next().unwrap();
                    new.push(ch);
                    i += ch.len_utf8();
                }
            }
        }
        if refs.is_empty() {
            die_with(
                "ffmpeg",
                "internal: a BT.709 matrix conversion was requested for a -filter_complex that never reads input 0's video as [0:v] or [0:V:0]",
                DieOpts::default(),
            );
        }
        let mut chains: Vec<String> = refs
            .iter()
            .map(|(_, r, labels)| {
                format!(
                    "{r}{conv}{}{}",
                    if labels.len() > 1 {
                        format!(",split={}", labels.len())
                    } else {
                        String::new()
                    },
                    labels.concat()
                )
            })
            .collect();
        chains.push(new);
        out[graph_at + 1] = chains.join(";");
        return out;
    }
    if let Some(k) = out[..out.len() - 1].iter().position(|a| a == "-vf") {
        out[k + 1] = format!("{conv},{}", out[k + 1]);
        return out;
    }
    let at = at.unwrap();
    let mut r = out[..at].to_vec();
    r.extend(["-vf".into(), conv]);
    r.extend_from_slice(&out[at..]);
    r
}

/// -aac_coder fast after every AAC encoder from FFmpeg 9.1 on.
fn pin_aac_coder(cmd: Vec<String>) -> Vec<String> {
    if ffmpeg_version() < (9, 1) || cmd.contains(&"-aac_coder".to_string()) {
        return cmd;
    }
    let mut out = vec![];
    for (i, a) in cmd.iter().enumerate() {
        out.push(a.clone());
        if a == "aac" && i > 0 && codec_option(&cmd[i - 1]).as_deref() == Some("a") {
            out.extend(["-aac_coder".into(), "fast".into()]);
        }
    }
    out
}

/// The lock beside an output while it is written: a second run writing the same file is refused.
pub struct Lock(Option<String>);

/// A held lock: (message, hint, details).
type Held = (String, String, Value);

impl Lock {
    pub fn take(output: &str) -> Lock {
        Lock::acquire(output).unwrap_or_else(|(msg, hint, details)| {
            refuse("input", "output_locked", msg, Some(hint), details)
        })
    }

    pub fn acquire(output: &str) -> Result<Lock, Held> {
        if output == "-" || output.starts_with("pipe:") || output.starts_with('-') {
            return Ok(Lock(None));
        }
        let abs = abspath(output);
        let path = format!("{}/.{}.ffskill-lock", dirname(&abs), basename(&abs));
        // written and dated under a name of its own, then linked: never read empty
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let tmp = format!(
            "{path}.{}-{}.new",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        );
        use std::io::Write;
        let made = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)
            .and_then(|mut f| {
                write!(f, "{}", std::process::id())?;
                // the mtime says when the lock is past its holder's own time limit, less an hour
                let limit = child_limit().unwrap_or(LOCK_UNLIMITED);
                let until = std::time::SystemTime::now() + Duration::from_secs_f64(limit);
                let _ = f.set_modified(until - Duration::from_secs(LOCK_HOUR));
                std::fs::hard_link(&tmp, &path)
            });
        let _ = std::fs::remove_file(&tmp);
        match made {
            Ok(()) => {
                st().locks.push(path.clone());
                Ok(Lock(Some(path)))
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Err(held_lock(&path, &abs)),
            Err(_) => not_ported("ffmpeg-skill", "running without an output lock"),
        }
    }
}

const LOCK_HOUR: u64 = 3600;
const LOCK_UNLIMITED: f64 = 10.0 * 365.0 * 86400.0;

/// The refusal of a lock another run holds. A stale one (its process gone, or past its time limit)
/// is taken over by the reference, which this port does not do.
fn held_lock(path: &str, output: &str) -> Held {
    let stale = || -> ! { not_ported("ffmpeg-skill", "taking over a stale output lock") };
    let pid: i32 = std::fs::read_to_string(path)
        .ok()
        .and_then(|t| t.trim().parse().ok())
        .filter(|p| *p > 0)
        .unwrap_or_else(|| stale());
    let deadline = std::fs::metadata(path)
        .and_then(|m| m.modified())
        .map(|t| t + Duration::from_secs(LOCK_HOUR))
        .unwrap_or_else(|_| stale());
    if !crate::signals::alive(pid) || std::time::SystemTime::now() > deadline {
        stale();
    }
    let name = basename(output);
    (
        format!(
            "another run is writing {} right now (lock {path}, pid {pid}); wait for it or choose a different --output/-o path",
            repr(&name)
        ),
        format!(
            "wait for that run, or choose another -o path; if pid {pid} is not an ffmpeg-skill run, delete {path}"
        ),
        json!({"lock": path, "output": output, "pid": pid, "pid_alive": true,
            "deadline": crate::stagecache::utc_text(deadline), "why": "held"}),
    )
}

impl Drop for Lock {
    fn drop(&mut self) {
        if let Some(p) = &self.0 {
            let _ = std::fs::remove_file(p);
            st().locks.retain(|x| x != p);
        }
    }
}

/// Remove the output locks this run holds (before an exit that skips Drop).
pub fn release_locks() {
    let locks = std::mem::take(&mut st().locks);
    for p in locks {
        let _ = std::fs::remove_file(p);
    }
}

pub fn reserve_sibling(output: &str) -> String {
    let (d, base) = (dirname(output), basename(output));
    let ext = ext_of(&base);
    let stem = &base[..base.len() - ext.len()];
    let pid = std::process::id();
    let mut n = 1;
    loop {
        let name = format!(
            ".{stem}.ffskill-{pid}{}{ext}",
            if n > 1 {
                format!("-{n}")
            } else {
                String::new()
            }
        );
        let path = if d.is_empty() {
            name
        } else {
            format!("{d}/{name}")
        };
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(_) => return path,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => n += 1,
            Err(_) => return path,
        }
    }
}

fn record_media_write(cmd: &[String], output: &str) {
    let opts = output_opts(cmd);
    let mut codecs: Vec<(String, String)> = vec![];
    for w in opts.windows(2) {
        let a = &w[0];
        let is_codec = a == "-c"
            || a == "-codec"
            || a.starts_with("-c:")
            || a.starts_with("-codec:")
            || (a.len() == 7 && a.ends_with("codec") && "vasdt".contains(&a[1..2]));
        if is_codec {
            codecs.push((a.clone(), w[1].clone()));
        }
    }
    let mut s = st();
    if codecs.iter().any(|(a, _)| a == "-c" || a == "-codec")
        && codecs.iter().all(|(_, v)| v == "copy")
    {
        s.stream_copy_outputs.insert(realpath(output));
    } else {
        s.encoded_media = true;
    }
}

/// ffmpeg-skill's run() for an ffmpeg command: checked, recorded, echoed, skipped under
/// --dry-run, written beside an existing output, retried at an even size. `check`: a failure ends
/// the run; otherwise it is returned.
pub fn run_ffmpeg(cmd: Vec<String>, check: bool) -> Output {
    refuse_url_media(&cmd);
    let cmd = guard_input_names(cmd);
    let cmd = crate::stage::stage_command(pin_aac_coder(fold_matrix(cmd)));
    check_no_overwrite_input(&cmd);
    check_output_path(&cmd);
    check_output_extension(&cmd);
    check_container_codecs(&cmd);
    check_picture_into_audio_extension(&cmd);
    check_build_components(&cmd);
    check_existing_output(&cmd);
    let line = cmdline(&cmd);
    let dry = {
        let mut s = st();
        s.commands.push(line.clone());
        s.dry_run
    };
    info(&format!(
        "{}{line}",
        if dry { "[dry-run] $ " } else { "$ " }
    ));
    if dry {
        return Output {
            code: 0,
            stdout: String::new(),
            stderr: String::new(),
            raw: vec![],
        };
    }
    flush_pending_files(&cmd);
    let output = cmd.last().unwrap().clone();
    let _lock = Lock::take(&output);
    refuse_changed_output(&output, None);
    let staged = Path::new(&output).is_file() && !st().written.contains(&realpath(&output));
    let (exec_cmd, tmp) = if staged {
        let tmp = reserve_sibling(&output);
        let mut c = cmd.clone();
        *c.last_mut().unwrap() = tmp.clone();
        (c, Some(tmp))
    } else {
        (cmd.clone(), None)
    };
    let mut proc = execute(&exec_cmd);
    let mut tried = exec_cmd.clone();
    if proc.code != 0 {
        if let Some(retry) = odd_dimension_retry(&tried, &proc.stderr) {
            record_fallback(
                "source has odd dimensions; scaling to even before encoding (yuv420p needs it)",
                "odd_dimensions_scaled_even",
                vec![
                    ("output", json!(output)),
                    ("scale", json!("scale=trunc(iw/2)*2:trunc(ih/2)*2")),
                ],
            );
            let mut shown = retry[..retry.len() - 1].to_vec();
            shown.push(output.clone());
            *st().commands.last_mut().unwrap() = cmdline(&shown);
            proc = execute(&retry);
            tried = retry;
        } else if proc.stderr.contains("not divisible by 2") {
            die(
                "the source has odd dimensions (width or height not divisible by 2) and this tool's filter graph cannot pad them itself; make them even first, e.g. fit.py --width/--height, then retry",
            );
        }
    }
    if proc.code != 0 && check {
        fail(&tried, proc.code, &proc.stderr, None);
    }
    if let Some(tmp) = tmp {
        if proc.code == 0 {
            refuse_changed_output(&output, Some(&tmp));
            if let Err(e) = std::fs::rename(&tmp, &output) {
                cleanup_partial_output(&exec_cmd);
                die_with(
                    "output",
                    format!("could not replace {output} with the new output: {e}"),
                    DieOpts::default(),
                );
            }
            remember(&output);
        } else {
            cleanup_partial_output(&exec_cmd);
        }
    }
    if proc.code == 0 {
        record_media_write(&tried, &output);
    }
    proc
}

/// runner.place_output(src, dst, move=True): a file the tool wrote beside `dst` (sibling_temp)
/// renamed into place under the output guards and the output's lock, remembered as this run's
/// (and as a stream copy when `src` was one).
pub fn place_output_move(src: &str, dst: &str) {
    let cmd = vec!["ffmpeg".to_string(), dst.to_string()];
    check_output_path(&cmd);
    check_existing_output(&cmd);
    let _lock = Lock::take(dst);
    refuse_changed_output(dst, None);
    let copied = st().stream_copy_outputs.contains(&realpath(src));
    // shutil.move(): a rename, or a copy and a delete across filesystems
    let moved = std::fs::rename(src, dst).is_ok()
        || (std::fs::copy(src, dst).is_ok() && std::fs::remove_file(src).is_ok());
    if moved {
        remember_output(&cmd);
        if copied {
            st().stream_copy_outputs.insert(realpath(dst));
        }
    }
}

/// runner.place_output(src, dst): an already-made file copied to `dst` under the rules of an
/// ffmpeg output (the path, an existing file, the output's lock), through a sibling temp.
pub fn place_output(src: &str, dst: &str) {
    let cmd = vec!["ffmpeg".to_string(), dst.to_string()];
    check_output_path(&cmd);
    check_existing_output(&cmd);
    let _lock = Lock::take(dst);
    refuse_changed_output(dst, None);
    let copied = st().stream_copy_outputs.contains(&realpath(src));
    let tmp = reserve_sibling(dst);
    // the bytes, not the mode: the sibling was made as a new file of this run
    let placed = std::fs::File::open(src)
        .and_then(|mut i| {
            std::fs::File::create(&tmp).and_then(|mut o| std::io::copy(&mut i, &mut o))
        })
        .and_then(|_| std::fs::rename(&tmp, dst));
    if let Err(e) = placed {
        let _ = std::fs::remove_file(&tmp);
        die_with(
            "output",
            format!(
                "could not place {dst}: {}",
                crate::pyjson::os_error(&e, src)
            ),
            DieOpts::default(),
        );
    }
    remember_output(&cmd);
    if copied {
        st().stream_copy_outputs.insert(realpath(dst));
    }
}

/// runner.sibling_temp(dst, tag): a hidden name beside `dst`, with its extension.
pub fn sibling_temp(dst: &str, tag: &str) -> String {
    let (d, base) = (dirname(dst), basename(dst));
    let ext = ext_of(&base);
    let stem = &base[..base.len() - ext.len()];
    let pid = std::process::id();
    let join = |name: String| {
        if d.is_empty() {
            name
        } else if d.ends_with('/') {
            format!("{d}{name}")
        } else {
            format!("{d}/{name}")
        }
    };
    let mut path = join(format!(".{stem}.ffskill-{tag}-{pid}{ext}"));
    let mut n = 1;
    while std::fs::symlink_metadata(&path).is_ok() {
        n += 1;
        path = join(format!(".{stem}.ffskill-{tag}-{pid}-{n}{ext}"));
    }
    path
}

/// ffmpeg_base(): the absolute ffmpeg and the options every command starts with.
pub fn ffmpeg_base() -> Vec<String> {
    let exe = require_tool("ffmpeg");
    vec![
        exe,
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
        "-nostdin".into(),
        "-y".into(),
    ]
}

// ---- run_keeping_subtitles ---------------------------------------------------------------------

const TEXT_SUBTITLES: [&str; 8] = [
    "mov_text", "subrip", "srt", "ass", "ssa", "webvtt", "text", "eia_608",
];

pub fn subtitle_codec_for(codec: &str, out_ext: &str) -> &'static str {
    let e = out_ext.trim_start_matches('.').to_lowercase();
    let mp4 = ["mp4", "m4v", "mov"].contains(&e.as_str());
    if e == "mov" && codec == "eia_608" {
        return "copy";
    }
    if mp4 && TEXT_SUBTITLES.contains(&codec) && codec != "mov_text" {
        return "mov_text";
    }
    if e == "mkv" && codec == "mov_text" {
        return "srt";
    }
    if e == "webm" && TEXT_SUBTITLES.contains(&codec) && codec != "webvtt" {
        return "webvtt";
    }
    "copy"
}

pub fn carried_stream_maps(
    src: Option<&str>,
    output: &str,
    chapters: bool,
    attachments: bool,
) -> Vec<String> {
    let Some(src) = src.filter(|s| Path::new(s).is_file()) else {
        return vec![];
    };
    let mut args = vec![
        "-v",
        "error",
        "-show_entries",
        "stream=index,codec_type,codec_tag_string:chapter=id",
        "-of",
        "json",
    ]
    .into_iter()
    .map(String::from)
    .collect::<Vec<_>>();
    args.extend(input_format_args(src));
    args.push(file_arg(src));
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let Some(out) = ffprobe_quiet(&refs) else {
        return vec![];
    };
    let Ok(doc) = serde_json::from_str::<Value>(if out.stdout.is_empty() {
        "{}"
    } else {
        &out.stdout
    }) else {
        return vec![];
    };
    let streams = doc["streams"].as_array().cloned().unwrap_or_default();
    let mut maps = vec![];
    let has_chapters = doc["chapters"].as_array().is_some_and(|c| !c.is_empty());
    if chapters && has_chapters {
        for s in &streams {
            if s["codec_type"] == "data"
                && s["codec_tag_string"].as_str().unwrap_or("").to_lowercase() == "text"
            {
                maps.extend(["-map".to_string(), format!("-0:{}", s["index"])]);
            }
        }
    }
    let mkv = [".mkv", ".mka", ".mks"].contains(&ext_of(output).to_lowercase().as_str());
    if attachments && mkv && streams.iter().any(|s| s["codec_type"] == "attachment") {
        maps.extend(["-map", "0:t?", "-c:t", "copy"].map(String::from));
    }
    maps
}

fn subtitle_codec_args(src: Option<&str>, output: &str) -> Vec<String> {
    let mut args = vec!["-c:s".to_string(), "copy".to_string()];
    let Some(src) = src.filter(|s| Path::new(s).is_file()) else {
        return args;
    };
    let mut q: Vec<String> = [
        "-v",
        "error",
        "-select_streams",
        "s",
        "-show_entries",
        "stream=codec_name",
        "-of",
        "csv=p=0",
    ]
    .map(String::from)
    .to_vec();
    q.extend(input_format_args(src));
    q.push(file_arg(src));
    let refs: Vec<&str> = q.iter().map(String::as_str).collect();
    let Some(out) = ffprobe_quiet(&refs) else {
        return args;
    };
    let ext = ext_of(output);
    for (n, codec) in out
        .stdout
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .enumerate()
    {
        let conv = subtitle_codec_for(codec, &ext);
        if conv != "copy" {
            args.extend([format!("-c:s:{n}"), conv.to_string()]);
        }
    }
    args
}

fn non_av_kinds(src: Option<&str>) -> Option<(usize, usize)> {
    let src = src.filter(|s| Path::new(s).is_file())?;
    let mut q: Vec<String> = [
        "-v",
        "error",
        "-show_entries",
        "stream=codec_type",
        "-of",
        "csv=p=0",
    ]
    .map(String::from)
    .to_vec();
    q.extend(input_format_args(src));
    q.push(file_arg(src));
    let refs: Vec<&str> = q.iter().map(String::as_str).collect();
    let out = ffprobe_quiet(&refs)?;
    let kinds: Vec<String> = out
        .stdout
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| l.trim().trim_matches(',').to_string())
        .collect();
    if out.code != 0 || kinds.is_empty() {
        return None;
    }
    Some((
        kinds.iter().filter(|k| *k == "subtitle").count(),
        kinds.iter().filter(|k| *k == "data").count(),
    ))
}

fn has_non_av_streams(cmd: &[String]) -> bool {
    let Some(src) = inputs_of(cmd).into_iter().next() else {
        return true;
    };
    if !Path::new(&src).is_file() {
        return true;
    }
    let mut q: Vec<String> = [
        "-v",
        "error",
        "-show_entries",
        "stream=codec_type",
        "-of",
        "csv=p=0",
    ]
    .map(String::from)
    .to_vec();
    q.extend(input_format_args(&src));
    q.push(file_arg(&src));
    let refs: Vec<&str> = q.iter().map(String::as_str).collect();
    let Some(out) = ffprobe_quiet(&refs) else {
        return true;
    };
    let kinds: HashSet<String> = out
        .stdout
        .lines()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
        .collect();
    kinds.is_empty()
        || ["subtitle", "data", "attachment"]
            .iter()
            .any(|k| kinds.contains(*k))
}

fn record_non_av_retry(attempt: &Output, output: &str, going: &[&str]) {
    let lines: Vec<&str> = attempt
        .stderr
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let joined = lines[lines.len().saturating_sub(3)..].join(" | ");
    let chars: Vec<char> = joined.chars().collect();
    let error: String = chars[chars.len().saturating_sub(500)..].iter().collect();
    let shown = if error.is_empty() {
        format!("ffmpeg exit {}", attempt.code)
    } else {
        error.clone()
    };
    record_fallback(
        &format!(
            "the {} stream(s) could not be written into {} ({shown}); encoding again without them",
            going.join(" and "),
            basename(output)
        ),
        "non_av_streams_dropped",
        vec![
            ("output", json!(output)),
            ("returncode", json!(attempt.code)),
            ("error", json!(error)),
            ("dropped", json!(going)),
        ],
    );
}

pub fn fail_if_classified(attempt: &Output, cmd: &[String]) {
    if attempt.code != 0 && classify_ffmpeg_failure(&attempt.stderr).is_some() {
        fail(cmd, attempt.code, &attempt.stderr, None);
    }
}

/// Run `cmd` (its output not yet appended) keeping the source's subtitle and data streams where
/// the container takes them; true when one of them is not in the output.
pub fn run_keeping_subtitles(cmd: Vec<String>, output: &str) -> bool {
    run_keeping_subtitles_relabel(cmd, output, false)
}

/// run_keeping_subtitles(cmd, output, relabel_timecode): the source's timecode data track is not
/// copied when the command writes its own start label.
pub fn run_keeping_subtitles_relabel(
    cmd: Vec<String>,
    output: &str,
    relabel_timecode: bool,
) -> bool {
    let relabel = relabel_timecode || cmd.iter().any(|a| a.starts_with("timecode="));
    let src = inputs_of(&cmd).into_iter().next();
    let mut sub_args: Vec<String> = vec!["-map".into(), "0:s?".into()];
    sub_args.extend(carried_stream_maps(src.as_deref(), output, false, true));
    sub_args.extend(subtitle_codec_args(src.as_deref(), output));
    let mut data_args: Vec<String> = vec!["-map".into(), "0:d?".into()];
    if relabel {
        data_args.extend(["-map".into(), "-0:d:m:timecode".into()]);
    }
    data_args.extend(carried_stream_maps(src.as_deref(), output, true, false));
    data_args.extend(["-c:d".into(), "copy".into()]);
    let with = |parts: &[&Vec<String>]| -> Vec<String> {
        let mut c = cmd.clone();
        for p in parts {
            c.extend(p.iter().cloned());
        }
        c.push(output.to_string());
        c
    };
    let first_cmd = with(&[&sub_args, &data_args]);
    let first = run_ffmpeg(first_cmd.clone(), false);
    if first.ok() {
        return false;
    }
    // what ran: the first attempt's command as recorded (an even-size retry included)
    if classify_ffmpeg_failure(&first.stderr).is_some() || !has_non_av_streams(&cmd) {
        fail(&first_cmd, first.code, &first.stderr, None);
    }
    let kinds = non_av_kinds(src.as_deref());
    let both = kinds.is_none_or(|(s, d)| s > 0 && d > 0);
    let mut attempt = first;
    if both {
        record_non_av_retry(&attempt, output, &["data"]);
        let second_cmd = with(&[&sub_args]);
        attempt = run_ffmpeg(second_cmd.clone(), false);
        if attempt.ok() {
            if st().dry_run || kinds.is_none() {
                return true;
            }
            let written = non_av_kinds(Some(output));
            return written.is_none_or(|(_, d)| d < kinds.unwrap().1);
        }
        fail_if_classified(&attempt, &second_cmd);
    }
    let going: Vec<&str> = match kinds {
        None => vec!["subtitle", "data"],
        Some((s, d)) => {
            let v: Vec<&str> = [("subtitle", s), ("data", d)]
                .iter()
                .filter(|(_, n)| *n > 0)
                .map(|(k, _)| *k)
                .collect();
            if v.is_empty() {
                vec!["subtitle", "data"]
            } else {
                v
            }
        }
    };
    record_non_av_retry(&attempt, output, &going);
    let mut last = cmd.clone();
    last.push(output.to_string());
    run_ffmpeg(last, true);
    true
}

/// The shared refusal for a value ffmpeg-skill reads but this port does not: names it.
pub fn refuse_env(tool: &str) {
    for (var, on) in [
        ("FFMPEG_SKILL_ENCODE", false),
        ("FFMPEG_SKILL_MCP_PROGRESS", true),
        ("FFMPEG_SKILL_USAGE_LOG", false),
        ("FFMPEG_SKILL_HW", true),
        ("_FFMPEG_SKILL_HW_EXPLICIT", true),
    ] {
        if let Ok(v) = std::env::var(var) {
            let set = if on {
                ["1", "true", "yes", "on"].contains(&v.trim().to_lowercase().as_str())
            } else {
                !v.trim().is_empty()
            };
            if set {
                not_ported(tool, &format!("${var}"));
            }
        }
    }
}

// ---- chapters moved onto the output's clock -----------------------------------------------------

/// runner.declare_time_map(how): how a tool that changes the output's length moved its chapters.
pub fn declare_time_map(how: &str) {
    st().time_mapped = Some(how.to_string());
}

pub fn temp_root() -> String {
    for var in ["TMPDIR", "TEMP", "TMP"] {
        if let Ok(v) = std::env::var(var)
            && !v.is_empty()
            && Path::new(&v).is_dir()
        {
            return v;
        }
    }
    "/tmp".into()
}

/// _drawtext_tmpdir(create): the run's private directory for the side files a command reads
/// (mkdtemp, removed when the run ends); under --dry-run only the name it would have.
fn text_tmpdir(create: bool) -> String {
    let made = {
        let s = st();
        s.text_tmpdir.clone().or(s.text_tmpdir_kept.clone())
    };
    if let Some(d) = made
        && Path::new(&d).is_dir()
    {
        return d;
    }
    if !create {
        return format!("{}/ffmpeg-skill-text-{}", temp_root(), std::process::id());
    }
    if let Some(dir) = crate::stage::recipe_text_dir() {
        // a planned stage's text is read by the one-pass export after this process ends
        let _ = std::fs::create_dir_all(&dir);
        st().text_tmpdir_kept = Some(dir.clone());
        return dir;
    }
    use std::os::unix::fs::DirBuilderExt;
    let chars: Vec<char> = "abcdefghijklmnopqrstuvwxyz0123456789_".chars().collect();
    let mut seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0)
        ^ ((std::process::id() as u64) << 32);
    for _ in 0..100 {
        let name: String = (0..8)
            .map(|_| {
                seed = seed
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                chars[((seed >> 33) % chars.len() as u64) as usize]
            })
            .collect();
        let path = format!("{}/ffmpeg-skill-text-{name}", temp_root());
        if std::fs::DirBuilder::new().mode(0o700).create(&path).is_ok() {
            st().text_tmpdir = Some(path.clone());
            return path;
        }
    }
    not_ported("ffmpeg-skill", "a run with no private temp directory")
}

/// drawtext_text_opts(text): `textfile=<path>:expansion=none`, the text in a file of the run's
/// private directory, written by run_ffmpeg() only if the command names it.
pub fn drawtext_text_opts(text: &str) -> String {
    let cleaned = crate::py::drawtext_clean(text);
    let name = format!("t_{}.txt", &crate::py::sha256_hex(cleaned.as_bytes())[..16]);
    let dry = st().dry_run;
    let path = format!("{}/{name}", text_tmpdir(!dry));
    st().pending_files.push((path.clone(), cleaned));
    format!(
        "textfile={}:expansion=none",
        crate::decision::escape_filter_path(&path)
    )
}

/// Write the side files this command names (flush_drawtext_textfiles), past the dry-run return.
pub fn flush_pending_files(cmd: &[String]) {
    let pending = st().pending_files.clone();
    if pending.is_empty() {
        return;
    }
    let joined = cmd.join(" ");
    for (path, body) in pending {
        if !joined.contains(&basename(&path)) || Path::new(&path).exists() {
            continue;
        }
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .custom_flags(0o400000) // O_NOFOLLOW
            .open(&path)
        {
            let _ = f.write_all(body.as_bytes());
        }
    }
}

/// with_mapped_chapters(cmd, meta, to_output, length): `cmd` (without its output) with the
/// source's chapters moved onto the output's clock, as an ffmetadata input of their own.
pub fn with_mapped_chapters(
    cmd: Vec<String>,
    meta: &Value,
    to_output: impl Fn(f64) -> f64,
    length: Option<f64>,
) -> Vec<String> {
    let chapters = meta["chapters"].as_array().cloned().unwrap_or_default();
    declare_time_map("mapped");
    if chapters.is_empty() || cmd.iter().any(|a| a == "-map_chapters") {
        return cmd;
    }
    let mut mapped: Vec<(f64, f64, String)> = vec![];
    for c in &chapters {
        let t = |k: &str| c[k].as_f64().filter(|x| *x != 0.0).unwrap_or(0.0);
        let (x, y) = (to_output(t("start")), to_output(t("end")));
        let (a, b) = if y < x { (y, x) } else { (x, y) };
        let a = a.max(0.0);
        let b = match length.filter(|l| *l != 0.0) {
            Some(l) => b.min(l),
            None => b,
        };
        if b - a >= 0.0005 {
            let title = c["title"].as_str().unwrap_or("").to_string();
            mapped.push((a, b, title));
        }
    }
    mapped.sort_by(|p, q| {
        p.0.partial_cmp(&q.0)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(p.1.partial_cmp(&q.1).unwrap_or(std::cmp::Ordering::Equal))
            .then(p.2.cmp(&q.2))
    });
    let esc = |v: &str| -> String {
        v.chars()
            .map(|ch| {
                if "=;#\\\n".contains(ch) {
                    format!("\\{ch}")
                } else {
                    ch.to_string()
                }
            })
            .collect()
    };
    let mut body = String::from(";FFMETADATA1\n");
    for (a, b, t) in &mapped {
        body.push_str(&format!(
            "[CHAPTER]\nTIMEBASE=1/1000\nSTART={}\nEND={}\ntitle={}\n",
            round_int(a * 1000.0),
            round_int(b * 1000.0),
            esc(t)
        ));
    }
    let dry = st().dry_run;
    let n_pending = st().pending_files.len();
    let path = format!(
        "{}/chapters-{}-{n_pending}.ffmeta",
        text_tmpdir(!dry),
        std::process::id()
    );
    st().pending_files.push((path.clone(), body));
    let last = cmd.iter().rposition(|a| a == "-i").unwrap();
    let n = cmd.iter().filter(|a| *a == "-i").count();
    let mut out: Vec<String> = cmd[..last + 2].to_vec();
    out.extend(["-f".into(), "ffmetadata".into(), "-i".into(), path]);
    out.extend(cmd[last + 2..].iter().cloned());
    out.extend(["-map_chapters".into(), n.to_string()]);
    out
}

// ---- what stabilize and insert use --------------------------------------------------------------

/// tempfile.mkdtemp(prefix=...) under the temp root: a private directory the run removes when it
/// ends (and the tool may remove sooner with remove_temp_dir).
pub fn make_temp_dir(prefix: &str) -> String {
    let path = make_dir_in(&temp_root(), prefix)
        .unwrap_or_else(|_| not_ported("ffmpeg-skill", "a run with no private temp directory"));
    st().temp_dirs.push(path.clone());
    path
}

/// tempfile.mkdtemp(prefix=..., dir=...): a new private directory, the caller's to remove.
pub fn make_dir_in(dir: &str, prefix: &str) -> std::io::Result<String> {
    use std::os::unix::fs::DirBuilderExt;
    let chars: Vec<char> = "abcdefghijklmnopqrstuvwxyz0123456789_".chars().collect();
    let mut seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0)
        ^ ((std::process::id() as u64) << 32);
    for _ in 0..100 {
        let name: String = (0..8)
            .map(|_| {
                seed = seed
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                chars[((seed >> 33) % chars.len() as u64) as usize]
            })
            .collect();
        let path = crate::py::path_join(dir, &format!("{prefix}{name}"));
        match std::fs::DirBuilder::new().mode(0o700).create(&path) {
            Ok(()) => return Ok(path),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::other("no free name"))
}

/// The end of a `with tempfile.TemporaryDirectory()` block: the directory and what is in it removed.
pub fn remove_temp_dir(path: &str) {
    let _ = std::fs::remove_dir_all(path);
    st().temp_dirs.retain(|d| d != path);
}

/// probe.probed_maps(meta): `-map` for the picture and the sound probe() describes.
pub fn probed_maps(meta: &Value) -> Vec<String> {
    let mut out = vec![];
    if crate::decision::truthy(&meta["video"]) {
        out.extend([
            "-map".into(),
            format!("0:{}", crate::analysis::PROBED_VIDEO),
        ]);
    }
    if crate::decision::truthy(&meta["audio"]) {
        out.extend(["-map".into(), "0:a:0".into()]);
    }
    out
}

/// runner.require_filter(name, why): refused before ffmpeg runs when this build has no `name`.
pub fn require_filter(name: &str, why: &str) {
    let names = ffmpeg_filters();
    if names.is_empty() || names.contains(name) {
        return;
    }
    die_with(
        "ffmpeg",
        format!("this ffmpeg build has no {name} filter, which {why} needs"),
        DieOpts {
            hint: Some(format!(
                "this ffmpeg build has no {name} filter: `python3 scripts/_contract.py doctor` lists what it has and how to get a fuller build"
            )),
            reason: Some("filter_missing".into()),
            details: Some(json!({"name": name})),
            ..Default::default()
        },
    );
}

const STILL_PATTERN_EXT: [&str; 21] = [
    ".png", ".jpg", ".jpeg", ".webp", ".bmp", ".tif", ".tiff", ".dpx", ".exr", ".tga", ".ppm",
    ".pgm", ".pbm", ".pam", ".sgi", ".jp2", ".j2k", ".xbm", ".xpm", ".pcx", ".qoi",
];

/// runner.still_input_args(path): image2 named for a still whose path has a `%` in it.
pub fn still_input_args(path: &str) -> Vec<String> {
    if path.contains('%') && STILL_PATTERN_EXT.contains(&ext_of(path).to_lowercase().as_str()) {
        return ["-f", "image2", "-pattern_type", "none"]
            .map(String::from)
            .to_vec();
    }
    vec![]
}

// ---- running a sibling tool (report, verify) ----------------------------------------------------

/// This tool's own name.
pub fn tool_name() -> String {
    basename(&std::env::args().next().unwrap_or_default())
}

/// child_args(): the shared flags a tool that runs its siblings forwards to them.
pub fn child_args() -> Vec<String> {
    let s = st();
    let mut a: Vec<String> = vec![];
    if s.fast {
        a.push("--fast".into());
    }
    if s.dry_run {
        a.push("--dry-run".into());
    }
    if s.overwrite {
        a.push("--overwrite".into());
    }
    a.push("--timeout".into());
    a.push(crate::py::g(s.timeout));
    a
}

/// child_limit(): the wall-clock ceiling of one sibling run, 4x the per-call --timeout plus 60 s.
pub fn child_limit() -> Option<f64> {
    child_limit_of(st().timeout)
}

/// child_limit(per_call)
pub fn child_limit_of(t: f64) -> Option<f64> {
    if t == 0.0 || t.is_nan() || t > crate::state::MAX_TIMEOUT {
        return None;
    }
    Some(t * 4.0 + 60.0)
}

/// The path of the sibling tool `name`: the ported binary beside this one.
pub fn sibling_tool(name: &str) -> String {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join(name)))
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|| name.to_string())
}

/// run_tool([script, *args]): a sibling tool run to its end under child_limit(), its stdin its
/// own; (exit code, stdout, stderr). Its argparse lines name it as the Python script does
/// (`check.py: error: ...`). Past the ceiling it is stopped and its stdout is a timeout failure
/// document, exit 124, as the reference builds one.
pub fn run_tool(name: &str, args: &[String]) -> (i32, String, String) {
    run_tool_env(name, args, &[])
}

/// run_tool(argv, env=...): variables added to the child's environment.
pub fn run_tool_env(name: &str, args: &[String], env: &[(&str, String)]) -> (i32, String, String) {
    run_tool_within(name, args, env, child_limit())
}

/// run_tool() under a ceiling of the caller's.
pub fn run_tool_within(
    name: &str,
    args: &[String],
    env: &[(&str, String)],
    limit: Option<f64>,
) -> (i32, String, String) {
    let (code, stdout, stderr, stopped) = run_sibling_env(name, args, limit, env);
    let Some(clean) = stopped else {
        return (code, stdout, stderr);
    };
    let msg = format!(
        "{name}.py did not finish within {} s (4x the per-ffmpeg --timeout plus 60 s) and was {}",
        crate::py::g(limit.unwrap_or(0.0)),
        if clean { "stopped" } else { "killed" }
    );
    let doc = serde_json::json!({"status": "failed", "exit_code": 124,
        "error": {"kind": "timeout", "message": msg, "code": "TIMEOUT", "retryable": false},
        "commands": []});
    (
        124,
        crate::compact(&doc),
        format!("{stderr}\nerror: {msg}\n"),
    )
}

/// The sibling tool `name` run to its end, or None when it was stopped at `limit` seconds.
pub fn run_sibling(
    name: &str,
    args: &[String],
    limit: Option<f64>,
) -> Option<(i32, String, String)> {
    let (code, stdout, stderr, stopped) = run_sibling_env(name, args, limit, &[]);
    stopped.is_none().then_some((code, stdout, stderr))
}

fn run_sibling_env(
    name: &str,
    args: &[String],
    limit: Option<f64>,
    env: &[(&str, String)],
) -> (i32, String, String, Option<bool>) {
    let mut cmd = vec![sibling_tool(name)];
    cmd.extend(args.iter().cloned());
    let (out, stopped) = capture_child(&cmd, limit, false, env, true);
    let prefix = format!("{name}: error: ");
    let err: String = out
        .stderr
        .split_inclusive('\n')
        .map(|l| match l.strip_prefix(&prefix) {
            Some(rest) => format!("{name}.py: error: {rest}"),
            None => l.to_string(),
        })
        .collect();
    (out.code, out.stdout, err, stopped)
}

/// refuse_unwritten_output(output): an output named with an audio extension this skill reads but
/// does not write (.wma) is refused before ffmpeg runs (the encode case).
pub fn refuse_unwritten_output(output: &str) {
    let low = ext_of(output).to_lowercase();
    if low != ".wma" {
        return;
    }
    let written = audio_codecs_list();
    refuse(
        "input",
        "output_extension_unsupported",
        format!(
            "output {}: this skill writes no {low} file except a stream copy of WMA sound, and this run would encode into it",
            repr(output)
        ),
        Some(format!(
            "name -o with an extension it writes: {} for sound, or a video container",
            written.join(", ")
        )),
        json!({"output": output, "extension": low, "written": written}),
    );
}

/// refuse_output_is_input(output, *inputs, why): the run() guard for a tool whose last command
/// does not name the user's input.
pub fn refuse_output_is_input(output: &str, inputs: &[String], why: &str) {
    let real = realpath(output);
    for inp in inputs {
        if same_file(inp, output) {
            refuse(
                "input",
                "output_is_input",
                format!(
                    "refusing to run: output {} is the same file as input {} ({why}) -- choose a different --output/-o path",
                    repr(output),
                    repr(inp)
                ),
                None,
                json!({"output": output, "input": inp, "resolved": real}),
            );
        }
    }
}

/// absent_word(path): "permission denied" or "not found".
pub fn absent_word(path: &str) -> &'static str {
    let denied = match std::fs::metadata(path) {
        Err(e) => e.kind() == std::io::ErrorKind::PermissionDenied,
        Ok(m) => !m.is_dir() && !readable(path),
    };
    if denied {
        "permission denied"
    } else {
        "not found"
    }
}

/// subtitle_container_holds(codec, out_ext): whether a subtitle stream can go into the container.
pub fn subtitle_container_holds(codec: &str, out_ext: &str) -> bool {
    let e = out_ext.trim_start_matches('.').to_lowercase();
    if ["mp4", "m4v", "mov"].contains(&e.as_str()) {
        return TEXT_SUBTITLES.contains(&codec) || codec == "dvd_subtitle";
    }
    if e == "webm" {
        return TEXT_SUBTITLES.contains(&codec);
    }
    true
}

/// probe.still_loop_args(path, seconds): a still shown for `seconds`.
pub fn still_loop_args(path: &str, seconds: f64) -> Vec<String> {
    let mut a = vec!["-loop".to_string(), "1".to_string()];
    a.extend(still_input_args(path));
    a.extend(["-t".to_string(), format!("{:.3}", seconds.max(0.001))]);
    a
}

/// runner.default_selection_maps(meta, dst): no -map for a file with one picture and one sound;
/// with several, the picture and sound probe() describes plus the first subtitle stream `dst`'s
/// container holds (with its own -c:s).
pub fn default_selection_maps(meta: &Value, dst: &str) -> Vec<String> {
    let counts = &meta["stream_counts"];
    let several =
        counts["video"].as_i64().unwrap_or(0) > 1 || counts["audio"].as_i64().unwrap_or(0) > 1;
    if !several {
        return vec![];
    }
    let mut maps = probed_maps(meta);
    let subs = meta["subtitle_stream_details"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let codec = subs
        .first()
        .and_then(|s| s["codec"].as_str())
        .unwrap_or("")
        .to_string();
    let ext = ext_of(dst);
    if !subs.is_empty() && subtitle_container_holds(&codec, &ext) {
        maps.extend([
            "-map".into(),
            "0:s:0".into(),
            "-c:s".into(),
            subtitle_codec_for(&codec, &ext).into(),
        ]);
    }
    maps
}
