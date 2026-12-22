//! The file a job works on.

use editing::facts::Clip;
use ffskill::analysis::{display_size, is_still_input};
use ffskill::decision::fps_value;
use ffskill::probe::{Role, probe};
use ffskill::state::die;
use serde_json::Value;

pub struct Source {
    pub path: String,
    pub meta: Value,
    pub clip: Clip,
    pub sound: bool,
    /// One picture that does not move.
    pub still: bool,
}

impl std::ops::Deref for Source {
    type Target = Clip;
    fn deref(&self) -> &Clip {
        &self.clip
    }
}

impl Source {
    /// Anything ffmpeg reads: a video, a picture or a sound (whose picture is 0 x 0).
    pub fn any(path: &str) -> Source {
        let meta = probe(path, Role::Input);
        let v = &meta["video"];
        let seconds = meta["duration"].as_f64().or(v["duration"].as_f64());
        let clip = Clip {
            shown: if v.is_null() { (0, 0) } else { display_size(v) },
            rate: if v.is_null() { (30, 1) } else { rate_of(v) },
            seconds: seconds.unwrap_or(0.0),
        };
        Source {
            path: path.into(),
            clip,
            sound: !meta["audio"].is_null(),
            still: is_still_input(&meta),
            meta,
        }
    }

    /// A video long and large enough to make a clip of.
    pub fn open(path: &str) -> Source {
        let meta = probe(path, Role::Input);
        let v = &meta["video"];
        if v.is_null() {
            die("this file has no picture; make needs a video");
        }
        let shown = display_size(v);
        let seconds = meta["duration"]
            .as_f64()
            .or(v["duration"].as_f64())
            .unwrap_or(0.0);
        if shown.0 < 16 || shown.1 < 16 || seconds < 0.5 {
            die(format!(
                "there is not enough here to make a clip of: {}x{}, {seconds:.2} s",
                shown.0, shown.1
            ));
        }
        let (rate, sound) = (rate_of(v), !meta["audio"].is_null());
        Source {
            path: path.into(),
            clip: Clip {
                shown,
                rate,
                seconds,
            },
            sound,
            still: false,
            meta,
        }
    }
}

/// The source's own frame rate as a fraction, 60 at most, a round one when the source's wavers.
fn rate_of(v: &Value) -> (u32, u32) {
    let fps = v["fps"].as_f64().filter(|f| *f > 1.0).unwrap_or(30.0);
    let read = |k: &str| {
        let t = v[k].as_str()?;
        let (n, d) = t.split_once('/')?;
        let (n, d): (u32, u32) = (n.parse().ok()?, d.parse().ok()?);
        (d > 0 && n > 0).then_some((n, d))
    };
    let wavers = v["variable_frame_rate_suspected"] == true;
    if !wavers
        && let Some((n, d)) = read("r_frame_rate").or_else(|| read("avg_frame_rate"))
        && (n as f64 / d as f64 - fps).abs() < 0.01
        && fps <= 60.01
    {
        return (n, d);
    }
    let off = |r: &(u32, u32)| (r.0 as f64 / r.1 as f64 - fps.min(60.0)).abs();
    let near = |rates: &[(u32, u32)], most: f64| {
        rates
            .iter()
            .copied()
            .filter(|r| off(r) < most)
            .min_by(|a, b| off(a).total_cmp(&off(b)))
    };
    near(&[(24000, 1001), (30000, 1001), (60000, 1001)], 0.015)
        // a phone's 29.6 on average is 30 with frames missing
        .or_else(|| near(&[(24, 1), (25, 1), (30, 1), (50, 1), (60, 1)], 1.6))
        .or_else(|| {
            let (n, d) = fps_value(&format!("{}", fps.min(60.0))).ok()?.exact?;
            Some((u32::try_from(n).ok()?, u32::try_from(d).ok()?))
        })
        .unwrap_or((30, 1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_rate_is_the_sources_own_or_the_round_one_it_means() {
        let v = |fps: f64, r: &str, wavers: bool| json!({"fps": fps, "r_frame_rate": r, "avg_frame_rate": r, "variable_frame_rate_suspected": wavers});
        assert_eq!(rate_of(&v(29.97003, "30000/1001", false)), (30000, 1001));
        assert_eq!(rate_of(&v(29.6, "120/1", true)), (30, 1));
        assert_eq!(rate_of(&v(120.0, "120/1", false)), (60, 1));
        assert_eq!(rate_of(&v(12.5, "25/2", false)), (25, 2));
    }
}
