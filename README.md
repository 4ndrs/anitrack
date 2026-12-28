# AniTrack

A desktop anime list for macOS and Linux. Your last synced list and cover
images are available offline in SQLite. List edits are sent to AniList.

AniTrack uses Slint. The screenshots show real anime titles and cover art
with fictional user data. The Account screenshot shows an earlier version.

[Homebrew](#install-and-update-on-macos-with-homebrew) · [AppImage](#appimage-on-x86_64) · [Source build](#build-a-release-from-source) · [Gentoo](#gentoo-overlay)

The **Last synced** time in the library header uses your computer’s local time zone.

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

Download `AniTrack-0.4.0-x86_64.AppImage` and `SHA256SUMS` from the
[latest release](https://github.com/4ndrs/anitrack/releases/latest) into the
same directory. Run these commands there and replace `0.4.0` with the
version you downloaded.

```sh
grep -F '  AniTrack-0.4.0-x86_64.AppImage' SHA256SUMS | sha256sum --check - &&
  install -Dm755 AniTrack-0.4.0-x86_64.AppImage "$HOME/.local/bin/anitrack" &&
  "$HOME/.local/bin/anitrack"
```

If FUSE is unavailable, run `"$HOME/.local/bin/anitrack" --appimage-extract-and-run`.
Append `--version` to that command to check the version without launching the app.
For system libraries and login requirements, see the [Linux runtime guide](docs/releases.md#linux).
To update, quit AniTrack, download the new AppImage and its `SHA256SUMS`,
then repeat the commands with the new version.

### Build a release from source

Install Rust 1.96 or later and the development libraries for SQLite, D-Bus
and Fontconfig. On Ubuntu, see the [build dependencies script](scripts/linux-build-deps.sh).
Use your distribution's equivalents and the [Linux runtime requirements](docs/releases.md#linux).

Download the vendored `AniTrack-0.4.0-source.tar.gz` and `SHA256SUMS` from
the [latest release](https://github.com/4ndrs/anitrack/releases/latest). The
release tarball includes vendored dependencies. GitHub’s automatic **Source
code** archives omit them. From the download directory, substitute the version
you downloaded.

```sh
grep -F '  AniTrack-0.4.0-source.tar.gz' SHA256SUMS | sha256sum --check - &&
  tar -xzf AniTrack-0.4.0-source.tar.gz &&
  cd AniTrack-0.4.0-source &&
  cargo build --frozen --release &&
  install -Dm755 target/release/anitrack "$HOME/.local/bin/anitrack" &&
  "$HOME/.local/bin/anitrack"
```

To update, quit AniTrack and repeat with the new archive and checksums.
For a Git checkout of the current Slint source, install the development
dependencies below and run `cargo build --locked --release`. You can install
the resulting binary with the same `install` command.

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

Once the matching 0.4.0 ebuild is available, add this entry on stable amd64 to `/etc/portage/package.accept_keywords`
or a file inside it if it is a directory.

```text
=media-video/anitrack-0.4.0::4ndrs ~amd64
```

Install as root.

```sh
emerge --ask =media-video/anitrack-0.4.0::4ndrs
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

Install Rust 1.96 or later. On macOS, install the Xcode command line tools.
On Linux, use the [Ubuntu build dependencies script](scripts/linux-build-deps.sh)
or your distribution's equivalents for SQLite, D-Bus, Fontconfig and the
Wayland or X11 libraries, including xkbcommon. Connect to AniList from a Linux
desktop session with a running Secret Service provider. Slint uses winit and
the FemtoVG wgpu renderer, with a software fallback when GPU initialization fails.
Vulkan is optional.

Quit any running copy before launching from the repository root.
Run `cargo run --locked --release` to use your normal profile with an optimized build.
For a desktop preview with fictional entries and simulated AniList actions,
run `cargo run --locked --release --features demo`. Demo mode uses isolated
fixture data and never accesses your saved credentials or the network.

## Check the version

Open **Account** to see the running version in the lower-left corner, even
before connecting to AniList. From a terminal, run `anitrack -v` or
`anitrack --version` to print the same line without opening a window.

![Signed-out Account panel showing the AniTrack version in the lower-left corner](docs/previews/version.png)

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

![Connect another account panel with empty client ID and access token fields](docs/previews/connect.png)

The token is stored in the OS credential store. The SQLite database is stored in the platform's application data directory. List refreshes are manual. Cover images are downloaded during sync and cached in SQLite; failed cover downloads are retried on the next sync. AniList tokens expire and require authorization again.

## Find and add anime

The **Search** field above your cards filters the current tab offline.
Click the × in the field to clear your search.

![Completed tab filtered by title with a clear button in Search](docs/previews/search.png)

Select **Find anime** beside My list to open a separate window. Enter a
title and select **Search** or press Enter to search AniList online. Select
a result to preview it. You can keep browsing your library while the
preview is open. Reopening Find anime restores your search for this account.

After connecting and syncing your account, choose a status (Planning by
default) and select **Add to list**. AniTrack waits for AniList to confirm
the addition, then caches it locally.

![Find anime window with Planning selected and Add to list available](docs/previews/catalog.png)

**View in list** closes Find anime and opens the matching tab filtered by
title. Close the Account or Anime details panel first if one is open.
If a title is already on AniList but missing locally, select **Sync list**
to import it.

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

![Anime details panel with completed progress, score and synopsis](docs/previews/details.png)

## Episode progress

After upgrading, select **Sync list** once to associate the cached library
with your AniList account. Hover over a cover or use Tab to focus its controls.
Use **−** and **+** to adjust episodes. Starting a planned title moves it
to **Watching**, even when the episode total is unknown. Reaching the last
episode of a planned or currently watched title moves it to **Completed**.
A one-episode movie goes straight from **Planning** to **Completed**.

![Episode controls and edit pencil on a completed title](docs/previews/progress.png)

When an episode button or an editor save changes a title’s status, AniTrack
opens the new tab and fills **Search** with that title, even offline.
Click the × in **Search** to see the whole tab again.

![Completed tab filtered to the title that just moved there](docs/previews/progress-completed.png)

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
AniList entries. If sync reports a date conflict, correct the
pending entry’s start or finish date in the editor. If the account isn’t
cached, correct the date on AniList. Then select **Sync list** again.

## Entry editor

Hover over a cover or tab to its pencil button. Select the pencil to open
the editor in its own window. You can browse your list, search AniList and
change progress on other titles while you edit. Save or close the draft
before editing another title, syncing or switching accounts.

Change status, episode progress, score (0–10 in tenths), start and finish
dates, total rewatches and multiline notes. Type values into the number
fields or use the small arrows beside each value. Increasing progress follows
the same rules as the episode controls.

![Entry editor window showing status, score, progress, dates, rewatches and sample notes](docs/previews/editor.png)

Open **Start date** or **Finish date**, pick a day, then select **Set date**.
**Today** selects the current day. Use the arrow keys to move by day or week,
then press Enter to set the date. Select **Cancel** or press Escape to close
the calendar without applying the selection. Use the × beside a date to clear it.

![Entry editor calendar with a day selected and the Set date button visible](docs/previews/date-picker.png)

Your explicit status, date and rewatch choices take precedence, including
dates you clear. **Save** queues the changes. If you close a changed
draft or quit AniTrack, a dialog asks what to do. Choose **Keep editing**
to return to the draft or confirm that you want to discard it.

Sync once to cache all existing notes and other personal fields for offline
editing. Before that first sync, opening an entry fetches its missing fields
from AniList. Notes are stored in the local SQLite database. Failed saves
remain queued for **Sync list**, alongside any pending episode change.

**Delete** requires confirmation and an online connection. It removes the
entry from AniList and then clears its local data and pending edits.

![Confirmation asking whether to remove the selected entry from AniList](docs/previews/delete.png)

## Personal data and backups

Development and installed builds use the same SQLite file by default.

- Linux uses `$XDG_DATA_HOME/anitrack/anitrack.sqlite3`, normally
  `~/.local/share/anitrack/anitrack.sqlite3`.
- macOS uses `~/Library/Application Support/anitrack/anitrack.sqlite3`.

Close all copies of AniTrack before backing up this file or switching builds.
It contains the list, synced cover images, notes, pending edits, account ID,
sync state and window settings. Treat it as private. AniTrack does not encrypt
the database. A fresh sync cannot recover unsent edits.

On Linux, older Dioxus builds may leave WebKitGTK browser data and caches
in directories named `anitrack-<hash>` under `~/.local/share` and `~/.cache`.
The Slint build continues to use the main `anitrack` data directory and
cached covers in SQLite.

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

Slint’s GPL terms require distributing the combined executable under
GPL-3.0-only. Third-party components retain their own licenses. For a packaged build,
download the matching source archive and third-party notices from the same
[release](https://github.com/4ndrs/anitrack/releases) or Actions run.
