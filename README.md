# AniTrack

AniTrack is a desktop client for [AniList](https://anilist.co) on macOS and Linux.
After your first sync, you can track episodes, rate anime and write notes offline.

[Homebrew](#macos-with-homebrew) · [AppImage](#appimage-on-x86_64) · [Gentoo](#gentoo-overlay) · [Build from source](#build-from-source) · [Connect to AniList](#connect-to-anilist)

![Completed tab showing six anime covers and episode counts, from Sousou no Frieren to Violet Evergarden](docs/previews/library.png)

## Install and update

### macOS with Homebrew

Homebrew installs AniTrack in **Applications** and adds the `anitrack` command.

```sh
brew install --cask 4ndrs/apps/anitrack
```

Quit AniTrack before updating.

```sh
brew update
brew upgrade --cask 4ndrs/apps/anitrack
```

Starting with 0.6.0, the cask installs a Developer ID–signed, notarized app.
On your first launch after upgrading, macOS may ask for permission to
read your saved AniList login from Keychain.

You can also [install the DMG](docs/releases.md#macos) or
[build with Homebrew](#homebrew-formula-on-macos).

### Linux

To sign in, you need a desktop keyring such as **GNOME Keyring**.
AniTrack uses [Secret Service](https://specifications.freedesktop.org/secret-service/latest/)
to save your AniList token in the keyring.
See the [Linux requirements](docs/releases.md#linux) for desktop libraries.

#### AppImage on x86_64

Download the AppImage and `SHA256SUMS` from the
[latest release](https://github.com/4ndrs/anitrack/releases/latest).
Run these commands in the download folder, adjusting the filename to
match your release.

```sh
file=AniTrack-0.6.1-x86_64.AppImage
grep -F "  $file" SHA256SUMS | sha256sum --check - &&
  install -Dm755 "$file" "$HOME/.local/bin/anitrack" &&
  "$HOME/.local/bin/anitrack"
```

To update, quit AniTrack and repeat with the new files. Without FUSE,
run `"$HOME/.local/bin/anitrack" --appimage-extract-and-run`.

#### Gentoo overlay

Use the [4ndrs overlay](https://github.com/4ndrs/gentoo-overlay#anitrack)
for releases or the [live ebuild](https://github.com/4ndrs/gentoo-overlay#anitrack-live)
to follow the default branch.

<details>
<summary>Install or update the release on stable amd64</summary>

Install Git and `app-eselect/eselect-repository`, then add the overlay as root.

```sh
eselect repository add 4ndrs git https://github.com/4ndrs/gentoo-overlay.git
emaint sync -r 4ndrs
```

Add this line to `/etc/portage/package.accept_keywords`, or to a file
inside it if it’s a directory.

```text
=media-video/anitrack-0.6.1::4ndrs ~amd64
```

Install the release as root.

```sh
emerge --ask =media-video/anitrack-0.6.1::4ndrs
```

To update, quit AniTrack, run `emaint sync -r 4ndrs`, change the keyword entry
to the new version and run `emerge --ask --update media-video/anitrack::4ndrs`
as root.

If you switched from an AppImage or a manual build, run `command -v anitrack`.
A copy in `~/.local/bin` can take precedence over Portage’s `/usr/bin/anitrack`.

</details>

## Build from source

AniTrack requires Rust 1.96 or later.

- **macOS** — Install the Xcode Command Line Tools. If you use the
  Homebrew formula, Homebrew supplies Rust.
- **Linux** — Install the development packages for SQLite, D-Bus and
  Fontconfig along with the [desktop libraries](docs/releases.md#linux).
  See the [Ubuntu dependency list](scripts/linux-build-deps.sh) for package names.

### Homebrew formula on macOS

The formula installs a terminal command that launches the desktop app.
The cask provides the same command. See the [Homebrew guide](https://github.com/4ndrs/homebrew-apps#readme)
before switching.

```sh
brew install --formula --build-from-source 4ndrs/apps/anitrack
```

Quit AniTrack before updating.

```sh
brew update
brew upgrade --formula --build-from-source 4ndrs/apps/anitrack
```

### Release archive on Linux

Download `AniTrack-0.6.1-source.tar.gz` and `SHA256SUMS` from the
[latest release](https://github.com/4ndrs/anitrack/releases/latest).
Use this archive for offline builds. GitHub’s automatic **Source code**
downloads omit the Rust dependencies.
In your download folder, adjust the version below to match the release.

```sh
name=AniTrack-0.6.1-source
grep -F "  $name.tar.gz" SHA256SUMS | sha256sum --check - &&
  tar -xzf "$name.tar.gz" &&
  cd "$name" &&
  cargo build --frozen --release &&
  install -Dm755 target/release/anitrack "$HOME/.local/bin/anitrack"
```

Run `"$HOME/.local/bin/anitrack"` to open the app. To update, quit AniTrack
and repeat with the new release.

### Run from a Git checkout

To use your own library, quit AniTrack and run the app from the repository root.

```sh
cargo run --locked --release
```

To try the interface with sample data, run the offline demo. It uses
an in-memory database and never accesses your credentials or the network.

```sh
cargo run --locked --release --features demo
```

The [browser sign-in trial](docs/browser-sign-in-trial.md) uses a separate
development build, a local server and two sample accounts. Compare the six
digits before opening AniTrack from the browser. If the link fails, copy
the encrypted response and choose **Paste sign-in response** in the app.

![Trial showing six digits to compare and the Paste sign-in response button](docs/previews/browser-sign-in.png)

## Connect to AniList

Already signed in? Keep your saved login. If your version only shows a
client ID and token form, follow the [manual setup](#manual-setup).

Open **Account** and select **Sign in with AniList**. Choose **Continue**
and **Open AniList** in your browser. Approve access if AniList asks.

![Account offering browser sign-in and manual setup](docs/previews/browser-account.png)

Check that the six digits match in both windows. If they match, check
the box in your browser and choose **Open AniTrack**. Otherwise, cancel.
Only approve a sign-in you started yourself.

![AniTrack waiting for the matching number with paste and cancel controls](docs/previews/browser-waiting.png)

If your browser can’t open AniTrack, choose **Copy sign-in response** and
then **Paste sign-in response** in the waiting app. This also works with a
standalone AppImage or a build from source. If the response expires,
cancel and start again.

Check the username in AniTrack before choosing **Confirm account**.
Close **Account** and select **Sync list** to import your library.

![AniTrack asking you to confirm the AniList account before saving the login](docs/previews/browser-confirm.png)

The [sign-in service](docs/browser-sign-in.md) briefly handles your token
to encrypt it for AniTrack. Your library syncs directly with AniList.

### Manual setup

1. Choose **Use a client ID and token instead** if shown, then select
   **Open AniList developer settings**.
2. Create an application on AniList. Set its redirect URL to
   `https://anilist.co/api/v2/oauth/pin`.
3. In AniTrack, enter the numeric client ID and select
   **Authorize in browser**.
4. Approve access on AniList. Paste the access token into AniTrack and
   select **Connect**. Keep the token private.
5. Select **Sync list** to import your anime list, covers, scores and notes.

![Account before connecting, with empty client ID and token fields and the Privacy policy link](docs/previews/authorize.png)

<details>
<summary>Reconnect after AniList access expires or is revoked</summary>

Select **Reconnect** above your list, or open **Account** and select
**Reconnect to AniList**. You can still browse your saved list and edit
episodes while disconnected.

![Account panel with the Reconnect to AniList button and an expired access message](docs/previews/reconnect.png)

Sign in with the same AniList account and confirm the username. For
manual setup, enter your existing client ID, select **Authorize in browser**,
paste the new token and select **Reconnect**. Close **Account** and select
**Sync list** to retry pending edits. Cancelling leaves them on this computer.

![Reconnect form with an empty client ID field, token field and Cancel button](docs/previews/renew.png)

If AniList times out, is unavailable or asks you to slow down, try syncing
again later. You can keep your current token.

</details>

## Saved profiles

Open **Account** to see the active profile and its title and pending edit
counts. Select **Switch** next to another profile to open its library,
even offline. AniTrack reopens the last profile you used.

![Account showing the active profile and another saved profile with two pending edits](docs/previews/profiles.png)

Select **Add account** and authorize with AniList. If you’re disconnected,
select **Connect an account** instead. A new profile starts empty until
you select **Sync list**. Signing in to an existing account reopens its
saved library. Cancelling leaves the current profile in place.

![Adding a profile with browser sign-in or manual setup](docs/previews/connect.png)

When you upgrade, AniTrack keeps your cached library and saved login.
If they belong to different accounts, you’ll find them in separate
profiles. Edits stay with the account that made them.

## Sync and offline edits

During your first sync, a train crosses the screen while AniTrack loads
your list. The progress bar shows how many titles AniTrack has checked,
then switches to covers. You can change tabs while you wait.

![The night train and progress bar while AniTrack loads details for 100 of 250 titles](docs/previews/first-sync.png)

Select **Sync list** to pull in changes from AniList. Refreshes are manual.
If a sync fails, you can still browse your last saved list.

AniTrack saves edits locally, then sends them to AniList right away.
**Amber progress** means an edit is waiting for confirmation. When you’re
back online, select **Sync list** to retry.

Pending edits survive restarts and stay with the account that made them.
If you also changed an episode count elsewhere, the pending local count
takes precedence. AniTrack won’t recreate an entry you deleted on AniList.

<details>
<summary>Refresh missing covers or outdated anime details</summary>

A normal sync retries missing covers. To update episode totals, artwork
or synopses for titles already in your library, open **Account**, check
**Refresh all anime details on next sync** and select **Sync list**.

![Account panel with Refresh all anime details on next sync selected](docs/previews/sync.png)

</details>

<details>
<summary>Resolve a date conflict</summary>

Check that the start date is on or before the finish date. Correct the
pending entry in the editor, or on AniList if the account’s library isn’t
on this computer. Select **Sync list** again.

</details>

## Browse your library

Use **Search** above the covers to filter the current tab by title. This
works offline. Select **×** in the field to see the whole tab again.

![Completed tab filtered by title with a clear button in Search](docs/previews/search.png)

Select a cover to open **Anime details**. You can read the synopsis and
review your progress, score and notes. Press **Escape** or click outside
the panel to return to the same spot in your list.

![Anime details panel with episode progress, score and synopsis](docs/previews/details.png)

## Find and add anime

Select **Find anime** to search AniList online in a separate window.
Type a title, press **Enter** and select a result to preview it.
Reopening the window restores your search for the current account.

Choose a status or keep **Planning**, then select **Add to list**.
The title appears in your library once AniList confirms the addition.

![Koe no Katachi in Find anime with Planning selected and Add to list available](docs/previews/catalog.png)

**View in list** takes you to the matching tab and filters it to that title.
Close any open side panel first. If you added the title on another device,
select **Sync list** to import it.

![Sousou no Frieren marked Completed with the View in list button](docs/previews/listed.png)

## Track episodes

Hover over a cover and click **+** to mark an episode as watched or **−**
to correct the count. A click changes the count once.

![Episode controls over the cover of Sousou no Frieren with 28 of 28 episodes watched](docs/previews/progress.png)

With the keyboard, use **Tab** or **Shift+Tab** to move the blue outline
to **+** or **−**. Press **Enter** or **Space** for each episode.

| What you do | What changes |
| --- | --- |
| Start a title in **Planning** | Moves to **Watching** and fills an empty start date, even if the episode total is unknown. |
| Finish a title in **Watching** or **Planning** | Moves to **Completed** and fills an empty finish date. |
| Finish a rewatch | Returns to **Completed** and adds one rewatch, up to 1,000. The original dates stay the same. |
| Lower the count or change progress for a title on hold or dropped | The status and dates stay the same. |

A one-episode movie goes straight from **Planning** to **Completed**.
AniTrack uses the day you record your progress and keeps existing dates,
including partial dates. These rules also apply in the editor.

When a title changes status, AniTrack opens its new tab and filters the
list to that title. Select **×** in **Search** to show the rest of the tab.

![Completed tab filtered to the title that just moved there](docs/previews/progress-completed.png)

## Edit an entry

Select the **pencil** on a cover to open the editor. Change the status,
score, episode count, dates, rewatch count or notes, then select **Save**.
Scores range from 0 to 10 in steps of 0.1.

While the editor is open, you can browse your list, search AniList and
update progress on other titles. Save or close the draft before editing
another title, syncing or switching accounts. If you close the editor
or quit with unsaved changes, **Keep editing** returns you to your draft.

![Entry editor with status, score, progress, dates, rewatches and notes](docs/previews/editor.png)

### Set or clear a date

Choose **Start date** or **Finish date**, pick a day and select **Set date**.
Use the arrow keys to move, **Enter** to confirm or **Escape** to cancel.
Select **×** beside a date to clear it. Manual changes to dates, status
and rewatch count take priority over automatic updates.

![Start date calendar with a selected day and the Set date button](docs/previews/date-picker.png)

### Delete an entry

Select **Delete** and confirm **Remove entry** to delete a title from
AniList. This requires an internet connection. Once AniList confirms,
AniTrack removes the local copy, including notes and pending edits.

![Confirmation asking whether to remove Sousou no Frieren from AniList](docs/previews/delete.png)

## Personal data and backups

The [privacy policy](https://anitrack.4ndrs.dev/privacy) explains what AniTrack
stores on your computer and what it sends to AniList. You can also open it
from **Account** before you connect.

Open **Account** and scroll to **On this computer**. Before removing a
profile or clearing local data, sync each account whose edits you want to
keep and check the changes on AniList.

![Account panel with Disconnect, Clear local data and Remove profile](docs/previews/local-data.png)

**Disconnect** removes the active profile’s saved login. Anyone using
your computer account can still open the library, including notes and
pending edits. Reconnect to the same AniList account and select **Sync
list** to send them.

![Disconnect confirmation showing one pending edit](docs/previews/disconnect.png)

**Remove profile** deletes the selected profile, its login, library and
unsent edits from this computer. The confirmation shows the profile name
and pending edit count. Other profiles are unaffected.

![Remove profile confirmation naming the profile and warning about two pending edits](docs/previews/remove-profile.png)

**Clear local data** removes offline lists, covers, notes and pending
edits for **all profiles**. Unsent edits are lost. Profile names, saved
logins and window size stay in place. Select **Sync list** in each
connected profile to download its library again.

![Clear local data confirmation warning that unsent edits will be lost](docs/previews/clear-local.png)

On a shared computer, remove each profile you used. None of these
actions changes your list on AniList.
To revoke the app’s access, open [AniList’s Apps settings](https://anilist.co/settings/apps).
Revoking access leaves local copies in place.

### Database and backups

Quit AniTrack before copying the database or switching builds. Installed
and development builds share the same file by default. Back it up before
upgrading to saved profiles. Use a pre-upgrade backup if you go back to
an older version.

- **macOS** — `~/Library/Application Support/anitrack/anitrack.sqlite3`
- **Linux** — `$XDG_DATA_HOME/anitrack/anitrack.sqlite3`, usually
  `~/.local/share/anitrack/anitrack.sqlite3`

Keep backups private. The database is unencrypted and contains your list,
covers, notes, account IDs, profile names, settings and pending edits. A fresh sync can’t
recover changes you haven’t sent.

Each account’s token is stored separately in macOS Keychain or your Linux
desktop keyring. If you restore the database on another computer, reconnect to AniList.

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
