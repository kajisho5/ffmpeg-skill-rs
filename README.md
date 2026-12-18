# ffmpeg-skill-rs

A Rust port of [ffmpeg-skill](https://github.com/kajisho5/ffmpeg-skill)'s tools, one tool at a time. `PORTING.md` has the plan and where every tool stands.

The Python version is the reference. `tests/compare.py` runs both versions on the same inputs and
a tool counts as ported only when every case agrees: whether the call succeeds, the error's kind
when it fails, and the written file's packets, measured length and notes when it succeeds. CI runs
it against ffmpeg-skill's `main` on every pull request.

| Tool | Ported | Cases agreeing |
|---|---|---|
| `cut` | the stream copy of one `--start`/`--end` span (see the top of `src/bin/cut.rs` for what is not yet) | 21 of 21 |
| `probe` | everything but `--analyze` and `--keyframes-near` (refused as not ported); stdout compared byte for byte | 35 of 35 |

## Why

A first trial (2026-12-18) measured what a port changes on `cut`, with both versions making the
same 15 ffmpeg/ffprobe calls on a 2.5 s copy of a 1080p clip:

- **Time**: about 0.2 s less per call, Python's own start-up and work; everything else is ffmpeg.
  `probe`, where the work is one ffprobe call, goes from 0.20 s to 0.07 s (median of 20).
- **Output**: byte-identical MP4.
- **Defects**: the port's first version reported a 0.01 s cut as completed and verified (it wrote
  0.134 s), ran ffmpeg before refusing a `.txt` output, and gave no hint for a misspelt flag. Each
  was fixed by reading what the Python version already does. The comparison is what finds them.

## Build and compare

```sh
cargo build --release
python3 tests/compare.py --py ../ffmpeg-skill --rs target/release
```

Needs `ffmpeg` and `ffprobe` on `PATH`, and an ffmpeg-skill checkout for `--py`.
