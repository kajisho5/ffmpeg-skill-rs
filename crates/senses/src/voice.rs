//! Whether somebody is speaking, 31 times a second. The model (Silero VAD, `assets/voice`) knows a
//! voice from music, traffic or a fan, which a loudness threshold cannot.

use rten::{Model, ValueOrView};
use rten_tensor::NdTensor;
use rten_tensor::prelude::*;

static MODEL: &[u8] = include_bytes!("../assets/voice/silero-vad-6.3-16k.onnx");
/// Samples one answer covers, at 16 kHz: 32 ms.
pub const STEP: usize = 512;
/// The end of the block before, which the model also hears.
const BEFORE: usize = 64;
/// Blocks given to the model at once.
const AT_ONCE: usize = 2000;

/// The chance that each 32 ms of `pcm` (16 kHz, one channel) holds a voice.
pub fn chances(pcm: &[f32]) -> Vec<f32> {
    let model = Model::load_static_slice(MODEL).expect("the voice model is part of the program");
    let id = |n: &str| model.node_id(n).expect("a name in the voice model");
    let (input, h_in, c_in) = (id("input"), id("h"), id("c"));
    let wanted = [id("speech_probs"), id("hn"), id("cn")];
    let blocks = pcm.len().div_ceil(STEP);
    let sample = |i: isize| -> f32 {
        if i < 0 {
            0.0
        } else {
            pcm.get(i as usize).copied().unwrap_or(0.0)
        }
    };
    let mut h = NdTensor::<f32, 3>::zeros([1, 1, 128]);
    let mut c = NdTensor::<f32, 3>::zeros([1, 1, 128]);
    let mut out = Vec::with_capacity(blocks);
    for from in (0..blocks).step_by(AT_ONCE) {
        let n = AT_ONCE.min(blocks - from);
        let mut data = Vec::with_capacity(n * (STEP + BEFORE));
        for b in from..from + n {
            let start = (b * STEP) as isize - BEFORE as isize;
            data.extend((0..(STEP + BEFORE) as isize).map(|k| sample(start + k)));
        }
        let x = NdTensor::from_data([n, STEP + BEFORE], data);
        let inputs: Vec<(_, ValueOrView)> = vec![
            (input, x.view().into()),
            (h_in, h.view().into()),
            (c_in, c.view().into()),
        ];
        let Ok([p, hn, cn]) = model.run_n(inputs, wanted, None) else {
            // without an answer nothing is called silence
            out.resize(blocks, 1.0);
            return out;
        };
        let p: Result<rten_tensor::Tensor<f32>, _> = p.try_into();
        out.extend(p.map(|t| t.to_vec()).unwrap_or_else(|_| vec![1.0; n]));
        if let (Ok(hn), Ok(cn)) = (hn.try_into(), cn.try_into()) {
            (h, c) = (hn, cn);
        }
    }
    out.truncate(blocks);
    out
}

/// The stretches of speech in seconds. Speech starts where the chance passes one half and ends
/// where it stays under 0.35 for `gap` seconds; what is shorter than `least` is a click.
pub fn spans(chances: &[f32], gap: f64, least: f64) -> Vec<(f64, f64)> {
    let s = STEP as f64 / 16000.0;
    let mut out: Vec<(f64, f64)> = vec![];
    let mut start: Option<usize> = None;
    let mut last = 0;
    for (i, p) in chances.iter().enumerate() {
        match start {
            None if *p >= 0.5 => (start, last) = (Some(i), i),
            Some(_) if *p >= 0.35 => last = i,
            Some(from) if (i - last) as f64 * s > gap => {
                out.push((from as f64 * s, (last + 1) as f64 * s));
                start = None;
            }
            _ => {}
        }
    }
    if let Some(from) = start {
        out.push((from as f64 * s, (last + 1) as f64 * s));
    }
    out.retain(|(a, b)| b - a >= least);
    out
}

/// Which blocks hold a voice for certain: those of every rise above 0.4 that reaches 0.7. A breath or
/// a click passes one half and goes no further.
pub fn sure(chances: &[f32]) -> Vec<bool> {
    let mut out = vec![false; chances.len()];
    let mut i = 0;
    while i < chances.len() {
        if chances[i] < 0.4 {
            i += 1;
            continue;
        }
        let end = chances[i..]
            .iter()
            .position(|p| *p < 0.4)
            .map_or(chances.len(), |n| i + n);
        if chances[i..end].iter().any(|p| *p >= 0.7) {
            out[i..end].fill(true);
        }
        i = end;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silence_and_a_tone_hold_no_voice() {
        let mut pcm = vec![0f32; 32000];
        pcm.extend((0..32000).map(|i| (i as f32 * 0.17).sin() * 0.3));
        let c = chances(&pcm);
        assert_eq!(c.len(), 125);
        assert!(spans(&c, 0.1, 0.1).is_empty(), "{:?}", spans(&c, 0.1, 0.1));
    }

    #[test]
    fn a_breath_is_not_a_voice() {
        let s = sure(&[0.1, 0.5, 0.6, 0.1, 0.45, 0.9, 0.8, 0.2, 0.41]);
        assert_eq!(
            s,
            [false, false, false, false, true, true, true, false, false]
        );
    }

    #[test]
    fn a_short_dip_does_not_end_a_stretch() {
        let mut c = vec![0.9; 20];
        c.extend([0.1; 3]);
        c.extend([0.9; 20]);
        c.extend([0.1; 40]);
        assert_eq!(spans(&c, 0.2, 0.1).len(), 1);
        assert_eq!(spans(&c, 0.05, 0.1).len(), 2);
    }
}
