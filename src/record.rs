//! $FFMPEG_SKILL_USAGE_LOG: a line for each run in a file of the user's own, for whoever wants to know
//! which tools and options they use: names and codes this program defines, never a value, a path or a text.
//! Unset, nothing is kept.

use crate::os::{append_private, isabs, path_join};
use crate::runner::realpath;
use crate::state::{shown, st};
use serde_json::json;
use std::sync::OnceLock;
use std::time::Instant;

const ENV: &str = "FFMPEG_SKILL_USAGE_LOG";

/// The log and when the run began; None where the run writes no line.
static LOG: OnceLock<Option<(String, Instant)>> = OnceLock::new();

/// The file the variable names; `1`: the one in the user's state folder.
fn named() -> Option<String> {
    let raw = std::env::var(ENV).unwrap_or_default().trim().to_string();
    if raw != "1" {
        return Some(raw).filter(|r| !matches!(r.as_str(), "" | "0"));
    }
    let var = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    let (state, home) = match crate::os::WINDOWS {
        true => (var("LOCALAPPDATA"), var("USERPROFILE")),
        false => (var("XDG_STATE_HOME"), var("HOME")),
    };
    let usual = || path_join(&path_join(&home.unwrap_or_default(), ".local"), "state");
    let folder = path_join(&state.unwrap_or_else(usual), "ffmpeg-skill");
    Some(path_join(&folder, "usage.jsonl"))
}

/// Why a run does not append to a file: a word for it, and a sentence.
fn unfit(path: &str, real: &str) -> Option<(&'static str, &'static str)> {
    let on_line = |a: &String| {
        let value = a.split_once('=').map_or("", |(_, v)| v);
        let paths = [a.as_str(), value].into_iter();
        let mut paths = paths.filter(|p| !p.is_empty() && *p != "-");
        paths.any(|p| realpath(p) == real)
    };
    let there = std::path::Path::new(real);
    if !isabs(path) {
        Some(("not_absolute", "it is not an absolute path"))
    } else if crate::bounds::outside_roots(path, true, None).is_some() {
        Some((
            "outside_roots",
            "it is outside the directories FFMPEG_SKILL_ROOTS allows",
        ))
    } else if crate::args::argv().iter().any(on_line) {
        Some((
            "named_on_command_line",
            "it is a path this command line names",
        ))
    } else if there.exists() && !there.is_file() {
        Some(("not_a_regular_file", "it is not a regular file"))
    } else {
        None
    }
}

/// A run has begun: where its line will go. A file it cannot go to is a warning in the result.
pub fn begin() {
    LOG.get_or_init(|| {
        let path = named()?;
        let real = realpath(&path);
        let Some((word, why)) = unfit(&path, &real) else {
            return Some((real, Instant::now()));
        };
        crate::state::warn(
            &format!(
                "{ENV} names a file this run does not append to: {why}; no usage record is written, and the run is unaffected"
            ),
            "usage_record_refused",
            vec![("why", json!(word))],
        );
        None
    });
}

/// The run is over, in a failure of this kind and reason or without one. A line that cannot be kept is
/// said on stderr; the run's answer stands.
pub fn end(kind: Option<&str>, reason: Option<&str>) {
    let Some(Some((log, since))) = LOG.get() else {
        return;
    };
    let code = |v: &str| {
        let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_';
        !v.is_empty() && v.chars().all(plain)
    };
    let (own, major) = {
        let s = st();
        let own = s.written.iter().chain(s.checked.keys());
        let mut own = own.chain(&s.video_inputs).chain(&s.audio_inputs);
        let own = own.any(|p| realpath(p) == *log);
        (own, s.ffmpeg_version.map(|(v, _)| v.0).filter(|m| *m != 0))
    };
    let line = json!({
        "ffmpeg_major": major, "flags": crate::args::given_flags(),
        "kind": kind.filter(|k| code(k)), "reason": reason.filter(|r| code(r)),
        "seconds": crate::round_to(since.elapsed().as_secs_f64(), 2),
        "status": if kind.is_some() { "failed" } else { "completed" },
        "tool": Some(crate::args::tool()).filter(|t| code(t)), "version": env!("CARGO_PKG_VERSION"),
    });
    let kept = match own {
        true => Err("it is one of this run's inputs or outputs".to_string()),
        false => append_private(log, &(crate::compact(&line) + "\n"))
            .map_err(|e| crate::pyjson::os_error(&e, log)),
    };
    if let Err(why) = kept {
        eprintln!(
            "usage record: not appended to {} ({}); the run is unaffected",
            shown(log),
            shown(&why)
        );
    }
}
