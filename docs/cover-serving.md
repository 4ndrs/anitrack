# Displaying cached covers

AniTrack keeps downloaded covers as compressed image data in SQLite. The
library model reads that data with each list entry and provides a Slint image
when a visible row or panel needs it. See [the library model](../src/library.rs).

The decoder accepts JPEG, PNG, WebP and GIF, with limits on encoded size,
dimensions and decoding allocations. Larger images are scaled down for
display. Missing or invalid data leaves an empty image so the UI can show its
cover placeholder. The bounded cache retains up to 48 decoded list covers
and invalidates entries when their images change. See [the decoder and cache](../src/covers.rs).
