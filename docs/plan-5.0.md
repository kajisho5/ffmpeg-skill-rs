# Plan for 5.0

Decided by the owner on 2026-12-22: ffmpeg-skill 5.0 ships from this repository's Rust tools. The
Python version stays on 4.x and gets fixes only. This file says what 5.0 is, in what order the
work goes, and what has to be true before it is released.

## What 5.0 is for

"Ask once, and a video that passes comes back."

The last measurement (ffmpeg-skill `docs/benchmark.md`, 2026-11-21, three small models, one run
per task) shows why names and speed alone are not enough: 71 of 72 ordinary requests were right
with the skill and 66 of 72 with ffmpeg alone, and on nine requests in an editor's words it was
20 of 27 against 21 of 27.

1. **The conditions a result must meet can be stated.** One file or one set of options says, for
   example, 9:16, at most 60 s, captions clear of the app's buttons, -14 LUFS. Every condition
   comes back as pass, fail or not measured, with the value measured and the call that fixes it.
2. **A common job is one call.** A talking video becomes a finished vertical clip (pauses out,
   captions, frame, loudness, export, checked) without the caller planning the stages.
3. **No Python.** One program per operating system. A tool starts in about 4 ms instead of about
   137 ms.
4. **Hard to use wrongly.** The breaking changes below.

## Breaking changes

From the review of 4.40.43 (174 findings, each checked by a second reader).

The full list, old call beside new: [changes-5.0.md](changes-5.0.md). In short:

- One meaning per option: `redact --rect` reads X:Y:W:H where `fit` and `crop` read W:H:X:Y, and blurs
  another box without an error, so it is refused with the right call written out;
  `audio --denoise-strength` becomes a noise floor by name, since a higher value removes less; every
  time option takes the same forms.
- A limit the caller states fails when it is missed. `check` has no platform until one is named.
- `export --preset` does not cut the end of a video at a platform's guidance length; it says so.
- One shape per fact in the result: `null` for not measured, numbers as numbers, one key per
  value, one record of what the output lost, one shape for an offset.
- Arguments that do nothing go. A project names its destination once, and a project value nothing
  reads is refused.
- Saved plans and the batch cache carry the version that made them.

Kept, because removing them helps no caller: `crop`, the second spellings of options, `error.code`.
Not planned: merging tools (no routing failure was found that a merge would fix), and a new unit
for `caption --font-size`.

## Order

1. **Finish the port**: `batch`, then the modes the ports refuse (`--plan`, `--hw`, and those in
   PORTING.md's table), then the fixes released in 4.x since v4.40.43.
2. **Every operating system**: the code that only builds on Unix, then builds and the comparison
   on Linux, macOS and Windows. One program with a subcommand per tool replaces one per tool
   (41 files, 69 MB together).
3. **The surface**: `contract --json`, the MCP server, `doctor`, the review page, the installer and
   the packages. Up to here every result equals 4.x's.
4. **The breaking changes**, here only. From this step the Python version is no longer the
   reference: each change has its own test, and `tests/compare.py` lists it as an expected
   difference.
5. **Conditions and one-call jobs** (1 and 2 above).
6. **Review everything**, once all of the above is in: several readers go through all code and
   wording, a second reader checks every finding, and the confirmed ones are fixed.
7. **Measure, then release.** Measuring comes after the review's fixes, so what is measured is what
   ships.

## Before it is released

- The same requests are run with 5.0, with the last 4.x and with ffmpeg alone, at least three runs
  each, on ordinary requests and on whole jobs. 5.0 is clearly ahead of both, or it is not ready.
- Every test and comparison passes on the three systems, and the release waits for them.
- No confirmed finding of the full review is open, unless the owner decided to leave it.
- A page lists each breaking change with the old call and the new one.

## Not decided yet

- How a plugin installed from git, without npm, gets the program.
- Which processors besides x64 and arm64 are built for.
