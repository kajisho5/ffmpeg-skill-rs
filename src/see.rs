//! What is in the picture over time: the faces and the subtitles it already has, a few times a second,
//! and where one shot ends and the next begins, from one pass over the file. ffmpeg hands the pictures over; the program's own
//! face finder (the `senses` crate) looks at them.

use crate::analysis::{PROBED_VIDEO, seek_args};
use crate::runner::{limit_for, require_tool, stream_child, timed_out};
pub use editing::facts::{Look, Seen};
use senses::faces::{Face, Finder, sizes};
use senses::written::Watcher;
use std::sync::{Mutex, mpsc};

/// How different two pictures are before it is another shot (scdet's own default is 10).
const ANOTHER_SHOT: f64 = 10.0;
/// Pictures that are looked at at the same time, at most.
const EYES: usize = 8;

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
    // a face in one picture does not depend on the picture before it, so as many are looked at as there
    // are cores; only the subtitles are followed from one picture to the next
    let eyes = std::thread::available_parallelism().map_or(1, |n| n.get().min(EYES));
    let (hand, pictures) = mpsc::sync_channel::<(usize, Vec<u8>)>(eyes);
    let pictures = Mutex::new(pictures);
    let mut found: Vec<(usize, Vec<Face>)> = vec![];
    let ran = std::thread::scope(|s| {
        let looking = || {
            let eye = finder.eye();
            let mut own = vec![];
            let next = || pictures.lock().ok()?.recv().ok();
            while let Some((i, picture)) = next() {
                own.push((i, eye.faces(&picture, pw, ph)));
            }
            own
        };
        let looking: Vec<_> = (0..eyes).map(|_| s.spawn(looking)).collect();
        let mut n = 0;
        let ran = stream_child(&cmd, pw * ph * 3, limit, |picture| {
            for (g, p) in grey.chunks_exact_mut(sw).zip(picture.chunks_exact(pw * 3)) {
                for (g, c) in g.iter_mut().zip(p.as_chunks::<3>().0) {
                    *g = ((29 * c[0] as u32 + 150 * c[1] as u32 + 77 * c[2] as u32) >> 8) as u8;
                }
            }
            watcher.look(&grey);
            n += 1;
            hand.send((n - 1, picture)).is_ok()
        });
        drop(hand);
        for l in looking {
            found.extend(l.join().unwrap_or_default());
        }
        ran
    });
    found.sort_by_key(|f| f.0);
    for (i, mut faces) in found {
        for f in &mut faces {
            // from parts of the padded picture to parts of the picture itself
            (f.x, f.w) = (f.x * kx, f.w * kx);
            (f.y, f.h) = (f.y * ky, f.h * ky);
            for m in &mut f.marks {
                *m = (m.0 * kx, m.1 * ky);
            }
        }
        let t = from + i as f64 / rate;
        seen.looks.push(Look { t, faces });
    }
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
