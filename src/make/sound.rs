//! The sound of a job: heard once for the words, then cut to the same frames as the picture and
//! brought to its loudness.

use ffskill::analysis::run_analysis;
use ffskill::runner::{limit_for, require_tool, stream_child, timed_out};
use ffskill::state::die;
use std::io::{BufWriter, Seek, SeekFrom, Write};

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

/// The whole first sound track as the ear hears it: 16 kHz, one channel, starting at the file's
/// own zero.
pub fn for_the_ear(path: &str) -> Vec<f32> {
    let mut cmd = ffmpeg();
    cmd.extend(
        [
            "-i",
            path,
            "-map",
            "0:a:0",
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
    out.raw
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| f32::from_le_bytes(*b))
        .collect()
}

/// Two-channel sound as a WAV file of 32-bit floats.
struct Wav {
    out: BufWriter<std::fs::File>,
    frames: u64,
}

impl Wav {
    fn new(path: &str) -> std::io::Result<Wav> {
        let mut out = BufWriter::new(std::fs::File::create(path)?);
        out.write_all(&[0; 44])?;
        Ok(Wav { out, frames: 0 })
    }
    fn put(&mut self, frame: [f32; 2]) -> std::io::Result<()> {
        self.frames += 1;
        self.out.write_all(&frame[0].to_le_bytes())?;
        self.out.write_all(&frame[1].to_le_bytes())
    }
    fn finish(mut self) -> std::io::Result<()> {
        let bytes = (self.frames * 8).min(u32::MAX as u64 - 44) as u32;
        self.out.seek(SeekFrom::Start(0))?;
        let mut head = b"RIFF".to_vec();
        head.extend((bytes + 36).to_le_bytes());
        head.extend(b"WAVEfmt ");
        head.extend(16u32.to_le_bytes());
        head.extend(3u16.to_le_bytes());
        head.extend(2u16.to_le_bytes());
        head.extend((RATE as u32).to_le_bytes());
        head.extend((RATE as u32 * 8).to_le_bytes());
        head.extend(8u16.to_le_bytes());
        head.extend(32u16.to_le_bytes());
        head.extend(b"data");
        head.extend(bytes.to_le_bytes());
        self.out.write_all(&head)?;
        self.out.flush()
    }
}

/// Write the kept pieces of the sound one after the other. `pieces`: the first and last-plus-one
/// sample (at [`RATE`]) of each, in order. Every join fades over 5 ms, so none of them clicks.
pub fn cut(path: &str, pieces: &[(u64, u64)], out: &str) {
    const FADE: u64 = RATE / 200;
    let failed = |e: std::io::Error| -> ! { die(format!("could not write the cut sound: {e}")) };
    let mut wav = Wav::new(out).unwrap_or_else(|e| failed(e));
    let (Some(first), Some(last)) = (pieces.first(), pieces.last()) else {
        return;
    };
    // the reading starts a little before the first piece
    let start = first.0.saturating_sub(RATE) as f64 / RATE as f64;
    let from = (start * RATE as f64).round() as u64;
    let mut cmd = ffmpeg();
    if from > 0 {
        cmd.extend(["-ss".into(), format!("{start:.6}")]);
    }
    let long = (last.1 - from) as f64 / RATE as f64 + 1.0;
    cmd.extend(["-t".into(), format!("{long:.6}")]);
    cmd.extend(
        [
            "-i",
            path,
            "-map",
            "0:a:0",
            "-af",
            "aresample=48000:async=1:first_pts=0",
            "-ac",
            "2",
            "-f",
            "f32le",
            "-",
        ]
        .map(String::from),
    );
    let limit = limit_for(&cmd);
    let mut at = from;
    let mut i = 0;
    let mut trouble = None;
    let ran = stream_child(&cmd, 8 * 4800, limit, |block| {
        for f in block.as_chunks::<8>().0 {
            while i < pieces.len() && at >= pieces[i].1 {
                i += 1;
            }
            let Some((a, b)) = pieces.get(i) else {
                return false;
            };
            if at >= *a {
                let edge = |far: u64, is_end: bool| {
                    if is_end {
                        1.0
                    } else {
                        ((far + 1) as f32 / FADE as f32).min(1.0)
                    }
                };
                let k = edge(at - a, i == 0 && *a == 0) * edge(b - 1 - at, false);
                let side = |j: usize| f32::from_le_bytes([f[j], f[j + 1], f[j + 2], f[j + 3]]) * k;
                if let Err(e) = wav.put([side(0), side(4)]) {
                    trouble = Some(e);
                    return false;
                }
            }
            at += 1;
        }
        true
    });
    if ran.is_none() {
        timed_out(&cmd, limit.unwrap_or(0.0));
    }
    if let Some(e) = trouble {
        failed(e);
    }
    // a sound track shorter than the picture ends in silence
    let wanted: u64 = pieces.iter().map(|p| p.1 - p.0).sum();
    while wav.frames < wanted {
        if let Err(e) = wav.put([0.0, 0.0]) {
            failed(e);
        }
    }
    wav.finish().unwrap_or_else(|e| failed(e));
}

/// Integrated loudness (LUFS) and true peak (dBTP) of a file's first sound track through `chain`.
/// None where there is nothing loud enough to measure.
pub fn loudness(path: &str, chain: &str) -> Option<(f64, f64)> {
    let mut cmd = ffmpeg();
    cmd[3] = "info".into();
    let after = if chain.is_empty() {
        String::new()
    } else {
        format!("{chain},")
    };
    cmd.extend(
        [
            "-nostats",
            "-i",
            path,
            "-map",
            "0:a:0",
            "-af",
            &format!("{after}ebur128=peak=true:framelog=quiet"),
            "-f",
            "null",
            "-",
        ]
        .map(String::from),
    );
    let out = run_analysis(cmd, false, false);
    let text = out.stderr.rsplit("Summary:").next()?.to_string();
    let number = |key: &str| -> Option<f64> {
        text.lines()
            .find_map(|l| l.trim().strip_prefix(key))?
            .split_whitespace()
            .next()?
            .parse()
            .ok()
    };
    let (i, peak) = (number("I:")?, number("Peak:")?);
    (i > -69.0 && peak.is_finite()).then_some((i, peak))
}

/// Write `path` as the AAC track that will be delivered, at `lufs` with no peak over `peak` dBTP, and
/// say what it measures. Encoding moves peaks, by up to 2 dB on speech, so what is measured and
/// corrected is the encoded track itself; the picture is then encoded beside it once.
/// None where there is nothing loud enough to measure: the sound is written as it is.
pub fn deliver(path: &str, lufs: f64, peak: f64, out: &str) -> Option<(f64, f64)> {
    let write = |chain: &str| {
        let mut cmd = ffmpeg();
        cmd.extend(
            [
                "-y", "-i", path, "-map", "0:a:0", "-af", chain, "-c:a", "aac", "-b:a", "192k",
                "-ar", "48000", out,
            ]
            .map(String::from),
        );
        run_analysis(cmd, true, false);
    };
    let Some((i, p)) = loudness(path, "") else {
        write("anull");
        return None;
    };
    let (mut gain, mut ceiling) = (lufs - i, peak - 0.3);
    let mut got = (i, p);
    for _ in 0..6 {
        let limit = 10f64.powf(ceiling / 20.0);
        // limited at four times the rate, so a peak between two samples is caught too
        write(&if p + gain <= ceiling {
            format!("volume={gain:.2}dB")
        } else {
            format!(
                "volume={gain:.2}dB,aresample=192000,alimiter=limit={limit:.5}:attack=4:release=60:level=false,aresample={RATE}"
            )
        });
        let Some(now) = loudness(out, "") else {
            break;
        };
        got = now;
        let (off, over) = (lufs - now.0, now.1 - peak);
        if off.abs() <= 0.2 && over <= 0.0 {
            break;
        }
        // a limiter takes a little loudness away; past 12 dB more it only flattens the voice
        gain = (gain + off).min(lufs - i + 12.0);
        if over > 0.0 {
            ceiling -= over + 0.1;
        }
    }
    Some(got)
}
