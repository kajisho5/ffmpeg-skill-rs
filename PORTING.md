# Porting plan

The goal is every ffmpeg-skill tool in Rust, each one giving the same result as the Python version
on the same input. This file is where the work stands; update it in the PR that moves a row.

## Method

1. **The Python version is the reference.** A behaviour counts as ported when `tests/compare.py`
   runs both versions on the same inputs and they agree: the exit code and stdout byte for byte
   for a read-only tool (`probe`), and for a tool that writes, the outcome, the error kind, the
   written packets or decoded frames, the measured length and the result fields.
   The reference is a fixed release of ffmpeg-skill (`ref:` in `.github/workflows/ci.yml`), not
   its main: a fix merged there is ported in a PR of its own, which moves that tag.
2. **One tool, or one mode of a tool, per PR**, with its cases in `tests/compare.py`. A difference
   is a defect in one of the two versions: find which before changing either.
3. **Shared code goes in `src/lib.rs`** (and modules under it), ported from `scripts/_common/` the
   first time a tool needs it, not ahead of time.
4. **What is not ported is refused, not ignored**: an option a port does not handle yet exits 2
   with "not ported to Rust yet", so a caller never gets a result that silently skipped it.
5. **A behaviour the Python version decided** (`docs/design-decisions.md` there) is matched, even
   where it looks odd; a change to it is made in the Python version first.

## Order

1. The shared core, through the small encoding tools that use only it (`deinterlace`, `denoise`,
   `proxy`, `reverse`, `pad`): the shared flags, the output guards, the run and its lock, the
   encode settings (`video_args`: codec, colour line, HDR, hardware), and the result document
   (`emit`: the probe of the output, its checks, notes and warnings).
2. The analysis and checking tools (`check`, `verify`, `report`, `cropdetect`, `scenes`, `look`).
   A tool that runs its siblings (`report`, `verify`) runs the ported binaries beside it, and refuses
   a step whose tool or mode is not ported yet before it writes anything.
3. The editing tools, smallest first, `cut`'s other modes among them.
4. `render` and `batch`, which run the others.
5. The MCP server, `contract --json`, and the npm and plugin packages.

## Size

`scripts/` in ffmpeg-skill is about 47,000 lines: 25,000 in the 41 tools (`crop` is an alias of
`fit`), 18,000 in `scripts/_common/` (`runner` 4,400, `decision` 2,600, `probe` 1,700, `emit` 1,400
and the rest), and 4,000 in the contract, the MCP server and the review page.

## Tools

| Tool | Python lines | State |
|---|---|---|
| `crop` | 60 | ported (`--plan`, `--hw`, a centred box wider or taller than 30 digits refused): 117 cases |
| `proxy` | 87 | ported (`--plan`, `--hw` refused): 98 cases |
| `deinterlace` | 90 | ported (`--plan`, `--hw` refused): 87 cases |
| `denoise` | 92 | ported (`--plan`, `--hw` refused): 99 cases |
| `reverse` | 114 | ported (`--plan`, `--hw` refused): 90 cases |
| `straighten` | 119 | ported (`--plan`, `--hw` refused): 98 cases |
| `pad` | 121 | ported (`--plan`, `--hw` refused): 107 cases |
| `sphere` | 135 | ported (`--plan`, `--hw` refused): 94 cases |
| `background` | 136 | partial (`--transparent`, `--plan`, `--hw` refused): 37 cases |
| `insert` | 136 | ported (`--plan`, `--hw` refused): 72 cases |
| `stabilize` | 141 | ported (`--plan`, `--hw` refused): 105 cases |
| `probe` | 146 | ported (all but --analyze, --keyframes-near): 35 cases |
| `redact` | 166 | ported (`--plan`, `--hw` refused): 131 cases |
| `speedramp` | 190 | ported (`--plan`, `--hw` refused): 137 cases |
| `freeze` | 197 | ported (`--plan`, `--hw` refused): 128 cases |
| `cropdetect` | 216 | ported (`--plan` refused): 47 cases |
| `grid` | 236 | ported (`--plan`, `--hw`, a cell label outside printable ASCII refused): 76 cases |
| `sequence` | 279 | ported (`--plan`, `--hw`, a replayed plan's frame digest, a recursive `**` glob, a `%e`/`%g` frame pattern refused): 66 cases |
| `broll` | 282 | ported (`--plan`, `--hw` refused): 137 cases |
| `report` | 354 | ported (`--plan` refused; loudness measured as `loudness.py --measure-only` answers): 57 cases |
| `loop` | 397 | ported (`--plan`, `--hw`, a loop of more than 100000 repeats refused): 132 cases |
| `multicam` | 409 | ported (`--plan`, `--hw` refused): 73 cases |
| `verify` | 413 | partial (a plan with any step but the copy cut, a copy cut under `--fast`, onto an existing file without `--overwrite` or of a sound codec the cut port does not copy as cut.py does, `--profile`/`--protect-ranges`/`--source`, `--plan` refused): 48 cases |
| `loudness` | 417 | partial (`--bands`, `--stereo-width`, `--plan` refused): 151 cases |
| `metadata` | 420 | ported (`--plan`, a `.wma` output refused): 163 cases |
| `scenes` | 464 | partial (`--beats`, `--find`/`--words`/`--nth`, `--plan` refused): 66 cases |
| `look` | 478 | ported (`--plan` refused): 114 cases |
| `waveform` | 503 | partial (`--title`, `--srt`, `--text` (the graphics.py and caption.py stages), `--brand`, `--plan`, `--hw` refused): 159 cases |
| `sync` | 508 | ported (`--plan`, `--hw` refused): 82 cases |
| `color` | 698 | partial (`--keep-alpha`, a source with an alpha plane on a re-encode outside `--dry-run`, a `LUT_3D_SIZE` of more than twelve digits, `--plan`, `--hw` refused): 163 cases |
| `overlay` | 774 | ported (`--plan`, `--hw`, `--keep-alpha`, `--text` with a character outside printable ASCII, multi-line `--text` on FFmpeg 8.0/8.0.1/8.1.0, a pixel `--position` past 15 digits refused): 199 cases |
| `graphics` | 932 | ported (`--plan`, `--hw`, `--keep-alpha`, the libass route (`--text-render ass`, and an auto run's multi-line text on FFmpeg 8.0/8.0.1/8.1.0), template text with a character outside printable ASCII, a Vietnamese `--lang` without a font file refused): 181 cases |
| `check` | 982 | partial (`--content`, `--levels`, `--compare`, `--expect-changed`, `--expect-audio-changed`, `--expect-removed`, `--change-grid`, `--change-floor`, `--plan` refused): 68 cases |
| `fit` | 1001 | ported (`--plan`, `--hw`, a `--crop-path` file that is not valid JSON or cannot be read for a reason but permission, a `--crop-path` number past 9e15, an aspect side or a centred `--rect` box of more than 30 digits refused): 255 cases |
| `silence` | 1004 | partial (`--filler` and the sentence flags with word timings to read, `--transcribe`, the pacing profiles `--profile`/`--protect-ranges`/`--extract-profile`/`--references`, `--plan`, `--hw` refused): 229 cases |
| `join` | 1094 | ported (`--plan`, `--hw` refused): 132 cases |
| `export` | 1119 | ported (`--plan`, `--hw`, a VideoToolbox line in place of a missing libx264/libx265 refused): 210 cases |
| `audio` | 1233 | ported (`--plan`, an `--eq-file` or `--gain-envelope` file that cannot be read or is not JSON serde reads refused): 276 cases |
| `batch` | 1416 | not started |
| `cut` | 2227 | partial (`--smart`, `--snap beats`, `--words`/`--word-segments`, `--audition`, `--plan`, `--hw` refused): 223 cases |
| `caption` | 2239 | ported (`--transcribe`, `--plan`, `--hw`, a burned cue with a character outside printable ASCII, a Vietnamese `--language` on drawn text, a cue time past 1e35 s refused): 259 cases |
| `render` | 2878 | not started |
