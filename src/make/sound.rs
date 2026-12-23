//! The sound of a job: heard once for the words, then cut to the same frames as the picture and
//! brought to its loudness.

use super::level::{self, Sound};
use super::source::Source;
use ffskill::analysis::run_analysis;
use ffskill::runner::{limit_for, require_tool, stream_child, timed_out};
use ffskill::state::die;
use std::io::{BufWriter, Write};

pub const RATE: u64 = 48000;

fn ffmpeg() -> Vec<String> {
    [
        &require_tool("ffmpeg"),
        "-hide_banner",
        "-loglevel",
        "error",
        "-nostdin",
    ]
    .map(String::from)
    .to_vec()
}

/// Samples without a gap from the first wanted one on: holes are filled, what comes before is dropped.
fn steady(at: f64, rate: u64) -> String {
    let shift = if at == 0.0 {
        String::new()
    } else {
        format!("asetpts=PTS{:+.6}/TB,", -at)
    };
    format!("{shift}aresample={rate}:async=1:first_pts=0")
}

/// The first sound track as the ear hears it: 16 kHz, one channel, starting at the file's own zero.
/// `within`: from and to in seconds, and it starts there.
pub fn for_the_ear(src: &Source, within: Option<(f64, f64)>) -> Vec<f32> {
    let mut cmd = ffmpeg();
    let mut at = 0.0;
    if let Some((from, to)) = within {
        let open = src.open_at(from);
        cmd.extend(open.options);
        cmd.extend(["-t".into(), format!("{:.3}", to - from + open.early)]);
        at = open.at;
    }
    let steady = steady(at, 16000);
    cmd.extend(
        [
            "-i", &src.path, "-map", "0:a:0", "-af", &steady, "-ac", "1", "-f", "f32le", "-",
        ]
        .map(String::from),
    );
    let out = run_analysis(cmd, true, false);
    out.raw
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| f32::from_le_bytes(*b))
        .collect()
}

/// Write a sound as a WAV file of 32-bit floats.
pub fn wav(sound: &[[f32; 2]], path: &str) {
    let write = || -> std::io::Result<()> {
        let mut out = BufWriter::new(std::fs::File::create(path)?);
        let bytes = (sound.len() * 8).min(u32::MAX as usize - 44) as u32;
        let mut head = b"RIFF".to_vec();
        head.extend((bytes + 36).to_le_bytes());
        head.extend(b"WAVEfmt ");
        head.extend(16u32.to_le_bytes());
        head.extend([3, 0, 2, 0]);
        head.extend((RATE as u32).to_le_bytes());
        head.extend((RATE as u32 * 8).to_le_bytes());
        head.extend([8, 0, 32, 0]);
        head.extend(b"data");
        head.extend(bytes.to_le_bytes());
        out.write_all(&head)?;
        for f in sound {
            out.write_all(&f[0].to_le_bytes())?;
            out.write_all(&f[1].to_le_bytes())?;
        }
        out.flush()
    };
    write().unwrap_or_else(|e| die(format!("could not write the cut sound: {e}")));
}

fn pairs(raw: &[u8]) -> impl Iterator<Item = [f32; 2]> {
    raw.as_chunks::<8>().0.iter().map(|b| {
        let side = |i: usize| f32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
        [side(0), side(4)]
    })
}

/// The kept pieces of the sound one after the other. `pieces`: the first and last-plus-one sample
/// (at [`RATE`]) of each, in order. Every join fades over 5 ms, so none of them clicks.
pub fn cut(src: &Source, pieces: &[(u64, u64)]) -> Sound {
    const FADE: u64 = RATE / 200;
    let (Some(first), Some(last)) = (pieces.first(), pieces.last()) else {
        return vec![];
    };
    let wanted: u64 = pieces.iter().map(|p| p.1 - p.0).sum();
    // the reading starts a little before the first piece
    let start = first.0.saturating_sub(RATE) as f64 / RATE as f64;
    let from = (start * RATE as f64).round() as u64;
    let mut cmd = ffmpeg();
    let open = src.open_at(start);
    cmd.extend(open.options);
    let long = (last.1 - from) as f64 / RATE as f64 + 1.0 + open.early;
    let steady = steady(open.at, RATE);
    cmd.extend(["-t".into(), format!("{long:.6}")]);
    cmd.extend(
        [
            "-i", &src.path, "-map", "0:a:0", "-af", &steady, "-ac", "2", "-f", "f32le", "-",
        ]
        .map(String::from),
    );
    let limit = limit_for(&cmd);
    let mut out: Sound = Vec::with_capacity(wanted as usize);
    let mut at = from;
    let mut i = 0;
    let ran = stream_child(&cmd, 8 * 4800, limit, |block| {
        for f in pairs(&block) {
            while i < pieces.len() && at >= pieces[i].1 {
                i += 1;
            }
            let Some((a, b)) = pieces.get(i) else {
                return false;
            };
            if at >= *a {
                let rise = if *a == 0 {
                    1.0
                } else {
                    (at - a + 1) as f32 / FADE as f32
                };
                let k = rise.min((b - at) as f32 / FADE as f32).min(1.0);
                out.push([f[0] * k, f[1] * k]);
            }
            at += 1;
        }
        true
    });
    if ran.is_none() {
        timed_out(&cmd, limit.unwrap_or(0.0));
    }
    // a sound track shorter than the picture ends in silence
    out.resize(wanted as usize, [0.0, 0.0]);
    out
}

/// A file as it sounds, through `filters` if any: two channels, 48 kHz.
pub fn played(path: &str, filters: Option<&str>) -> Sound {
    let mut cmd = ffmpeg();
    cmd.extend(["-i", path, "-map", "0:a:0"].map(String::from));
    if let Some(f) = filters {
        cmd.extend(["-af".into(), f.into()]);
    }
    cmd.extend(["-ar", "48000", "-ac", "2", "-f", "f32le", "-"].map(String::from));
    pairs(&run_analysis(cmd, true, false).raw).collect()
}

/// What the delivered track measures.
#[derive(Clone, Copy, Debug)]
pub struct Level {
    pub lufs: f64,
    pub peak: f64,
}

/// Write `sound` as the AAC track that will be delivered, at `lufs` with no peak over `peak` dBTP.
/// Encoding moves peaks, by up to 2 dB on speech, so what is measured, and corrected when it has to
/// be, is the encoded track itself; the clip then holds that track as it is. Also returns the track
/// as it sounds, decoded again. None where there is nothing loud enough to measure.
pub fn deliver(
    sound: &Sound,
    lufs: f64,
    peak: f64,
    work: &str,
    out: &str,
) -> (Option<Level>, Sound) {
    let raw = format!("{work}/cut.wav");
    let encode = |s: &Sound| -> Sound {
        wav(s, &raw);
        let mut cmd = ffmpeg();
        cmd.extend(["-y", "-i", &raw, "-c:a", "aac", "-b:a", "192k", out].map(String::from));
        run_analysis(cmd, true, false);
        played(out, None)
    };
    let Some(before) = level::loudness(sound) else {
        let as_it_is = encode(sound);
        return (None, as_it_is);
    };
    let mut ceiling = peak - 1.0;
    let mut gain = lufs - before;
    for turn in 0.. {
        // a limiter takes a little loudness away; past 12 dB more it only flattens the voice
        let mut ready = level::limited(sound, gain, ceiling);
        for _ in 0..4 {
            let off = level::loudness(&ready).map_or(0.0, |l| lufs - l);
            if off.abs() < 0.1 || gain + off > lufs - before + 12.0 {
                break;
            }
            gain += off;
            ready = level::limited(sound, gain, ceiling);
        }
        let heard = encode(&ready);
        let got = Level {
            lufs: level::loudness(&heard).unwrap_or(-70.0),
            peak: level::true_peak(&heard),
        };
        if got.peak <= peak || turn == 3 {
            return (Some(got), heard);
        }
        ceiling -= got.peak - peak + 0.2;
    }
    unreachable!("the fourth turn returns")
}

/// `sound` for the voice detector: 16 kHz, one channel.
pub fn thinned(sound: &Sound) -> Vec<f32> {
    // three samples become one behind a short low-pass, enough to hear who speaks
    const TAPS: [f32; 9] = [0.02, 0.06, 0.12, 0.18, 0.24, 0.18, 0.12, 0.06, 0.02];
    let n = sound.len();
    (0..n / 3)
        .map(|i| {
            let at = |k: usize| {
                let j = (3 * i + k).saturating_sub(4).min(n - 1);
                (sound[j][0] + sound[j][1]) / 2.0
            };
            TAPS.iter().enumerate().map(|(k, w)| at(k) * w).sum()
        })
        .collect()
}
