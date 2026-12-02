# Third-Party Notices

Screenforge is licensed under the GNU Affero General Public License v3.0
(or later) — see [`LICENSE`](./LICENSE). It bundles or links against the
following third-party components with license terms different from the
bulk of the codebase's dependency graph (mostly MIT/Apache-2.0/BSD, see
`package.json`):

## FFmpeg

Screenforge runs the system's FFmpeg and ffprobe as programs of their own, for
recording, joining and exporting. It does not include them.

- **Source:** https://ffmpeg.org

## Geist

The font of the app's pages, in `src/assets/fonts/`, which exports can write with too.

- **License:** SIL Open Font License 1.1, in `src/assets/fonts/Geist-OFL.txt`
- **Source:** https://github.com/vercel/geist-font

## whisper.cpp

Captions are made with [whisper.cpp](https://github.com/ggml-org/whisper.cpp)
(MIT), built in through [whisper-rs](https://codeberg.org/tazz4843/whisper-rs)
(Unlicense). The [Whisper](https://github.com/openai/whisper) models (MIT) come
from `ggerganov/whisper.cpp` on Hugging Face. They are downloaded when they are
first needed, and are not part of this repository.
