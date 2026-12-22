//! `make`: whole jobs in one call. A job looks at and listens to the source, decides what an editor
//! would, does all of it in one encode, and checks what it made.

pub(crate) mod cache;
pub(crate) mod captions;
pub(crate) mod checks;
pub(crate) mod facts;
pub(crate) mod graph;
pub(crate) mod level;
pub(crate) mod listen;
pub mod page;
mod picture;
pub(crate) mod render;
mod server;
mod short;
pub(crate) mod sound;
pub(crate) mod source;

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

/// `talk_short.mp4` for `talk.mov`.
pub fn output_for(input: &str, edit: &editing::edit::Edit) -> String {
    let suffix = match edit.frame_name() {
        "9:16" => "short".to_string(),
        f => f.replace(':', "x"),
    };
    format!("{}_{suffix}.mp4", ffskill::captions::splitext_root(input))
}

#[cfg(test)]
mod tests {
    use editing::edit::Edit;

    #[test]
    fn a_clip_is_named_after_its_source_and_its_shape() {
        let e = Edit {
            frame: Some("1:1".into()),
            ..Edit::default()
        };
        assert_eq!(super::output_for("a/talk.mov", &e), "a/talk_1x1.mp4");
        assert_eq!(
            super::output_for("talk.mov", &Edit::default()),
            "talk_short.mp4"
        );
    }
}
