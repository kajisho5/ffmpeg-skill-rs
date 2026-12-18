# Porting plan

The goal is every ffmpeg-skill tool in Rust, each one giving the same result as the Python version
on the same input. This file is where the work stands; update it in the PR that moves a row.

## Method

1. **The Python version is the reference.** A behaviour counts as ported when `tests/compare.py`
   runs both versions on the same inputs and they agree: the exit code and stdout byte for byte
   for a read-only tool (`probe`), and for a tool that writes, the outcome, the error kind, the
   written packets or decoded frames, the measured length and the result fields.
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
| `crop` | 60 | not started |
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
| `grid` | 236 | not started |
| `sequence` | 279 | not started |
| `broll` | 282 | not started |
| `report` | 354 | not started |
| `loop` | 397 | not started |
| `multicam` | 409 | not started |
| `verify` | 413 | not started |
| `loudness` | 417 | not started |
| `metadata` | 420 | not started |
| `scenes` | 464 | partial (`--beats`, `--find`/`--words`/`--nth`, `--plan` refused): 66 cases |
| `look` | 478 | not started |
| `waveform` | 503 | not started |
| `sync` | 508 | not started |
| `color` | 698 | not started |
| `overlay` | 774 | not started |
| `graphics` | 932 | not started |
| `check` | 982 | partial (`--content`, `--levels`, `--compare`, `--expect-changed`, `--expect-audio-changed`, `--expect-removed`, `--change-grid`, `--change-floor`, `--plan` refused): 68 cases |
| `fit` | 1001 | not started |
| `silence` | 1004 | not started |
| `join` | 1094 | not started |
| `export` | 1119 | not started |
| `audio` | 1233 | not started |
| `batch` | 1416 | not started |
| `cut` | 2227 | partial (one-span stream copy): 21 cases |
| `caption` | 2239 | not started |
| `render` | 2878 | not started |
