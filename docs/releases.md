# Install and release AniTrack

## Try a build

Once the workflows are on the default branch, open **Actions → Package
AniTrack → Run workflow** on GitHub. Choose a branch and download the
artifact for your computer from the completed run. Unzip it first.
Manual builds expire after 14 days and do not publish a release.

| Runner | Download |
| --- | --- |
| ubuntu-24.04 | Linux x86_64 AppImage |
| macos-15 | Apple silicon DMG |
| macos-15-intel | Intel Mac DMG |

Close the development app first. Both versions use the same
[personal data](../README.md#personal-data-and-backups).

### Linux

The AppImage bundles libxdo and uses the system GTK 3 and WebKitGTK 4.1
so the web engine matches its helper processes. It also needs SQLite,
OpenSSL 3, D-Bus and a running Secret Service provider for login.
Use a recent distribution with a compatible glibc. CI builds on Ubuntu 24.04.

From the download directory, substitute your version as needed.

```sh
install -Dm755 AniTrack-0.1.0-x86_64.AppImage "$HOME/.local/bin/anitrack"
"$HOME/.local/bin/anitrack"
```

If FUSE is unavailable, run `"$HOME/.local/bin/anitrack" --appimage-extract-and-run`.
Replace the file to upgrade. If switching to Portage, move the local copy out
of your PATH so it doesn't shadow /usr/bin/anitrack.

### macOS

Open the DMG and drag AniTrack into Applications. These builds are ad-hoc
signed without Developer ID or notarization. If macOS blocks a trusted
download, try opening it once, then follow
[Apple's Open Anyway instructions](https://support.apple.com/en-us/102445)
in System Settings → Privacy & Security.

## Package locally

Install Python 3.9+, stable Rust and the Dioxus CLI (CI uses 0.7.12). Run commands from
the repository root. Builds embed the checked-in CSS. After styling changes,
run `npm ci && npm run css` and include the generated CSS in your commit.

- Linux x86_64 needs development packages for the libraries above, xdotool,
  curl, patchelf and desktop-file-utils. See `scripts/linux-build-deps.sh`
  for Ubuntu 24.04. Run `scripts/package-linux.sh`.
- On a Mac with Xcode command line tools, run `scripts/package-macos.sh`
  for the host architecture.

Find the results under `target/packages/`. Linux caches packaging tools under
`target/packaging-tools/`. Upstream AppImage continuous downloads can change.
If verification fails, review the new upstream binaries and update the
pinned SHA-256 values before rebuilding.

## Gentoo source install

The [4ndrs Gentoo overlay](https://github.com/4ndrs/gentoo-overlay)
provides a live ebuild that compiles the latest AniTrack default branch
with Cargo. Local working tree changes are excluded. The build uses the
committed CSS and lockfile, so it needs neither Node nor the Dioxus CLI.

With Git and `app-eselect/eselect-repository` installed, register and sync the overlay as root.

```sh
eselect repository add 4ndrs git https://github.com/4ndrs/gentoo-overlay.git
emaint sync -r 4ndrs
```

Add the following line to `/etc/portage/package.accept_keywords` or to a
file inside it if it is a directory.

```text
=media-video/anitrack-9999::4ndrs **
```

Run `emerge --ask =media-video/anitrack-9999::4ndrs` to install or rebuild
from the latest source. Syncing the overlay refreshes the build recipe.
Rebuilding fetches the latest application code.

If migrating from the old manual overlay, replace the `::anitrack-local`
keyword entry and disable the old local repository after verifying the
new install.

## Publish a version

Run the helper with a stable version number, omitting the leading `v`.
You need Python 3 and Git configured for tag signing. Start with clean
Cargo files or an unstaged version bump from a previous run. The helper
updates the package version, runs `cargo check` to refresh Cargo.lock,
checks the version against CI’s rule and runs `cargo test --locked`.
It commits only Cargo.toml and Cargo.lock and signs the local tag.
Both messages use the format `AniTrack 0.2.0`. Nothing is pushed.

```sh
./scripts/prepare-release.sh 0.2.0
git show --stat v0.2.0
git push --no-follow-tags origin main
```

Run the manual **Package AniTrack** workflow on the pushed release commit.
Once it passes, publish the tag.

```sh
git push origin refs/tags/v0.2.0
```

If checks fail, inspect the edits left in place. If tag signing fails, the
commit remains and the helper prints the command to retry signing.
Existing local tags stop preparation before any edits. Use a fresh
version for a published release.

The tag workflow runs CI, verifies the version, and builds all three
packages. After all succeed, it creates a GitHub Release with generated
notes, all three binaries, the matching source archive, LICENSE,
THIRD-PARTY-NOTICES.txt and SHA256SUMS using the workflow token.

To check a release download, save SHA256SUMS beside it and run
`sha256sum --check --ignore-missing SHA256SUMS` on Linux. On macOS run
`shasum -a 256 AniTrack-*.dmg` and compare the matching line in SHA256SUMS.
Updates are manual.


## Source and notices

Download the **AniTrack-source** artifact from the same manual run as
the binary, or use the versioned source tarball attached to the release.
GitHub's automatic source snapshots omit the vendored dependencies.

Extract the tarball and run `cargo build --frozen --release` in its root
with Rust and the native development libraries installed. The archive
includes Cargo sources, the lockfile, a local Cargo source configuration,
CSS and packaging scripts. Recreating the installers also requires the
platform tools described above. Packaging tools may need network access.

To produce the archive locally, run `scripts/package-source.sh` from a
clean checkout on Linux. It packages the committed revision and checks
offline dependency resolution. Keep source and binaries from the same
revision together when redistributing them.

CI runs cargo-deny against the entire dependency graph. Run
`cargo deny --locked check licenses` locally. Review new exceptions and
any changes to native libraries or embedded assets before publishing.
`python3 scripts/notices.py` collects Cargo metadata and top-level notice
files plus Tailwind, libxdo and AppImage runtime notices. Some crates only
supply metadata or inline notices. Review those sources and any nested
third-party code separately.
