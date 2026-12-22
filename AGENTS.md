# For agents working on this repository

This is the Rust port of ffmpeg-skill. `PORTING.md` has the rules, the order and each tool's state.

- The Python version is the reference, at the release `ref:` names in `.github/workflows/ci.yml`. A
  difference is a defect here until shown otherwise. Copy Python's quirks and list them in the PR; fix
  them in ffmpeg-skill first, then port the fix in a PR that also moves `ref:`.
- A mode that cannot be ported faithfully is refused with exit 2 ("not ported to Rust yet") before
  anything is written.
- While working, compare the tool you changed: `python3 tests/compare.py --py REF --rs target/release
  --tool T`. Compare every tool once before the PR, at most three or four at a time.
- CI runs FFmpeg 8. Where Python chooses by FFmpeg version, also compare through a PATH wrapper that
  reports that version; a local 6.1 never takes those paths.
- What differs between Linux, macOS and Windows goes in `src/os.rs`, and so does every path: join, cut
  and compare paths with its functions (`path_join`, `dirname`, `isabs`, ...), never on `'/'`. A text
  file Python writes in text mode is written with `os::write_text`. Without the other systems at
  hand, `cargo check --target x86_64-pc-windows-gnu` and `--target aarch64-apple-darwin` still build.
- Put code only one tool needs in a module of its own, so ports made in parallel merge cleanly.
- Every tool is a module of `src/tools/` listed in `src/tools/mod.rs`; `src/main.rs` runs the one the
  first word names. A tool that starts another tool calls `runner::sibling_tool()`.
- Before a push: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` (also with `--target
  x86_64-pc-windows-gnu` and `aarch64-apple-darwin`), `cargo test`, `cargo build --release`.
