//! What was heard and seen in a file is kept, so changing a title or a style does not listen and
//! look again. One small JSON file per question, named after the file it is about (its path, size
//! and the moment it was last written) and after everything the answer depends on.

use ffskill::py::sha256_hex;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// Answers nobody asked for again in this long are thrown away.
const KEPT: Duration = Duration::from_secs(30 * 24 * 3600);
/// Bumped when a model or a rule changes what an answer means.
const EDITION: u32 = 1;

pub struct Cache {
    folder: Option<PathBuf>,
    about: String,
}

/// This system's place for things a program can make again.
pub fn folder() -> Option<PathBuf> {
    let var = |n: &str| {
        std::env::var_os(n)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    if let Some(p) = var("FFMPEG_SKILL_CACHE") {
        return Some(p);
    }
    let base = if cfg!(windows) {
        var("LOCALAPPDATA")
    } else if cfg!(target_os = "macos") {
        var("HOME").map(|h| h.join("Library/Caches"))
    } else {
        var("XDG_CACHE_HOME").or_else(|| var("HOME").map(|h| h.join(".cache")))
    };
    Some(base?.join("ffmpeg-skill").join("senses"))
}

impl Cache {
    /// Answers about `path`. `use_it` false: nothing is read or written.
    pub fn about(path: &str, use_it: bool) -> Cache {
        let identity = || -> Option<String> {
            let real = std::fs::canonicalize(path).ok()?;
            let m = std::fs::metadata(&real).ok()?;
            let written = m
                .modified()
                .ok()?
                .duration_since(SystemTime::UNIX_EPOCH)
                .ok()?;
            Some(format!(
                "{}|{}|{}",
                real.display(),
                m.len(),
                written.as_nanos()
            ))
        };
        match identity().filter(|_| use_it) {
            Some(about) => Cache {
                folder: folder(),
                about,
            },
            None => Cache {
                folder: None,
                about: String::new(),
            },
        }
    }

    fn file(&self, what: &str, depends: &Value) -> Option<PathBuf> {
        let name = sha256_hex(format!("{EDITION}|{}|{what}|{depends}", self.about).as_bytes());
        Some(
            self.folder
                .as_ref()?
                .join(format!("{what}-{}.json", &name[..32])),
        )
    }

    pub fn get(&self, what: &str, depends: &Value) -> Option<Value> {
        let file = self.file(what, depends)?;
        let text = std::fs::read(&file).ok()?;
        let answer = serde_json::from_slice(&text).ok()?;
        // asked for again: it stays another while
        if let Ok(f) = std::fs::File::options().append(true).open(&file) {
            let _ = f.set_modified(SystemTime::now());
        }
        Some(answer)
    }

    /// Keep an answer. A full disk or a folder nobody may write to is no reason to stop.
    pub fn put(&self, what: &str, depends: &Value, answer: &Value) {
        let Some(file) = self.file(what, depends) else {
            return;
        };
        let Some(folder) = file.parent() else {
            return;
        };
        if std::fs::create_dir_all(folder).is_err() {
            return;
        }
        let part = file.with_extension(format!("{}.part", std::process::id()));
        if std::fs::write(&part, answer.to_string()).is_ok() {
            let _ = std::fs::rename(&part, &file);
        }
        let _ = std::fs::remove_file(&part);
        forget(folder);
    }
}

fn forget(folder: &Path) {
    let Ok(all) = std::fs::read_dir(folder) else {
        return;
    };
    for f in all.flatten() {
        let old = f
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age > KEPT);
        let ours = f.file_name().to_string_lossy().ends_with(".json");
        if old && ours {
            let _ = std::fs::remove_file(f.path());
        }
    }
}

/// Numbers kept with as many digits as they mean.
pub fn short(v: f64) -> Value {
    json!((v * 1000.0).round() / 1000.0)
}
