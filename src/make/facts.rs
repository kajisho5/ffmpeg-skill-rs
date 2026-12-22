//! What is so about a source, whatever is done with it: what is said in it and when, where the faces
//! are, where one shot ends. Found out once and kept.

use super::cache::{Cache, short as few};
use super::listen;
use super::sound;
use super::source::Source;
use ffskill::see::{self, Seen};
use ffskill::state::{die_hint, info};
use senses::faces::{Face, Finder};
use senses::pace;
use senses::sentences::{self, Sentence};
use senses::voice;
use senses::whisper::Word;
use serde_json::{Value, json};

/// Looks at the picture per second.
pub const LOOKS: f64 = 5.0;
/// Up to this long, all of a source is looked at while it is listened to.
const LOOK_AT_ALL: f64 = 180.0;

pub struct Heard {
    pub words: Vec<Word>,
    pub speech: Vec<(f64, f64)>,
    pub language: String,
    /// Who wrote the words down: `whisper small`, or a file's name.
    pub from: String,
    /// The words are known (heard or given), even if there are none.
    pub known: bool,
    pub sentences: Vec<Sentence>,
}

/// How the words are to be found out.
#[derive(Default)]
pub struct Ask {
    /// A cue file of the caller's.
    pub file: Option<String>,
    pub language: Option<String>,
    pub model: Option<String>,
}

/// `told`: the seconds listened to and the words so far, while it goes on.
pub fn heard(src: &Source, ask: &Ask, cache: &Cache, told: impl FnMut(f64, &[Word])) -> Heard {
    let mut out = Heard {
        words: vec![],
        speech: vec![],
        language: String::new(),
        from: String::new(),
        known: false,
        sentences: vec![],
    };
    let model = if ask.file.is_some() {
        None
    } else {
        listen::model(ask.model.as_deref())
    };
    if let (None, None, Some(m)) = (&ask.file, &model, &ask.model) {
        die_hint(
            format!("the speech model {m:?} is not here"),
            format!("ffmpeg-skill setup speech --model {m}"),
        );
    }
    if src.sound {
        let on = json!({"model": model.as_ref().map(|m| &m.0), "language": ask.language});
        if let Some(h) = cache.get("heard", &on).as_ref().and_then(from_json) {
            out = h;
        } else {
            let pcm = sound::for_the_ear(&src.path);
            let chances = voice::chances(&pcm);
            if let Some(m) = &model {
                let said = listen::hear(&pcm, m, ask.language.as_deref(), told);
                (out.words, out.language, out.from, out.known) =
                    (said.words, said.language, said.from, true);
            }
            out.speech = pace::speech(&pcm, &chances, &out.words);
            cache.put("heard", &on, &to_json(&out));
        }
    }
    if let Some(f) = &ask.file {
        let said = listen::from_file(f, ask.language.as_deref().unwrap_or(""));
        (out.words, out.language, out.from, out.known) =
            (said.words, said.language, said.from, true);
    }
    // a listener that heard nothing knows better than a detector that a tune woke up
    out.speech = match (out.known, out.words.is_empty()) {
        (true, true) => vec![],
        (true, false) => pace::worded(out.speech, &out.words),
        _ => out.speech,
    };
    out.sentences = sentences::sentences(&out.words, &out.language, 20.0);
    out
}

fn to_json(h: &Heard) -> Value {
    json!({
        "language": h.language,
        "from": h.from,
        "known": h.known,
        "words": h.words.iter().map(|w| json!([w.text, few(w.start), few(w.end), few(w.sure as f64)])).collect::<Vec<_>>(),
        "speech": h.speech.iter().map(|s| json!([few(s.0), few(s.1)])).collect::<Vec<_>>(),
    })
}

fn from_json(v: &Value) -> Option<Heard> {
    let pair = |p: &Value| Some((p[0].as_f64()?, p[1].as_f64()?));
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
        speech: v["speech"]
            .as_array()?
            .iter()
            .map(pair)
            .collect::<Option<_>>()?,
        language: v["language"].as_str()?.into(),
        from: v["from"].as_str()?.into(),
        known: v["known"].as_bool()?,
        sentences: vec![],
    })
}

fn seen_to_json(s: &Seen) -> Value {
    let face = |f: &Face| -> Value {
        let mut n = vec![f.score, f.x, f.y, f.w, f.h];
        n.extend(f.marks.iter().flat_map(|m| [m.0, m.1]));
        n.into_iter()
            .map(|v| json!((v as f64 * 1e4).round() / 1e4))
            .collect()
    };
    json!({
        "looks": s.looks.iter().map(|l| json!([few(l.t), l.faces.iter().map(face).collect::<Vec<_>>()])).collect::<Vec<_>>(),
        "cuts": s.cuts.iter().map(|c| few(*c)).collect::<Vec<_>>(),
    })
}

fn seen_from_json(v: &Value) -> Option<Seen> {
    let face = |f: &Value| -> Option<Face> {
        let n: Vec<f32> = f
            .as_array()?
            .iter()
            .map(|x| x.as_f64().map(|x| x as f32))
            .collect::<Option<_>>()?;
        (n.len() == 15).then(|| Face {
            score: n[0],
            x: n[1],
            y: n[2],
            w: n[3],
            h: n[4],
            marks: std::array::from_fn(|i| (n[5 + 2 * i], n[6 + 2 * i])),
        })
    };
    let look = |l: &Value| {
        Some(see::Look {
            t: l[0].as_f64()?,
            faces: l[1].as_array()?.iter().map(face).collect::<Option<_>>()?,
        })
    };
    Some(Seen {
        looks: v["looks"]
            .as_array()?
            .iter()
            .map(look)
            .collect::<Option<_>>()?,
        cuts: v["cuts"]
            .as_array()?
            .iter()
            .map(Value::as_f64)
            .collect::<Option<_>>()?,
    })
}

/// The faces and the cuts in some stretches of the source.
pub fn seen(src: &Source, spans: &[(f64, f64)], cache: &Cache) -> Seen {
    // stretches a few seconds apart are read in one go
    let mut runs: Vec<(f64, f64)> = vec![];
    if src.seconds <= LOOK_AT_ALL {
        runs.push((0.0, src.seconds));
    } else {
        for k in spans {
            match runs.last_mut() {
                Some(r) if k.0 - r.1 < 5.0 => r.1 = k.1,
                _ => runs.push(*k),
            }
        }
    }
    let mut finder: Option<Finder> = None;
    let mut all = Seen::default();
    for (from, to) in runs {
        let on = json!({"from": few(from), "to": few(to), "rate": LOOKS});
        let part = cache
            .get("seen", &on)
            .as_ref()
            .and_then(seen_from_json)
            .unwrap_or_else(|| {
                if finder.is_none() {
                    info("looking for faces ...");
                }
                let s = see::look(
                    finder.get_or_insert_with(Finder::new),
                    &src.path,
                    src.shown,
                    from,
                    to,
                    LOOKS,
                );
                cache.put("seen", &on, &seen_to_json(&s));
                s
            });
        all.looks.extend(part.looks);
        all.cuts.extend(part.cuts);
    }
    all
}

/// Listen, and look at the same time where the source is short enough to look at all of it.
pub fn both(src: &Source, ask: &Ask, cache: &Cache) -> (Heard, Option<Seen>) {
    std::thread::scope(|s| {
        let eyes = (src.seconds <= LOOK_AT_ALL).then(|| s.spawn(|| seen(src, &[], cache)));
        let h = heard(src, ask, cache, |_, _| {});
        (h, eyes.and_then(|e| e.join().ok()))
    })
}
