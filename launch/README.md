# The launch film of 5.0

1080x1080, 90 seconds, 60 pictures a second, drawn in a browser with three.js and put together with FFmpeg.

    npm install                                  # three
    node film.js stills look 28.6 45.6 88        # a few moments
    node film.js frames final2 0 90              # every picture; goes on where it stopped
    python3 flashes.py final2 0 90               # flashes in a second, as WCAG 2.3.1 counts them
    ./encode.sh                                  # pictures and song, at -14 LUFS

`film/` has a file for each part: `dark` (bars 0-16), `drop` (16-24), `calm` (24-32), `count` (32-40, from
`tex/numbers.json`), `cube` (40-48) and `end`. A bar is 60/140*4 seconds.

Not kept here, being large or somebody's song:

- `tex/talk`, `tex/short`: the talk before (960x540) and after `make short` (540x960), a JPEG for each frame;
  `tex/w/01` to `24`: what each wish of `film/cube.js` makes of the demo footage, the same way. Three fonts: Inter
  ExtraBold and SemiBold, JetBrains Mono Bold.
- `song/song.wav`: Suno, take 1 of `music.md`. `song/arrange.py` puts its parts in the film's order, `song/bands2.py`
  measures it into `tex/music.json`, which the light follows.
