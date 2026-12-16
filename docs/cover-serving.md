# Serving cached covers on desktop

Register [`use_asset_handler("covers", …)`](https://docs.rs/dioxus-desktop/0.7.10/dioxus_desktop/fn.use_asset_handler.html) once in the root component. Dioxus Desktop 0.7.10 [removes the handler on unmount](https://docs.rs/dioxus-desktop/0.7.10/src/dioxus_desktop/hooks.rs.html#92-111). An image with `src="/covers/42"` reaches this handler because the [desktop protocol](https://docs.rs/dioxus-desktop/0.7.10/src/dioxus_desktop/protocol.rs.html#76-83) matches the first path segment and forwards the full request.

AniTrack indexes the existing SQLite cover strings in memory by local path when loading the library. Each path includes the list entry ID and a hash of the cached content, for example `/covers/42/0123456789abcdef`. Replacing a cover changes its URL. The handler only accepts exact matches in that index. There is no filesystem lookup or extra SQL query per image.

A blocking worker decodes the requested cover and calls `responder.respond` with raw bytes and the image MIME type. Missing or invalid data gets a 404. Despite the hook documentation's mention of optional responses, the callback returns unit and the protocol skips default asset resolution after a match. See [the handler](../src/main.rs) and [response construction](../src/covers.rs).
