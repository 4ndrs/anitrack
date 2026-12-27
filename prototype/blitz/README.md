# AniTrack Blitz prototype

This offline demo explores how AniTrack's library and editing flows render in Dioxus Native with Blitz, without a WebView. It loads the production stylesheet with a small native override and uses AniTrack's shared episode progress and date rules.

From the repository root, run

```bash
cargo run --locked --manifest-path prototype/blitz/Cargo.toml
```

The sample library and covers are bundled. Edits live in memory and disappear when you close the app. Choose **Account → Reset sample library** to reset the fixtures during a session.

1. Open **Completed** and type `Gate` in the library search. **Gate of the Dawn** should be the only result. Clear the search to restore the full tab.

   ![AniTrack Blitz demo showing the Completed library](../../docs/previews/blitz.png)

2. Open **Watching** and use **+** on **Skyline Post** to move it to **Completed**.
3. Click a cover for details or the pencil to open the editor. Change the status, episode progress, dates or notes and save. Try **Delete**, then confirm or cancel.
4. Open **Find anime**, filter the sample catalog and select an unlisted title. Choose **Add to Planning** and check the **Planning** tab.

The prototype uses a native window frame and in-window overlays. Rust controls replace JavaScript behavior, including the status chooser and text-based date entry. AniList sign-in, syncing and database storage are outside the demo. Physical GPU and platform-specific testing remain pending.

The prototype has its own Cargo manifest and lockfile. The production build is unaffected. No prototype binary is released. Before distributing one, review notices, covered source and font terms for the bundled dependencies, including Blitz's embedded CSS and Mozilla Bullet font and the Cantarell font bundled by `sctk-adwaita`.

## Findings

In a 1280×800 Linux run with software rendering, the library preserved six 174×249 cards and their controls. Covers appeared after the first frame. Hardware performance remains unmeasured.

A full port still needs window and focus management, sticky header and tab scrolling, date widgets, cached covers, sync and storage. The in-memory editor closes without a discard prompt, and saving immediately after pressing Enter in Notes can lose the final newline.
