//! The sound of what is made: the used stretches one after the other, another file's sound instead or
//! music under it, louder or quieter, faded. It is worked out sample by sample here and encoded once.

use super::wish::Wish;
use super::work::Work;
use crate::make::level::{self, Sound};
use crate::make::sound::{RATE, cut, played, thinned, wav};
use crate::make::source::Source;
use ffskill::decision::atempo_chain;
use ffskill::state::{die_hint, note};
use senses::voice;

/// How far music stays under a voice, and under the rest of the sound, in dB.
const UNDER_VOICE: f64 = 19.0;
const UNDER_REST: f64 = 9.0;

fn samples(seconds: f64) -> u64 {
    (seconds * RATE as f64).round().max(0.0) as u64
}

fn silence(n: u64) -> Sound {
    vec![[0.0; 2]; n as usize]
}

/// Another file's sound from its beginning, `n` samples of it. `again`: from the start once more when
/// it is shorter; otherwise silence follows.
fn other(path: &str, n: u64, again: bool, flag: &str) -> Sound {
    let src = Source::any(path);
    if !src.sound {
        die_hint(
            format!("{flag} {path}: there is no sound in it"),
            "ffmpeg-skill probe FILE shows what is",
        );
    }
    let long = samples(src.seconds).max(1);
    if !again || long >= n {
        return cut(path, &[(0, n)]);
    }
    let once = cut(path, &[(0, long)]);
    let mut all = Sound::with_capacity(n as usize);
    while (all.len() as u64) < n {
        let left = n as usize - all.len();
        all.extend_from_slice(&once[..left.min(once.len())]);
    }
    all
}

/// `s` played `speed` times as fast at the same pitch.
fn faster(s: &Sound, speed: f64, dir: &str) -> Sound {
    let raw = format!("{dir}/speed.wav");
    wav(s, &raw);
    played(&raw, Some(&atempo_chain(speed, RATE as i64)))
}

/// Music under `s`: quieter while somebody speaks, a little louder where nobody does.
fn under(s: &mut Sound, music: &Sound) {
    let Some(loud) = level::loudness(music) else {
        note("the music is silent");
        return;
    };
    let voiced = voice::sure(&voice::chances(&thinned(s)));
    // where there is nothing to be heard over, it is as loud as the apps play
    let base = level::loudness(s).unwrap_or(-14.0 + UNDER_REST);
    let gain = |under: f64| base - under - loud;
    let step = voice::STEP * 3;
    // it goes down before the voice comes and takes its time to come back
    let speaks = |i: usize| {
        let block = i / step;
        voiced
            .iter()
            .skip(block.saturating_sub(12))
            .take(22)
            .any(|v| *v)
    };
    let (mut now, n) = (gain(UNDER_REST), s.len());
    for i in 0..n {
        if i % 480 == 0 {
            let goal = gain(if speaks(i) { UNDER_VOICE } else { UNDER_REST });
            now += (goal - now) * if goal < now { 0.06 } else { 0.02 };
        }
        let k = 10f64.powf(now / 20.0) as f32 * ends(i, n, 0.5, 2.0);
        s[i][0] += music[i][0] * k;
        s[i][1] += music[i][1] * k;
    }
}

/// How loud sample `i` of `n` is when the first `rise` and the last `fall` seconds fade.
fn ends(i: usize, n: usize, rise: f64, fall: f64) -> f32 {
    let part = |at: usize, seconds: f64| {
        if seconds > 0.0 {
            (at as f64 / (seconds * RATE as f64)).min(1.0)
        } else {
            1.0
        }
    };
    let k = part(i, rise).min(part(n - 1 - i, fall));
    // equal steps to the ear, not to the meter
    (k * k) as f32
}

/// None: what is made has no sound.
pub fn sound(w: &Wish, work: &Work, dir: &str) -> Option<Sound> {
    let any = work.parts.iter().any(|p| p.src.sound);
    if w.mute || !(any || w.audio.is_some() || w.music.is_some()) {
        return None;
    }
    let total = samples(work.seconds());
    let mut all = if let Some(f) = &w.audio {
        other(f, total, false, "--audio")
    } else {
        let mut all = Sound::with_capacity(total as usize);
        let mut frames = 0;
        for p in &work.parts {
            frames += p.frames;
            // every part ends where its picture does
            let end = samples(work.frame.seconds(frames));
            let long = end - all.len() as u64;
            let s = if p.src.sound {
                let pieces: Vec<(u64, u64)> = p
                    .stretches()
                    .iter()
                    .map(|k| (samples(k.0), samples(k.1)))
                    .collect();
                let s = cut(&p.src.path, &pieces);
                if w.speed == 1.0 {
                    s
                } else {
                    faster(&s, w.speed, dir)
                }
            } else {
                silence(long)
            };
            all.extend(s);
            all.resize(end as usize, [0.0; 2]);
        }
        all
    };
    if let Some(f) = &w.music {
        let music = other(f, total, true, "--music");
        under(&mut all, &music);
    }
    if w.fade != (0.0, 0.0) {
        let n = all.len();
        for (i, f) in all.iter_mut().enumerate() {
            let k = ends(i, n, w.fade.0, w.fade.1);
            *f = [f[0] * k, f[1] * k];
        }
    }
    let loud = 10f64.powf(w.gain / 20.0) as f32;
    let over = w.gain > 0.0 || w.music.is_some();
    if over && w.lufs.is_none() && level::true_peak(&all) + w.gain > -1.0 {
        // what would be cut off is held down
        all = level::limited(&all, w.gain, -1.0);
        note("the loudest moments were held at -1 dBTP so they do not distort");
    } else if w.gain != 0.0 {
        for f in &mut all {
            *f = [f[0] * loud, f[1] * loud];
        }
    }
    Some(all)
}
