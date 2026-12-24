//! What is in the picture over time: the faces and the subtitles it already has, a few times a second,
//! and where one shot ends and the next begins, from one pass over the file. ffmpeg hands the pictures over; the program's own
//! face finder (the `senses` crate) looks at them.

use crate::analysis::{PROBED_VIDEO, seek_args};
use crate::runner::{limit_for, require_tool, stream_child, timed_out};
pub use editing::facts::{Look, Seen};
use senses::faces::{Finder, sizes};
use senses::written::Watcher;

/// How different two pictures are before it is another shot (scdet's own default is 10).
const ANOTHER_SHOT: f64 = 10.0;

/// Between two times of a file, `rate` looks a second. `shown`: the size the picture is shown at.
pub fn look(finder: &Finder, path: &str, shown: (i64, i64), from: f64, to: f64, rate: f64) -> Seen {
    let ((sw, sh), (pw, ph)) = sizes(shown.0, shown.1);
    let from = from.max(0.0);
    let (pre, head) = seek_args(path, from, Some((to - from).max(1.0 / rate)));
    // `head` leaves the pictures on the file's own clock
    let graph = format!(
        "[0:{PROBED_VIDEO}]{head}split[a][b];\
         [a]fps={rate}:start_time={from}:round=down,scale={sw}:{sh}:flags=area,pad={pw}:{ph},format=bgr24[look];\
         [b]scale=w='min(iw,480)':h=-2:flags=fast_bilinear,scdet=threshold={ANOTHER_SHOT},\
         metadata=mode=print:key=lavfi.scd.time[cuts]"
    );
    let mut cmd: Vec<String> = [
        &require_tool("ffmpeg"),
        "-hide_banner",
        "-loglevel",
        "info",
        "-nostats",
    ]
    .map(String::from)
    .to_vec();
    cmd.push("-nostdin".into());
    cmd.extend(pre);
    cmd.extend(
        [
            "-i",
            path,
            "-filter_complex",
            &graph,
            "-map",
            "[look]",
            "-f",
            "rawvideo",
            "-",
            "-map",
            "[cuts]",
            "-f",
            "null",
            "-",
        ]
        .map(String::from),
    );
    let mut seen = Seen::default();
    let (kx, ky) = (pw as f32 / sw as f32, ph as f32 / sh as f32);
    let limit = limit_for(&cmd);
    let mut watcher = Watcher::new(sw, sh);
    let mut grey = vec![0u8; sw * sh];
    let ran = stream_child(&cmd, pw * ph * 3, limit, |picture| {
        for (g, p) in grey.chunks_exact_mut(sw).zip(picture.chunks_exact(pw * 3)) {
            for (g, c) in g.iter_mut().zip(p.as_chunks::<3>().0) {
                *g = ((29 * c[0] as u32 + 150 * c[1] as u32 + 77 * c[2] as u32) >> 8) as u8;
            }
        }
        watcher.look(&grey);
        let mut faces = finder.faces(&picture, pw, ph);
        for f in &mut faces {
            // from parts of the padded picture to parts of the picture itself
            (f.x, f.w) = (f.x * kx, f.w * kx);
            (f.y, f.h) = (f.y * ky, f.h * ky);
            for m in &mut f.marks {
                *m = (m.0 * kx, m.1 * ky);
            }
        }
        seen.looks.push(Look {
            t: from + seen.looks.len() as f64 / rate,
            faces,
        });
        true
    });
    let Some(ran) = ran else {
        timed_out(&cmd, limit.unwrap_or(0.0));
    };
    seen.cuts = ran
        .stderr
        .lines()
        .filter_map(|l| {
            l.split("lavfi.scd.time=")
                .nth(1)?
                .trim()
                .parse::<f64>()
                .ok()
        })
        .filter(|t| *t > from)
        .collect();
    seen.written = watcher.done();
    seen
}
