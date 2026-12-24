# Footage for the demos of 5.0

One small story in ten clips, 1280x720, 24 frames a second, with sound: a woman builds a wooden model boat in a
harbour town, a man in a yellow raincoat comes by, and in the end the boat floats.

The people and places do not exist. The clips were generated with Muse Video 2 (reference to video) from the
pictures in `sheets/`, which were made with Nano Banana 3; that is why the two people, the boat, the workshop and
the town are the same everywhere. The files here are re-encoded once (H.264, CRF 16).

| clip | seconds | made for |
|---|---|---|
| `talk` | 13 | five ums, long pauses, a quiet voice, off centre: `make short`, captions, loudness |
| `walker` | 10 | somebody who crosses a wide picture: an upright frame that follows |
| `dialogue` | 10 | two people in turn: captions, who is in the frame |
| `puddle` | 8 | a jump: slow motion, freeze, cuts on a beat |
| `harbour_flat` | 10 | pale, flat colours: colour correction |
| `sunrise` | 10 | a sunrise: speed, a background for `green` |
| `sanding` | 8 | hands at work: a cutaway over `talk` |
| `green` | 8 | a green screen |
| `dog` | 8 | a shaky phone: steadying |
| `boat` | 8 | a calm picture: loops, titles, fades |

## clips-1440p

The same ten clips at 2560x1440 (enlarged with fal-ai/bytedance-upscaler, preset aigc, fidelity high), with the original sound. `NOTES.md` lists every request and what it cost.

## look

The look being tried for 5.0: a photograph of the quay (`pictures/quay-b.jpg`, made as one picture), the row of glass (`quay.rs`, `layout.py`, `q6.txt`: a small path tracer and where each block stands) and the words (`mix.html`, `shot.js`). `mock_1_plus_2_v2.jpg` is the result.

`moving/`: the same picture with the films running inside the glass. `play.rs` traces the light once and lays every frame of the films (`film-*.mp4`, made by 5.0) into it; `play.html` and `playshot.js` put the words over it; `moving_v2.mp4` is the result, a loop of 182 frames.

`pages/`: the look on the link card, the README and the website (`mocks/`), with the four examples in glass (`card_*.jpg`, traced by `card.rs` from `a.txt` and `b2.txt`). Left of the green line is what one has, right of it is what 5.0 made.
