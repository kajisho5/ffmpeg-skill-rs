//! What somebody wants done with a source, as small as it can be written: everything not said is as
//! an editor would do it. An agent gives it as options, a person as presses in the review page; both
//! end up here, and a file of it (`--edit`) makes the same clip again.

use ffskill::captions::splitext_root;
use ffskill::platforms::{self, Safe};
use senses::letters::Ink;
use senses::sentences;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;

/// A frame, by the shape people call it.
pub const FRAMES: &[(&str, (u32, u32))] = &[
    ("9:16", (1080, 1920)),
    ("4:5", (1080, 1350)),
    ("1:1", (1080, 1080)),
    ("16:9", (1920, 1080)),
];
/// Where a clip goes: its frame and the most seconds it may have there.
pub const PLACES: &[(&str, &str, f64)] = &[
    ("shorts", "9:16", 180.0),
    ("reels", "9:16", 180.0),
    ("tiktok", "9:16", 600.0),
    ("x", "1:1", 140.0),
    ("linkedin", "1:1", 600.0),
    ("youtube", "16:9", 43200.0),
];
pub const STYLES: &[&str] = &["bold", "box"];

#[derive(Clone, Debug, PartialEq)]
pub struct Edit {
    pub place: String,
    pub frame: Option<String>,
    pub most: Option<f64>,
    /// The sentences to keep, numbered from 1; None is all of them.
    pub keep: Option<Vec<usize>>,
    /// Words taken out, first and last, numbered from 0.
    pub cut: Vec<(usize, usize)>,
    /// What a word should have been. Empty: it is said but not written.
    pub fix: BTreeMap<usize, String>,
    pub pauses: bool,
    pub captions: bool,
    pub style: String,
    pub accent: Option<String>,
    /// Height of the captions' middle, 0 the top and 1 the bottom; None finds a free place.
    pub captions_at: Option<f64>,
    pub title: Option<String>,
    pub title_at: Option<f64>,
    /// Where the frame was put by hand: from and to in source seconds, and its middle.
    pub look_at: Vec<(f64, f64, f64)>,
    /// Whom to follow: a moment of the source, and about where that person stands then. It holds for
    /// the whole shot.
    pub follow: Vec<(f64, f64)>,
    pub lufs: f64,
}

impl Default for Edit {
    fn default() -> Self {
        Edit {
            place: "shorts".into(),
            frame: None,
            most: None,
            keep: None,
            cut: vec![],
            fix: BTreeMap::new(),
            pauses: false,
            captions: true,
            style: "bold".into(),
            accent: None,
            captions_at: None,
            title: None,
            title_at: None,
            look_at: vec![],
            follow: vec![],
            lufs: -14.0,
        }
    }
}

fn one_of(what: &str, got: &str, all: &[&str]) -> Result<(), String> {
    if all.contains(&got) {
        return Ok(());
    }
    Err(format!("{what} {got:?} is not one of {}", all.join(", ")))
}

impl Edit {
    pub fn frame_name(&self) -> &str {
        self.frame
            .as_deref()
            .or_else(|| PLACES.iter().find(|p| p.0 == self.place).map(|p| p.1))
            .unwrap_or("9:16")
    }

    pub fn size(&self) -> (u32, u32) {
        let name = self.frame_name();
        FRAMES
            .iter()
            .find(|f| f.0 == name)
            .map_or((1080, 1920), |f| f.1)
    }

    pub fn most(&self) -> f64 {
        self.most
            .or_else(|| PLACES.iter().find(|p| p.0 == self.place).map(|p| p.2))
            .unwrap_or(180.0)
    }

    /// What the app draws over the picture.
    pub fn safe(&self) -> Safe {
        let edges = |v: f64| Safe {
            top: v,
            bottom: v,
            left: v,
            right: v,
        };
        if self.frame_name() != "9:16" {
            return edges(0.05);
        }
        platforms::frame_and_safe(&self.place).map_or(edges(0.15), |f| f.1)
    }

    pub fn accent(&self) -> Option<Ink> {
        self.accent.as_deref().and_then(Ink::hex)
    }

    /// What is wrong with it, before anything is done. `sentences` and `words`: how many there are.
    pub fn check(&self, sentences: usize, words: usize) -> Result<(), String> {
        one_of(
            "the place",
            &self.place,
            &PLACES.iter().map(|p| p.0).collect::<Vec<_>>(),
        )?;
        if let Some(f) = &self.frame {
            one_of(
                "the frame",
                f,
                &FRAMES.iter().map(|f| f.0).collect::<Vec<_>>(),
            )?;
        }
        one_of("the style", &self.style, STYLES)?;
        if let Some(a) = &self.accent
            && Ink::hex(a).is_none()
        {
            return Err(format!("the colour {a:?} is not written like #ffd60a"));
        }
        if let Some(k) = &self.keep {
            if k.is_empty() {
                return Err("no sentence is left".into());
            }
            if let Some(n) = k.iter().find(|n| **n < 1 || **n > sentences) {
                return Err(format!(
                    "there is no sentence {n}: they are numbered 1 to {sentences}"
                ));
            }
        }
        if let Some(c) = self.cut.iter().find(|c| c.0 > c.1 || c.1 >= words) {
            return Err(format!(
                "there are no words {} to {}: there are {words}, counted from 0",
                c.0, c.1
            ));
        }
        if let Some(n) = self.fix.keys().find(|n| **n >= words) {
            return Err(format!(
                "there is no word {n}: there are {words}, counted from 0"
            ));
        }
        for (what, v) in [
            ("captions_at", self.captions_at),
            ("title_at", self.title_at),
        ] {
            if v.is_some_and(|v| !(0.0..=1.0).contains(&v)) {
                return Err(format!("{what} is a height from 0 (top) to 1 (bottom)"));
            }
        }
        if !(-30.0..=-5.0).contains(&self.lufs) {
            return Err(format!(
                "{} LUFS is not a loudness to deliver; the apps play at -14",
                self.lufs
            ));
        }
        if self.most.is_some_and(|m| !(1.0..=43200.0).contains(&m)) {
            return Err("the most seconds a clip may have is at least 1".into());
        }
        if self
            .look_at
            .iter()
            .any(|l| l.1 <= l.0 || !(0.0..=1.0).contains(&l.2))
        {
            return Err(
                "look_at is [from, to, middle]: two times in the source and a place from 0 to 1"
                    .into(),
            );
        }
        if self.follow.iter().any(|f| !(0.0..=1.0).contains(&f.1)) {
            return Err(
                "follow is [time, place]: a moment of the source and a place from 0 to 1".into(),
            );
        }
        Ok(())
    }

    /// Only what differs from what would be done anyway.
    pub fn to_json(&self) -> Value {
        let plain = Edit::default();
        let mut m = Map::new();
        let mut put = |k: &str, differs: bool, v: Value| {
            if differs {
                m.insert(k.into(), v);
            }
        };
        put("for", self.place != plain.place, json!(self.place));
        put("frame", self.frame.is_some(), json!(self.frame));
        put("max_seconds", self.most.is_some(), json!(self.most));
        put("keep", self.keep.is_some(), json!(self.keep));
        put("cut_words", !self.cut.is_empty(), json!(self.cut));
        put(
            "fix_words",
            !self.fix.is_empty(),
            json!(
                self.fix
                    .iter()
                    .map(|(k, v)| (k.to_string(), json!(v)))
                    .collect::<Map<_, _>>()
            ),
        );
        put("pauses", self.pauses, json!(true));
        put("captions", !self.captions, json!(false));
        put("style", self.style != plain.style, json!(self.style));
        put("accent", self.accent.is_some(), json!(self.accent));
        put(
            "captions_at",
            self.captions_at.is_some(),
            json!(self.captions_at),
        );
        put("title", self.title.is_some(), json!(self.title));
        put("title_at", self.title_at.is_some(), json!(self.title_at));
        put("look_at", !self.look_at.is_empty(), json!(self.look_at));
        put("follow", !self.follow.is_empty(), json!(self.follow));
        put("lufs", self.lufs != plain.lufs, json!(self.lufs));
        Value::Object(m)
    }

    /// Read what [`Edit::to_json`] writes. A key it does not know is refused: it would be a wish
    /// nobody hears.
    pub fn from_json(v: &Value) -> Result<Edit, String> {
        let mut e = Edit::default();
        let all = v.as_object().ok_or("an edit is a JSON object")?;
        for (k, v) in all {
            let wrong = || format!("{k} cannot be {v}");
            let text = || v.as_str().map(String::from).ok_or_else(wrong);
            let number = || v.as_f64().ok_or_else(wrong);
            let yes = || v.as_bool().ok_or_else(wrong);
            let empty = v.is_null() || v.as_str() == Some("");
            match k.as_str() {
                "source" | "job" => {}
                _ if empty => {}
                "for" => e.place = text()?,
                "frame" => e.frame = Some(text()?),
                "max_seconds" => e.most = Some(number()?),
                "keep" => {
                    let list = match v {
                        Value::String(s) => sentences::numbers(s, usize::MAX)?,
                        _ => whole_numbers(v).ok_or_else(wrong)?,
                    };
                    e.keep = Some(list);
                }
                "cut_words" => {
                    let pair = |p: &Value| match whole_numbers(p)?[..] {
                        [a, b] => Some((a, b)),
                        _ => None,
                    };
                    e.cut = v
                        .as_array()
                        .and_then(|a| a.iter().map(pair).collect())
                        .ok_or_else(wrong)?;
                }
                "fix_words" => {
                    let one = |(k, v): (&String, &Value)| {
                        Some((k.parse().ok()?, v.as_str()?.to_string()))
                    };
                    e.fix = v
                        .as_object()
                        .and_then(|m| m.iter().map(one).collect())
                        .ok_or_else(wrong)?;
                }
                "pauses" => e.pauses = yes()?,
                "captions" => e.captions = yes()?,
                "style" => e.style = text()?,
                "accent" => e.accent = Some(text()?),
                "captions_at" => e.captions_at = Some(number()?),
                "title" => e.title = Some(text()?),
                "title_at" => e.title_at = Some(number()?),
                "look_at" => {
                    let three = |p: &Value| Some((p[0].as_f64()?, p[1].as_f64()?, p[2].as_f64()?));
                    e.look_at = v
                        .as_array()
                        .and_then(|a| a.iter().map(three).collect())
                        .ok_or_else(wrong)?;
                }
                "follow" => {
                    let two = |p: &Value| Some((p[0].as_f64()?, p[1].as_f64()?));
                    e.follow = v
                        .as_array()
                        .and_then(|a| a.iter().map(two).collect())
                        .ok_or_else(wrong)?;
                }
                "lufs" => e.lufs = number()?,
                _ => {
                    const KNOWN: [&str; 16] = [
                        "for",
                        "frame",
                        "max_seconds",
                        "keep",
                        "cut_words",
                        "fix_words",
                        "pauses",
                        "captions",
                        "style",
                        "accent",
                        "captions_at",
                        "title",
                        "title_at",
                        "look_at",
                        "follow",
                        "lufs",
                    ];
                    let near = ffskill::brand::close_match(k, &KNOWN);
                    return Err(format!(
                        "an edit has no {k:?}{}",
                        near.map_or(String::new(), |n| format!("; did you mean {n:?}?"))
                    ));
                }
            }
        }
        Ok(e)
    }
}

fn whole_numbers(v: &Value) -> Option<Vec<usize>> {
    v.as_array()?
        .iter()
        .map(|n| n.as_u64().map(|n| n as usize))
        .collect()
}

/// `talk_short.mp4` for `talk.mov`.
pub fn output_for(input: &str, edit: &Edit) -> String {
    let suffix = match edit.frame_name() {
        "9:16" => "short".to_string(),
        f => f.replace(':', "x"),
    };
    format!("{}_{suffix}.mp4", splitext_root(input))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_edit_is_written_as_short_as_it_can_be_and_read_back() {
        assert_eq!(Edit::default().to_json(), json!({}));
        let e = Edit {
            keep: Some(vec![1, 2, 5]),
            cut: vec![(3, 4)],
            fix: BTreeMap::from([(7, "FFmpeg".to_string())]),
            title: Some("Three things".into()),
            frame: Some("1:1".into()),
            look_at: vec![(1.0, 2.5, 0.3)],
            ..Edit::default()
        };
        assert_eq!(Edit::from_json(&e.to_json()).unwrap(), e);
        assert_eq!(e.size(), (1080, 1080));
    }

    #[test]
    fn a_wish_nobody_would_hear_is_refused_with_the_near_one() {
        let said = Edit::from_json(&json!({"titel": "x"})).unwrap_err();
        assert!(said.contains("did you mean \"title\""), "{said}");
        assert!(Edit::from_json(&json!({"keep": "all"})).is_err());
        assert_eq!(
            Edit::from_json(&json!({"keep": "1-3,7"})).unwrap().keep,
            Some(vec![1, 2, 3, 7])
        );
    }

    #[test]
    fn numbers_that_do_not_exist_are_named() {
        let e = Edit {
            keep: Some(vec![1, 9]),
            ..Edit::default()
        };
        assert!(e.check(8, 50).unwrap_err().contains("1 to 8"));
        let e = Edit {
            fix: BTreeMap::from([(50, "x".to_string())]),
            ..Edit::default()
        };
        assert!(e.check(8, 50).is_err());
        assert!(Edit::default().check(0, 0).is_ok());
    }

    #[test]
    fn a_place_brings_its_frame_and_its_length() {
        let e = Edit {
            place: "x".into(),
            ..Edit::default()
        };
        assert_eq!((e.size(), e.most()), ((1080, 1080), 140.0));
        assert_eq!(output_for("a/talk.mov", &e), "a/talk_1x1.mp4");
        assert_eq!(output_for("talk.mov", &Edit::default()), "talk_short.mp4");
    }
}
