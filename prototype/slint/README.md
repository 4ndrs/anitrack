# AniTrack Slint prototype

This standalone experiment for [issue #42](https://github.com/4ndrs/anitrack/issues/42) evaluates Slint after the Blitz trial. Compare it with the Dioxus desktop app for cover layout, resize behavior, search and status navigation, and how the hover controls and drawers feel in use.

The prototype requires the system SQLite development files used by the [desktop app build setup](../../README.md). Run from the repository root.

```sh
cargo run --release --locked --manifest-path prototype/slint/Cargo.toml
```

The prototype opens with a fictional, offline library. Changes last for the current session. The prototype does not sync with AniList or save demo changes between launches. The editor and **Find anime** use in-window panels for this trial. A production port still needs to preserve native window lifetimes and positions, and retain Find anime search state as described in the [Find anime ADR](../../docs/adr/0001-native-find-anime.md) and [editor ADR](../../docs/adr/0002-editor-and-confirmation-lifetimes.md).

Drag the header to move the window, double-click it to toggle zoom, or use **×** to close. On macOS, the prototype hides the native title bar and traffic lights and is intended to keep rounded corners and native resizing. On Linux, it disables the window frame.

## Browse a cached library

Close the regular AniTrack app before launching the prototype. Pass the path to an idle AniTrack SQLite database from the repository root.

```sh
cargo run --quiet --release --locked --manifest-path prototype/slint/Cargo.toml -- --library /path/to/anitrack.sqlite3
```

The prototype loads cached entries and their covers into memory and closes the database before showing the window. Search, status tabs and details are available for browsing. This mode skips database migrations and leaves out editing, private editor fields, **Find anime**, and **Reset sample library**. It makes no network requests.

If the prototype reports a busy database or an active SQLite journal, leave the journal files in place. Close any app using the database. If the error persists, open and close regular AniTrack so SQLite can finish recovery, then retry with AniTrack closed.

![Read-only Slint library on the Completed tab with fictional anime covers](../../docs/previews/slint-read-only.png)

## Try the sample library

1. Open **Completed** to see how the cover grid fills the window. Narrow the window to see the grid reflow.

   ![Completed tab with fictional anime covers in the Slint library grid](../../docs/previews/slint.png)

2. On **Watching**, click the **Skyline Post** cover to open its details. Check the episode count, score and synopsis, then press **Esc** to close the drawer.

   ![Skyline Post details drawer with the cover, list status, episode count and synopsis](../../docs/previews/slint-details.png)

3. Hover over **Skyline Post** and click the pencil. Type a sample note, then save.

   ![Skyline Post editor with a draft note and progress at 11 of 12 episodes](../../docs/previews/slint-editor.png)

4. Hover over **Skyline Post** at 11 of 12 episodes and click **+**. The app opens **Completed** filtered to **Skyline Post** at 12 of 12. Clear **Search** to see all completed titles.

   ![Completed tab filtered to Skyline Post at 12 of 12 episodes](../../docs/previews/slint-completed.png)

5. Open **Find anime**, search for **The Midnight Ferry** and select it. Choose **Planning** and click **Add to list**. Clear **Search** before switching back to **Watching**, since the title filter persists. Scroll down to try the compact **Find anime** button.

   ![Find anime with The Midnight Ferry selected, Planning chosen and Add to list visible](../../docs/previews/slint-catalog.png)

6. Open **Account** and select **Reset sample library** to restore the original entries.

   ![Account panel with Reset sample library visible after adding The Midnight Ferry](../../docs/previews/slint-account.png)

## Checks and observations

The macOS offscreen software render showed six 174 × 249 px covers across the grid at 1280 × 800 and three columns at 560 px wide. The offscreen checks captured intermediate frames of the cover hover and details drawer animations and verified that the compact **Find anime** button remained clickable while scrolled. Native frame behavior, desktop interaction, hardware rendering and Linux behavior still need verification.

Run the model and offscreen UI tests from the repository root. Set `ANITRACK_SLINT_SCREENSHOTS` to an output directory to save PNGs from the offscreen tests.

```sh
cargo test --locked --manifest-path prototype/slint/Cargo.toml
ANITRACK_SLINT_SCREENSHOTS=/tmp/anitrack-slint-screenshots \
  cargo test --locked --manifest-path prototype/slint/Cargo.toml headless
```

## Licensing

The prototype has a scoped `deny.toml` for its lockfile. It uses Slint's GPL-3.0-only option and allows the Boost Software License for `clipboard-win` and `error-code`. Review the applicable license terms, corresponding source, font licenses and required notices before distributing a build. Include the Boost notice where those dependencies are distributed.
