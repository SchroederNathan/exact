# LLP 1042: Video: browser semantics, native playback

**Type:** Spec
**Status:** Stub; public text pending

`video` is a replaced leaf element with the browser's semantics. On the web it is an `HTMLVideoElement`; on Apple hosts AVFoundation's player and its views do the decoding, controls and presentation.

`video` and `audio` can hold HTML's `source` elements instead of a `src`. A browser plays the first file that it can, by `type`. A transparent video needs this, because no file format is transparent in every browser. An Apple host plays one address, so the compiler gives it the first file whose `type` AVFoundation can play. The other hosts take one `src`.

Its public text has not been written. Cite it by number, and do not rely on content it does not yet have.
