//! `make`: whole jobs in one call. A job looks at and listens to the source, decides what an editor
//! would, does all of it in one encode, and checks what it made.

mod cache;
mod captions;
mod checks;
mod edit;
mod facts;
mod level;
mod listen;
pub mod page;
mod picture;
mod plan;
mod render;
mod server;
mod short;
mod sound;
mod source;

use ffskill::args::{argv, set_call, usage_error};

const JOBS: &[(&str, &str)] = &[(
    "short",
    "someone talking, as a vertical clip: pauses out, the face kept in the frame, captions on the words, loudness set",
)];

pub fn main() {
    let mut words = argv();
    let job = (!words.is_empty()).then(|| words.remove(0));
    let list = || {
        let mut t = String::from("usage: ffmpeg-skill make JOB INPUT [options]\n\njobs:\n");
        for (n, what) in JOBS {
            t.push_str(&format!("  {n:8} {what}\n"));
        }
        t.push_str("\n`ffmpeg-skill make JOB --help` lists a job's options.");
        t
    };
    match job.as_deref() {
        Some("short") => {
            set_call("make short", words);
            short::main();
        }
        Some("-h" | "--help") => println!("{}", list()),
        None => {
            eprintln!("{}", list());
            std::process::exit(2);
        }
        Some(other) => {
            let near =
                ffskill::brand::close_match(other, &JOBS.iter().map(|j| j.0).collect::<Vec<_>>());
            usage_error(
                "make",
                &format!(
                    "there is no job {other:?}{}",
                    near.map_or(String::new(), |n| format!("; did you mean {n}?"))
                ),
            );
        }
    }
}
