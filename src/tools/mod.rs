//! The tools, one module each, and their names. One program holds them all: `ffmpeg-skill TOOL ...`,
//! or the program under a tool's own name (a link to it).

pub mod audio;
pub mod background;
pub mod batch;
pub mod broll;
pub mod caption;
pub mod check;
pub mod color;
pub mod crop;
pub mod cropdetect;
pub mod cut;
pub mod deinterlace;
pub mod denoise;
pub mod export;
pub mod fit;
pub mod freeze;
pub mod graphics;
pub mod grid;
pub mod insert;
pub mod join;
pub mod look;
#[path = "loop.rs"]
pub mod loop_;
pub mod loudness;
pub mod metadata;
pub mod multicam;
pub mod overlay;
pub mod pad;
pub mod probe;
pub mod proxy;
pub mod redact;
pub mod render;
pub mod report;
pub mod reverse;
pub mod scenes;
pub mod sequence;
pub mod silence;
pub mod speedramp;
pub mod sphere;
pub mod stabilize;
pub mod straighten;
pub mod sync;
pub mod verify;
pub mod waveform;

/// Every tool and where it starts.
pub const TOOLS: &[(&str, fn())] = &[
    ("audio", audio::main),
    ("background", background::main),
    ("batch", batch::main),
    ("broll", broll::main),
    ("caption", caption::main),
    ("check", check::main),
    ("color", color::main),
    ("crop", crop::main),
    ("cropdetect", cropdetect::main),
    ("cut", cut::main),
    ("deinterlace", deinterlace::main),
    ("denoise", denoise::main),
    ("export", export::main),
    ("fit", fit::main),
    ("freeze", freeze::main),
    ("graphics", graphics::main),
    ("grid", grid::main),
    ("insert", insert::main),
    ("join", join::main),
    ("look", look::main),
    ("loop", loop_::main),
    ("loudness", loudness::main),
    ("metadata", metadata::main),
    ("multicam", multicam::main),
    ("overlay", overlay::main),
    ("pad", pad::main),
    ("probe", probe::main),
    ("proxy", proxy::main),
    ("redact", redact::main),
    ("render", render::main),
    ("report", report::main),
    ("reverse", reverse::main),
    ("scenes", scenes::main),
    ("sequence", sequence::main),
    ("silence", silence::main),
    ("speedramp", speedramp::main),
    ("sphere", sphere::main),
    ("stabilize", stabilize::main),
    ("straighten", straighten::main),
    ("sync", sync::main),
    ("verify", verify::main),
    ("waveform", waveform::main),
];

/// The word this program puts before a tool's name when it starts one itself: read whatever name
/// the program has, so a link named after another tool changes nothing.
pub const BY_NAME: &str = "--tool";

pub fn find(name: &str) -> Option<fn()> {
    TOOLS
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, start)| *start)
}
