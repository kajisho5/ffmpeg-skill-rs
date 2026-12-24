# ffmpeg-skill-rs

A Rust port of [ffmpeg-skill](https://github.com/kajisho5/ffmpeg-skill)'s tools, one tool at a time. `PORTING.md` has the plan and where every tool stands.

The Python version is the reference. `tests/compare.py` runs both versions on the same inputs and
a tool counts as ported only when every case agrees: whether the call succeeds, the error's kind
when it fails, and the written file's packets, measured length and notes when it succeeds. CI runs
it against a fixed ffmpeg-skill release on every pull request: every case on Linux, a sample on macOS
and Windows.

| Tool | Ported | Cases agreeing |
|---|---|---|
| `cut` | the stream copy of one `--start`/`--end` span (see the top of `src/tools/cut.rs` for what is not yet) | 21 of 21 |
| `probe` | everything but `--analyze` and `--keyframes-near` (refused as not ported); stdout compared byte for byte | 35 of 35 |
| `deinterlace` | everything but `--plan` and `--hw` (refused as not ported); the result or failure document, stderr's wrote/error/hint/warning lines, the decoded output and the files left compared | 87 of 87 |
| `denoise` | everything but `--plan` and `--hw` (refused as not ported); compared as `deinterlace` | 99 of 99 |
| `proxy` | everything but `--plan` and `--hw` (refused as not ported); compared as `deinterlace` | 98 of 98 |
| `reverse` | everything but `--plan` and `--hw` (refused as not ported); compared as `deinterlace` | 90 of 90 |
| `pad` | everything but `--plan` and `--hw` (refused as not ported); compared as `deinterlace` | 107 of 107 |
| `straighten` | everything but `--plan` and `--hw` (refused as not ported); compared as `deinterlace` | 98 of 98 |
| `sphere` | everything but `--plan` and `--hw` (refused as not ported); compared as `deinterlace` | 94 of 94 |
| `background` | solid and gradient clips; `--transparent` (the alpha line), `--plan` and `--hw` refused as not ported; compared as `deinterlace` | 37 of 37 |
| `speedramp` | everything but `--plan` and `--hw` (refused as not ported); compared as `deinterlace` | 137 of 137 |
| `freeze` | everything but `--plan` and `--hw` (refused as not ported); compared as `deinterlace` | 128 of 128 |
| `redact` | everything but `--plan` and `--hw` (refused as not ported); compared as `deinterlace` | 131 of 131 |
| `stabilize` | everything but `--plan` and `--hw` (refused as not ported); compared as `deinterlace`, with vid.stab on one OpenMP thread (on several its result depends on their timing, Python against Python too) | 105 of 105 |
| `insert` | everything but `--plan` and `--hw` (refused as not ported); compared as `deinterlace`, on still fixtures | 72 of 72 |
| `cropdetect` | everything but `--plan` (refused as not ported); the result document (or the JSON printed without --json), every stderr line and the files left compared | 47 of 47 |
| `scenes` | everything but `--beats`, `--find`/`--words`/`--nth` and `--plan` (refused as not ported): cuts, highlights and `--edl`, `--shots`, `--audio-peaks`, `--speech`, `--sheet`; compared as `cropdetect`, the sheet and EDL byte for byte | 66 of 66 |
| `check` | everything but `--levels` and `--plan` (refused as not ported); compared as `cropdetect` | 125 of 125 |
| `render` | everything but `--plan`, `--hw` and a stage in a mode its own port refuses (see the top of `src/tools/render.rs`), refused before anything is written; the result or failure document, every stderr line and every file left compared, the cache, the exported timelines and the written projects among them | 362 of 362 |
| `batch` | everything but `--plan`, `--hw` and a step in a mode its own port refuses (see the top of `src/tools/batch.rs`), refused before the first item; what a step may write is bounded to the batch's directories and `FFMPEG_SKILL_ROOTS` as in the reference; compared as `render`, with nothing left outside those directories | 382 of 382 |

The re-encoding tools share a core in the library, ported from ffmpeg-skill's `_common`:
`state` (the run's flags, commands and collector; die/refuse and the failure document), `args`
(argparse's reading of the command line and apply_common()'s checks: shared flags spelled in full,
--timeout's range, every number inside the range its help states, --quality, --codec prores's
container), `probe` (probe(), which the `probe` tool prints too), `runner` (ffmpeg and ffprobe found
and checked, input guards, the output checks before a command runs, the staging of an existing
output, the even-size retry, --timeout, --progress, run_keeping_subtitles()), `decision` (the encoder
line: x264 BT.709, the BT.601/RGB matrix conversion, x265 Main10 for HDR with its HDR10 metadata,
--codec hevc/av1/prores; the VFR conform and the timecode an --fps relabels) and `emit` (the result
document, source_carry and the dropped-track, HDR10 and bit-depth reports, --json-brief, and the
document of a tool with no single output). The analysis tools add `analysis` (run_analysis(): a
measurement under --timeout, recorded only when asked; picture_seek() on the file's clock; the
squared frame of a non-square-pixel picture; mono PCM and its RMS envelope; small grey frames;
scdet's scene cuts; the dry-run skip of a pending input; the guards of a side file a tool writes
itself). The small encoding tools (`reverse`, `pad`, `straighten`, `sphere`, `background`) add
`color` (a `--color` token checked before it reaches a graph, whether a colour has chroma, and
drawn_chain()/rgb_island(): a drawn colour landing in the BT.709 the output is tagged with), the
time grammar (parse_time/time_arg, and the SMPTE hint a failure gets when an hh:mm:ss:ff time reads
past a timecoded source's end),
the frame and sound helpers (stream_starts, av_trim, av_clip_length, frame_durations, tpad_length,
silence_filter, cfr_filter, delivered_rate), with_mapped_chapters()/declare_time_map() (chapters
moved onto the output's clock through an ffmetadata side file written when the command runs),
the BT.709 conversion folded into a -filter_complex, and typed_spellings() (a failure names an
option the way the caller typed it). The retiming and region tools (`speedramp`, `freeze`, `redact`,
`stabilize`, `insert`) add the frame grid (on_frame, grid_at_or_after, the regrid by frame count),
atempo_chain() led by the samples atempo drops, conform_filter(), cfr_at_input() (the conform as the
picture is decoded), overlay_format() and boxblur's chroma radius, line_matrix_filter() and the SDR
line for a still (video_args with `source`), refuse_still(), require_filter(), probed_maps(), a
private temp directory removed when the run ends, and an append option (`--segment`). Where the
reference ends in a traceback (a result with no picture, speedramp's empty segment list) the port
ends the same way: exit 1, no document.

Refused as not ported (exit 2, "... is not ported to Rust yet"): `--plan`, `--hw`, the variables
`FFMPEG_SKILL_ENCODE`, `FFMPEG_SKILL_HW`, `FFMPEG_SKILL_MCP_PROGRESS`, `FFMPEG_SKILL_USAGE_LOG`, an
argument with a control character, an FFmpeg outside 6.x-9.x or a git build (its untested-build
warning), taking over a stale output lock, and VideoToolbox in place of a libx264 or libx265 the
build lacks (Apple Silicon). A tool
stopped by SIGINT or SIGTERM stops its ffmpeg, removes the partial output and ends as the reference
does (`kind: interrupted`). Every input and output is held to `FFMPEG_SKILL_ROOTS`, and a batch step's
writes to the batch's directories (`bounds`).

x265, and x264 fed a 10-bit picture, are not byte-identical between two runs of the Python version
itself; those cases (`NONDET` in `tests/compare.py`) compare everything but the file sizes, bitrates
and frame hashes. `python3 tests/compare.py ... --py-twice` runs Python on both sides and shows that
every other case is reproducible as it stands.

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

Drawn text has two tests of its own. `tests/text.py` asks both versions how wide a text is, which
script it is in and where its lines break, for thousands of texts in 24 languages; `tests/compare_words.py`
runs caption, overlay, graphics, grid and waveform with the same words, mixed scripts and emoji, and
compares the font picked, the subtitle file, the pictures laid over the emoji and every frame.
An emoji's place is not compared: 5.0 asks libass where the gap is and 4.x reckons it, so `tests/emoji.py`
looks at the frames instead (no letter under a picture, the letters beside it near, its middle at theirs).
What a character is comes from `src/text_tables.rs`, which `tests/gen_text_tables.py` writes from 4.x
and from Unicode.

```sh
cargo build --release --example text
python3 tests/text.py --py ../ffmpeg-skill --program target/release/examples/text
python3 tests/compare_words.py --py ../ffmpeg-skill --rs target/release --only ja
```

The build is one program, `ffmpeg-skill`: `ffmpeg-skill cut in.mp4 --start 0 --end 2`. It also answers
to a tool's own name (a link named `cut` is the `cut` tool), which is how the comparison calls it.

Needs `ffmpeg` and `ffprobe` on `PATH`, and an ffmpeg-skill checkout for `--py`.
