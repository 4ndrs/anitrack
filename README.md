# AniTrack

A desktop anime list for macOS and Linux, built with Dioxus and SQLite. Your last synced list and cover images are available offline. List edits are sent to AniList.

See [Install and release AniTrack](docs/releases.md) for Linux AppImage, macOS DMG, Gentoo source builds and GitHub Actions.

## Run

Install Rust and the Dioxus 0.7 CLI, then run `npm install`, `npm run css`, and `dx serve --desktop`. Re-run `npm run css` after changing Tailwind classes or styles. Linux also needs the system libraries listed in the Dioxus desktop documentation, including WebKitGTK and GTK development packages, plus a running Secret Service provider for storing the access token.

## Connect

1. In AniList developer settings create an application with redirect URL `https://anilist.co/api/v2/oauth/pin`.
2. Open Account in AniTrack and enter the application's numeric client ID.
3. Authorize in your browser and paste the access token displayed by AniList into the app. Do not share the token.
4. Select Connect, then Sync list.

The Account panel shows the connected username. Older connections show the
account ID until the next successful sync. To switch, select **Connect another
account**. Cancel keeps your current connection. Connect replaces the saved
credentials only after AniList verifies the new token. The previous library
remains visible until you sync the new account.

The token is stored in the OS credential store. The SQLite database is stored in the platform's application data directory. List refreshes are manual. Cover images are downloaded during sync and cached in SQLite; failed cover downloads are retried on the next sync. AniList tokens expire and require authorization again.

## Find and add anime

Select **Find anime** beside My list, enter a title, and press Enter. Search
covers the AniList anime catalog and requires an internet connection. Select
a result to preview it. The Search field above your own cards still filters
the current tab offline.

After connecting and syncing your account, choose a status (Planning by
default) and select **Add to list**. AniTrack waits for AniList to confirm
the addition, then caches it locally. **View in list** opens the matching tab
filtered by title. If the result is already on AniList but missing locally,
select **Sync list** to import it.

## Incremental sync

**Sync list** compares a compact snapshot of AniList entry IDs, statuses and
episode counts with SQLite. The same requests cache notes, scores, dates and rewatch counts. It loads catalog details for new titles in batches
of 50 and retries missing covers. Custom-list duplicates count once. Removals
are applied only after every chunk and required details request succeeds.

For fresh catalog information on existing titles (such as episode totals,
scores or artwork), open **Account**, check **Refresh all anime details on next
sync**, then select **Sync list**. Unchanged cover URLs retain their cached images.

## Anime details

Click a cover in My list to open a scrollable details pane. Click outside
it, press Escape or select × to return to the same spot in your list.
The pane reads cached anime information, progress, scores and notes offline.
For older libraries, enable **Refresh all anime details on next sync** in
Account and select **Sync list** once to populate available synopses and
studio information.

## Episode progress

After upgrading, select **Sync list** once to associate the cached library
with your AniList account. Hover over a cover or tab to the circular controls.
Use **−** and **+** to adjust episodes. This does not change the watch status.

AniTrack saves each change in SQLite before sending the new episode count to
AniList. Amber progress means the edit is awaiting confirmation. If the upload
fails, select **Sync list** to retry. The latest local count takes precedence
over edits made elsewhere while it was pending. Pending edits survive restarts
and belong to the account that made them. AniTrack never recreates deleted
AniList entries.

## Entry editor

Hover over a cover and select the pencil to edit status, episode progress,
score (0–10 in tenths), start and finish dates, total rewatches and multiline
notes. Save queues only changed fields. Cancel discards the draft.

Sync once to cache all existing notes and other personal fields for offline
editing. Before that first sync, opening an entry fetches its missing fields
from AniList. Notes are stored in the local SQLite database. Failed saves
remain queued for **Sync list**, alongside any pending episode change.

**Delete** requires confirmation and an online connection. It removes the
entry from AniList and then clears its local data and pending edits.

## Personal data and backups

Development and installed builds use the same SQLite file by default.

- Linux uses `$XDG_DATA_HOME/anitrack/anitrack.sqlite3`, normally
  `~/.local/share/anitrack/anitrack.sqlite3`.
- macOS uses `~/Library/Application Support/anitrack/anitrack.sqlite3`.

Close all copies of AniTrack before backing up this file or switching builds.
It contains the list, synced cover images, notes, pending edits, account ID,
sync state and window settings. Treat it as private. AniTrack does not encrypt
the database. A fresh sync cannot recover unsent edits.

WebKitGTK also maintains browser data and caches under the Linux data and
cache roots. Development builds may leave directories named
`anitrack-<hash>` under `~/.local/share` and `~/.cache`. Keep the main
`anitrack` data directory intact. The synced covers live in SQLite.

The Secret Service or Keychain entry (service `anitrack`, account `anilist`)
holds the token and cached AniList identity. Restoring SQLite alone on a
new machine requires reconnecting. The bundle ID `dev.4ndrs.anitrack` is
independent of these paths and the numeric AniList OAuth client ID you enter
during authorization.

## License

Copyright © 2026 AniTrack contributors.

AniTrack is free software. You can redistribute it and modify it under the
GNU General Public License as published by the Free Software Foundation,
either version 3 of the License, or (at your option) any later version
(`GPL-3.0-or-later`). AniTrack comes without any warranty, including the
implied warranties of merchantability and fitness for a particular purpose.
See [LICENSE](LICENSE) for the full terms.

Third-party components retain their own licenses. For a packaged build,
download the matching source archive and third-party notices from the same
[release](https://github.com/4ndrs/anitrack/releases) or Actions run.
