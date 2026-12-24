//! What is said in a file, for the single tools that need words: heard by this program itself, with the
//! speech model of this machine (`ffmpeg-skill setup speech`), and kept, so that the next tool does not
//! have to listen again.

use crate::analysis::run_analysis;
use crate::cache::{Cache, short};
use crate::listen;
use crate::runner::ffmpeg_base;
use crate::state::{DieOpts, die_with, info, note};
use crate::text_tables::FILLER_WORDS;
use crate::words::Timed;
pub use editing::facts::Word;
use editing::pages::{Shape, pages};
use senses::whisper::Manner;
use serde_json::{Value, json};
use std::path::PathBuf;

/// What a tool was asked about the words.
#[derive(Default)]
pub struct Ask<'a> {
    /// Which sound track, counted from 0.
    pub stream: i128,
    pub language: Option<&'a str>,
    pub model: Option<&'a str>,
    pub engine: Option<&'a str>,
    /// Whether the "um" and the "えー" are wanted too, which whisper leaves out of what it writes.
    pub fillers: bool,
    /// What else can be done where nothing can listen: `write the cues by hand with --text`.
    pub otherwise: &'a str,
}

pub struct Heard {
    pub words: Vec<Word>,
    pub language: String,
    /// `whisper small`.
    pub from: String,
}

impl Heard {
    /// A result's `transcription`.
    pub fn facts(&self) -> Value {
        json!({"engine": "ffmpeg-skill", "model": self.from, "language": self.language})
    }

    /// The words as a transcript has them.
    pub fn timed(&self) -> Vec<Timed> {
        let word = |w: &Word| Timed {
            word: w.text.clone(),
            start: w.start,
            end: w.end,
            confidence: Some(w.sure as f64),
        };
        self.words.iter().map(word).collect()
    }

    /// The words as cues: `(start, end, text)`, a phrase or a sentence each, of at most `lines` lines
    /// that are `widest` wide in the measure of `width`.
    pub fn cues(
        &self,
        widest: f64,
        lines: usize,
        width: impl Fn(&str) -> f64,
    ) -> Vec<(f64, f64, String)> {
        let shape = Shape::subtitles(widest as f32, lines.max(1));
        let gap = if editing::breaks::unspaced(&self.language) {
            ""
        } else {
            " "
        };
        pages(&self.words, &self.language, &shape, |t| width(t) as f32)
            .into_iter()
            .map(|p| (p.start, p.end, p.text().replace('\n', gap)))
            .collect()
    }
}

/// A language as the listener names it: `en` for `en-US` and `English`, none for `auto`.
fn code(language: Option<&str>) -> Option<String> {
    let named = language?.trim().to_lowercase().replace('_', "-");
    match named.as_str() {
        "" | "auto" => None,
        "english" | "eng" => Some("en".into()),
        _ => Some(named.split('-').next().unwrap_or(&named).to_string()),
    }
}

/// Somebody who hesitates, in that language: told that this came before, whisper writes such words down,
/// and where it is in doubt it is to write them.
fn hesitating(language: &str) -> Manner {
    let known = |t: &&(&str, &[&str])| t.0 == language;
    let Some((_, words)) = FILLER_WORDS.iter().find(known) else {
        return Manner::default();
    };
    let unspaced = editing::breaks::unspaced(language);
    let comma = if unspaced { "、" } else { ", " };
    let forms = |w: &&str| match unspaced {
        true => vec![w.to_string()],
        false => {
            let (first, rest) = w.split_at(w.chars().next().map_or(0, char::len_utf8));
            vec![format!(" {w}"), format!(" {}{rest}", first.to_uppercase())]
        }
    };
    Manner {
        before: format!(" {}...", words.join(comma)),
        rather: words.iter().flat_map(forms).collect(),
        by: 2.0,
    }
}

/// The track as the ear hears it: 16 kHz, one channel, from the file's own zero.
fn track(path: &str, stream: i128) -> Vec<f32> {
    let mut cmd = ffmpeg_base();
    cmd.extend(["-i".into(), path.into()]);
    cmd.extend(["-map".into(), format!("0:a:{stream}")]);
    cmd.extend(
        [
            "-af",
            "aresample=16000:async=1:first_pts=0",
            "-ac",
            "1",
            "-f",
            "f32le",
            "-",
        ]
        .map(String::from),
    );
    let out = run_analysis(cmd, true, false);
    let parts = out.raw.as_chunks::<4>().0.iter();
    parts.map(|b| f32::from_le_bytes(*b)).collect()
}

fn from_kept(v: &Value) -> Option<Heard> {
    let word = |w: &Value| {
        Some(Word {
            text: w[0].as_str()?.into(),
            start: w[1].as_f64()?,
            end: w[2].as_f64()?,
            sure: w[3].as_f64()? as f32,
        })
    };
    Some(Heard {
        words: v["words"]
            .as_array()?
            .iter()
            .map(word)
            .collect::<Option<_>>()?,
        language: v["language"].as_str()?.into(),
        from: v["from"].as_str()?.into(),
    })
}

/// Which model will listen: its name and its folder. Refused where there is none, so a dry run asks too.
pub fn listener(ask: &Ask) -> (String, PathBuf) {
    let model = listen::model(ask.model).or_else(|| {
        let other = listen::model(None)?;
        if let Some(asked) = ask.model {
            note(format!(
                "--model {asked}: that speech model is not on this machine, so {} listens",
                other.0
            ));
        }
        Some(other)
    });
    let Some(model) = model else {
        die_with(
            "missing_tool",
            "there is no speech model on this machine yet, so nothing can be written down",
            DieOpts {
                hint: Some(format!(
                    "ffmpeg-skill setup speech fetches one once (250 MB); or {}",
                    ask.otherwise
                )),
                reason: Some("asr_engine_missing".into()),
                details: Some(json!({})),
                ..Default::default()
            },
        )
    };
    if let Some(engine) = ask.engine.filter(|e| *e != "auto") {
        note(format!(
            "--engine {engine}: ffmpeg-skill listens by itself, with {}, and calls no other program",
            model.0
        ));
    }
    model
}

/// The words of a file, each with its time.
pub fn words(path: &str, ask: &Ask) -> Heard {
    let model = listener(ask);
    let language = code(ask.language);
    let cache = Cache::about(path, true);
    let folder = model.1.to_string_lossy();
    // `edit` and `make short` ask the same of the first track
    let theirs = json!({"model": folder, "language": language, "within": null});
    let ours = json!({"model": folder, "language": language, "stream": ask.stream.to_string(),
        "fillers": ask.fillers});
    let kept = (ask.stream == 0 && !ask.fillers)
        .then(|| cache.get("heard", &theirs))
        .flatten()
        .or_else(|| cache.get("words", &ours));
    let heard = kept.as_ref().and_then(from_kept).unwrap_or_else(|| {
        let pcm = track(path, ask.stream);
        let how = |l: &str| {
            if ask.fillers {
                hesitating(l)
            } else {
                Default::default()
            }
        };
        let said = listen::hear_so(&pcm, &model, language.as_deref(), how, |_, _| {});
        let list: Vec<Value> = said
            .words
            .iter()
            .map(|w| json!([w.text, short(w.start), short(w.end), short(w.sure as f64)]))
            .collect();
        let kept = json!({"language": said.language, "from": said.from, "words": list});
        cache.put("words", &ours, &kept);
        // the numbers as they are kept, so that a second run gives the same
        from_kept(&kept).unwrap_or(Heard {
            words: said.words,
            language: said.language,
            from: said.from,
        })
    });
    if heard.words.is_empty() {
        die_with(
            "input",
            format!("{} found no speech in {path}", heard.from),
            DieOpts {
                hint: Some(format!(
                    "check that the input (and --audio-stream) carries the speech, or {}",
                    ask.otherwise
                )),
                reason: Some("no_speech".into()),
                details: Some(json!({"engine": heard.from})),
                ..Default::default()
            },
        );
    }
    info(&format!(
        "heard {} words with {} (language {})",
        heard.words.len(),
        heard.from,
        heard.language
    ));
    heard
}
