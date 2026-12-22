//! ffmpeg-skill: every tool in one program. `ffmpeg-skill cut in.mp4 --start 5 --end 10`.

mod edit;
mod make;

use ffskill::tools::{BY_NAME, TOOLS, find};
use std::process::exit;

fn overview() -> String {
    let mut out = String::from(
        "usage: ffmpeg-skill make short talk.mp4\n       ffmpeg-skill TOOL [arguments]\n\n\
         whole jobs in one call:\n  make short   someone talking, as a finished vertical clip\n  review       change it by its words, in the browser\n\ntools:\n",
    );
    let width = TOOLS.iter().map(|(n, _)| n.len()).max().unwrap_or(0) + 2;
    for row in TOOLS.chunks(76 / width) {
        let line: String = row.iter().map(|(n, _)| format!("{n:width$}")).collect();
        out.push_str(&format!("  {}\n", line.trim_end()));
    }
    out.push_str("\n`ffmpeg-skill TOOL --help` lists a tool's options.");
    out
}

fn main() {
    let mut words = vec![];
    for (i, w) in std::env::args_os().enumerate() {
        match w.into_string() {
            Ok(w) => words.push(w),
            Err(w) => {
                eprintln!(
                    "ffmpeg-skill: error: argument {i} is not UTF-8: {}",
                    w.to_string_lossy()
                );
                exit(2);
            }
        }
    }
    let program = if words.is_empty() {
        String::new()
    } else {
        words.remove(0)
    };
    // the program under a tool's own name: a link, or a copy
    let own = ffskill::os::path_stem(&program);
    let name = if words.first().is_some_and(|w| w == BY_NAME) {
        words.remove(0);
        (!words.is_empty()).then(|| words.remove(0))
    } else if find(&own).is_some() {
        Some(own)
    } else {
        (!words.is_empty()).then(|| words.remove(0))
    };
    let Some(name) = name else {
        eprintln!("{}", overview());
        exit(2);
    };
    if matches!(name.as_str(), "-h" | "--help" | "help") {
        println!("{}", overview());
        return;
    }
    let own = |n: &str| match n {
        "edit" => Some(edit::main as fn()),
        "make" => Some(make::main as fn()),
        "review" => Some(make::page::main as fn()),
        _ => None,
    };
    let Some(start) = own(&name).or_else(|| find(&name)) else {
        let near = ffskill::brand::close_match(
            &name,
            &TOOLS
                .iter()
                .map(|(n, _)| *n)
                .chain(["edit", "make", "review"])
                .collect::<Vec<_>>(),
        );
        eprintln!(
            "ffmpeg-skill: error: there is no tool {name:?}{}",
            near.map_or(String::new(), |n| format!("; did you mean {n}?"))
        );
        eprintln!("{}", overview());
        exit(2);
    };
    ffskill::args::set_call(&name, words);
    start();
}
