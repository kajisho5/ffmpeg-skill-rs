//! Pieces of ffmpeg's filter graph that more than one job is built from.

use super::source::Source;
use editing::camera::Move;
use editing::plan::Window;
use ffskill::analysis::square_pixels;
use ffskill::color::hdr_to_sdr_chain;
use ffskill::runner::ffmpeg_filters;
use ffskill::state::note;

/// `between(n,a,b)*value` for each stretch, added up: one flat sum, so its length never makes it too
/// deep for ffmpeg to read.
pub fn sum(parts: impl Iterator<Item = String>) -> String {
    let all: Vec<String> = parts.collect();
    if all.is_empty() {
        "0".into()
    } else {
        all.join("+")
    }
}

pub fn number(v: f64) -> String {
    let t = format!("{v:.4}");
    let t = t.trim_end_matches('0').trim_end_matches('.');
    if t.is_empty() || t == "-0" {
        "0".into()
    } else {
        t.into()
    }
}

/// Where the crop's edge is, in pixels of a picture `long` along the way it moves, as an expression
/// of the frame's number.
pub fn edge(moves: &[Move], long: f64) -> String {
    if moves.iter().all(|m| m.x0 == moves[0].x0 && m.x1 == m.x0) {
        return number((moves[0].x0 * long).round());
    }
    sum(moves.iter().map(|m| {
        let (a, b, last) = (m.x0 * long, m.x1 * long, m.to - 1);
        let on = format!("between(n,{},{last})", m.from);
        if m.x0 == m.x1 || m.to <= m.from + 1 {
            format!("{on}*{}", number(a))
        } else {
            let each = (b - a) / (m.to - m.from) as f64;
            format!("{on}*({}+(n-{})*{each:.6})", number(a), m.from)
        }
    }))
}

/// A picture of square pixels, with the comma that goes before the next filter; empty when it is one.
pub fn squared(src: &Source) -> String {
    match square_pixels(&src.meta["video"]) {
        s if s.is_empty() => s,
        s => format!("{s},"),
    }
}

/// Whether the picture is HDR (PQ or HLG): brighter than a common screen shows.
pub fn is_hdr(src: &Source) -> bool {
    let t = src.meta["video"]["color_transfer"].as_str().unwrap_or("");
    t == "smpte2084" || t == "arib-std-b67"
}

/// HDR made ready for a common screen, with a comma before it; empty for a picture that is.
pub fn dimmed(src: &Source) -> String {
    if !is_hdr(src) {
        return String::new();
    }
    if !ffmpeg_filters().contains("zscale") {
        note(
            "this ffmpeg cannot turn HDR into common colours (it has no zscale filter): they will look pale",
        );
        return ",scale=out_color_matrix=bt709:out_range=tv".into();
    }
    format!(
        ",{}",
        hdr_to_sdr_chain(&src.meta["video"], "hable", 1000.0, 0.0)
    )
}

/// To `w` x `h`. HDR keeps its own colours here; [`dimmed`] comes after it.
pub fn scaled(w: impl std::fmt::Display, h: impl std::fmt::Display, hdr: bool) -> String {
    let colours = if hdr {
        ""
    } else {
        ":out_color_matrix=bt709:out_range=tv"
    };
    format!("scale={w}:{h}:flags=lanczos{colours}")
}

/// To the nearest even number: 4:2:0 pictures have no odd sides.
pub fn even(v: f64) -> f64 {
    ((v / 2.0).round() * 2.0).max(2.0)
}

/// The window of a picture `shown` big as a frame of `w` x `h`.
pub fn framed(shown: (i64, i64), window: &Window, (w, h): (u32, u32), hdr: bool) -> String {
    let (sw, sh) = (shown.0 as f64, shown.1 as f64);
    let (moves, part) = (&window.path.moves, window.part);
    if part > 0.9999 {
        return scaled(w, h, hdr);
    }
    if moves.iter().any(|m| m.x0 != m.x1) {
        // scaled before it is cropped, so a slow move goes by single pixels
        return if window.across {
            let full = even(sw * h as f64 / sh);
            let x = edge(moves, full);
            format!("{},crop={w}:{h}:x='{x}':y=0", scaled(full, h, hdr))
        } else {
            let full = even(sh * w as f64 / sw);
            let y = edge(moves, full);
            format!("{},crop={w}:{h}:x=0:y='{y}'", scaled(w, full, hdr))
        };
    }
    let cut = if window.across {
        let (cw, x) = (even(sw * part), edge(moves, sw));
        format!("crop={cw}:{}:x='{x}':y=0", shown.1 / 2 * 2)
    } else {
        let (ch, y) = (even(sh * part), edge(moves, sh));
        format!("crop={}:{ch}:x=0:y='{y}'", shown.0 / 2 * 2)
    };
    format!("{cut},{}", scaled(w, h, hdr))
}
