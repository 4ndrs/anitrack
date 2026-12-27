# AniTrack

A desktop anime list for macOS and Linux, built with Dioxus and SQLite. Your last synced list and cover images are available offline. List edits are sent to AniList.

[Homebrew](#install-and-update-on-macos-with-homebrew) · [AppImage](#appimage-on-x86_64) · [Source build](#build-a-release-from-source) · [Gentoo](#gentoo-overlay)

![Completed tab with cached covers and episode counts](docs/previews/library.png)

## Install and update on macOS with Homebrew

Install the cask to put AniTrack in Applications. Homebrew selects the
Apple silicon or Intel package and links the `anitrack` command.

```sh
brew install --cask 4ndrs/apps/anitrack
anitrack --version
```

The app is ad hoc signed. Keep quarantine enabled and stop if macOS blocks launch.

To update the cask, quit AniTrack, then run these commands.

```sh
brew update
brew upgrade --cask 4ndrs/apps/anitrack
anitrack --version
```

For a local build launched from the terminal, install the source formula with
`brew install --formula --build-from-source 4ndrs/apps/anitrack`. Quit AniTrack
before upgrading, then run `brew update`,
`brew upgrade --formula --build-from-source 4ndrs/apps/anitrack`, and
`anitrack --version`. See the [Homebrew tap](https://github.com/4ndrs/homebrew-apps#readme)
for switching between packages or moving from a manually installed copy.

See the [installation and release guide](docs/releases.md) for manual macOS
DMG installs and GitHub Actions builds.

## Install and update on Linux

### AppImage on x86_64

Download `AniTrack-0.3.0-x86_64.AppImage` and `SHA256SUMS` from the
[latest release](https://github.com/4ndrs/anitrack/releases/latest) into the
same directory. Run these commands there and replace `0.3.0` with the
version you downloaded.

```sh
grep -F '  AniTrack-0.3.0-x86_64.AppImage' SHA256SUMS | sha256sum --check - &&
  install -Dm755 AniTrack-0.3.0-x86_64.AppImage "$HOME/.local/bin/anitrack" &&
  "$HOME/.local/bin/anitrack"
```

If FUSE is unavailable, run `"$HOME/.local/bin/anitrack" --appimage-extract-and-run`.
Append `--version` to that command to check the version without launching the app.
For system libraries and login requirements, see the [Linux runtime guide](docs/releases.md#linux).
To update, quit AniTrack, download the new AppImage and its `SHA256SUMS`,
then repeat the commands with the new version.

### Build a release from source

Install stable Rust and the native development libraries listed in
[the Ubuntu build dependencies script](scripts/linux-build-deps.sh). Use your
distribution's equivalents when building elsewhere. The build uses the
checked-in CSS and needs neither Node nor the Dioxus CLI.

Download the vendored `AniTrack-0.3.0-source.tar.gz` and `SHA256SUMS` from
the [latest release](https://github.com/4ndrs/anitrack/releases/latest). The
release tarball includes vendored dependencies. GitHub’s automatic **Source
code** archives omit them. From the download directory, substitute the version
you downloaded.

```sh
grep -F '  AniTrack-0.3.0-source.tar.gz' SHA256SUMS | sha256sum --check - &&
  tar -xzf AniTrack-0.3.0-source.tar.gz &&
  cd AniTrack-0.3.0-source &&
  cargo build --frozen --release &&
  install -Dm755 target/release/anitrack "$HOME/.local/bin/anitrack" &&
  "$HOME/.local/bin/anitrack"
```

To update, quit AniTrack and repeat with the new archive and checksums.
If you build from a Git checkout, use `cargo build --locked --release`
to fetch dependencies from Cargo, then use the same install command.

### Gentoo overlay

The AppImage and manual source build share `~/.local/bin/anitrack`. If you
switch to Gentoo, move the local copy out of your PATH so it does not shadow
`/usr/bin/anitrack`.

With Git and `app-eselect/eselect-repository` installed, register and sync
the [4ndrs overlay](https://github.com/4ndrs/gentoo-overlay) as root.

```sh
eselect repository add 4ndrs git https://github.com/4ndrs/gentoo-overlay.git
emaint sync -r 4ndrs
```

On stable amd64, add this entry to `/etc/portage/package.accept_keywords`
or a file inside it if it is a directory.

```text
=media-video/anitrack-0.3.0::4ndrs ~amd64
```

Install as root.

```sh
emerge --ask =media-video/anitrack-0.3.0::4ndrs
```

To upgrade, quit AniTrack, sync the overlay with `emaint sync -r 4ndrs`,
update the keyword entry to the new version, and run
`emerge --ask --update media-video/anitrack::4ndrs` as root.

To follow the default branch, use the keyword entry
`=media-video/anitrack-9999::4ndrs **` and run
`emerge --ask =media-video/anitrack-9999::4ndrs` as root to install or
rebuild. See the [overlay guide](https://github.com/4ndrs/gentoo-overlay#anitrack)
for switching between release and live packages.

## Run from source for development

Install Rust and the Dioxus 0.7 CLI, then run `npm install`, `npm run css`, and `dx serve --desktop`. Re-run `npm run css` after changing Tailwind classes or styles. Linux also needs the system libraries listed in the Dioxus desktop documentation, including WebKitGTK and GTK development packages, plus a running Secret Service provider for storing the access token.

## Check the version

Open **Account** to see the running version in the lower-left corner, even
before connecting to AniList. From a terminal, run `anitrack -v` or
`anitrack --version` to print the same line without opening a window.

![Signed-out Account pane showing AniTrack 0.2.2 in the lower-left corner](docs/previews/version.png)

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

![Account panel with the client ID and access token fields empty](docs/previews/connect.png)

The token is stored in the OS credential store. The SQLite database is stored in the platform's application data directory. List refreshes are manual. Cover images are downloaded during sync and cached in SQLite; failed cover downloads are retried on the next sync. AniList tokens expire and require authorization again.

## Find and add anime

Select **Find anime** beside My list, enter a title, and press Enter. Search
covers the AniList anime catalog and requires an internet connection. Select
a result to preview it. The Search field above your own cards still filters
the current tab offline. Click the × in the field to clear your search.

![Completed tab filtered by “lantern” with a clear button in Search](docs/previews/search.png)

After connecting and syncing your account, choose a status (Planning by
default) and select **Add to list**. AniTrack waits for AniList to confirm
the addition, then caches it locally.

![Find anime results with Planning selected and Add to list available](docs/previews/catalog.png)

**View in list** opens the matching tab filtered by title. If the result is already on AniList but missing locally,
select **Sync list** to import it.

![A completed catalog result with the View in list button](docs/previews/listed.png)

## Incremental sync

**Sync list** compares a compact snapshot of AniList entry IDs, statuses and
episode counts with SQLite. The same requests cache notes, scores, dates and rewatch counts. It loads catalog details for new titles in batches
of 50 and retries missing covers. Custom-list duplicates count once. Removals
are applied only after every chunk and required details request succeeds.

For fresh catalog information on existing titles (such as episode totals,
scores or artwork), open **Account**, check **Refresh all anime details on next
sync**, then select **Sync list**. Unchanged cover URLs retain their cached images.

![Account panel with Refresh all anime details on next sync checked](docs/previews/sync.png)

## Anime details

Click a cover in My list to open a scrollable details pane. Click outside
it, press Escape or select × to return to the same spot in your list.
The pane reads cached anime information, progress, scores and notes offline.
For older libraries, enable **Refresh all anime details on next sync** in
Account and select **Sync list** once to populate available synopses and
studio information.

![Fate/Apocrypha details with completed progress, score and synopsis](docs/previews/details.png)

## Episode progress

After upgrading, select **Sync list** once to associate the cached library
with your AniList account. Hover over a cover or tab to the circular controls.
Use **−** and **+** to adjust episodes. Starting a planned title moves it
to **Watching**, even when the episode total is unknown. Reaching the last
episode of a planned or currently watched title moves it to **Completed**.
A one-episode movie goes straight from **Planning** to **Completed**.

![Episode controls and edit pencil on a completed title](docs/previews/progress.png)

When an episode button or an editor save changes a title’s status, AniTrack
opens the new tab and fills **Search** with that title, even offline.
Click the × in **Search** to see the whole tab again.

![Completed tab showing Lanterns of the Tide at 1/1 episode with a clear button beside the title in Search](docs/previews/progress-completed.png)

AniTrack fills empty start and finish dates with the local day you recorded
the first and last episodes, including offline. It leaves existing and
partial dates alone. Finishing a rewatch increases the count and keeps the
original dates. At the limit, the count stays at 1000. If the count is
missing, select **Sync list** first. Lowering progress or
adding episodes while **On hold** or **Dropped** leaves the status and
dates alone.

AniTrack saves each change in SQLite before sending it to AniList. Once
AniList confirms the change, its status, dates and rewatch count appear
in AniTrack. Amber progress means the edit is awaiting confirmation. If the upload
fails, select **Sync list** to retry. The latest local count takes precedence
over edits made elsewhere while it was pending. Pending edits survive restarts
and belong to the account that made them. AniTrack never recreates deleted
AniList entries. If a pending date conflicts with a date on AniList, the
editor shows both dates. Correct the start or finish date before saving
other changes to that entry. If the account isn’t cached, correct the
conflicting date on AniList instead. Then select **Sync list** again.

## Entry editor

Hover over a cover and select the pencil to edit status, episode progress,
score (0–10 in tenths), start and finish dates, total rewatches and multiline
notes. Increasing progress follows the same rules as the episode controls.
Your explicit status, date and rewatch choices take precedence, including
dates you clear. Save queues the changes. Cancel discards the draft.

![Entry editor showing status, score, progress, dates, rewatches and sample notes](docs/previews/editor.png)

Sync once to cache all existing notes and other personal fields for offline
editing. Before that first sync, opening an entry fetches its missing fields
from AniList. Notes are stored in the local SQLite database. Failed saves
remain queued for **Sync list**, alongside any pending episode change.

**Delete** requires confirmation and an online connection. It removes the
entry from AniList and then clears its local data and pending edits.

![Confirmation asking whether to remove Fate/Apocrypha from AniList](docs/previews/delete.png)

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
