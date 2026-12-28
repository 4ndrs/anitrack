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

The published 0.3.0 AppImage bundles libxdo and uses system GTK 3, WebKitGTK
4.1, SQLite, OpenSSL 3 and D-Bus.

AppImages built from the current Slint source need SQLite, D-Bus, Fontconfig
and the native Wayland or X11 libraries, including xkbcommon. Slint uses
winit and the FemtoVG wgpu renderer with a software fallback. Vulkan is
optional. Both builds need a running Secret Service provider for login.
Use a recent distribution with a compatible glibc. CI builds on Ubuntu 24.04.

Follow the [AppImage install and update steps](../README.md#appimage-on-x86_64)
for release downloads. For a manual Actions build, use the extracted AppImage
filename in the install command. If switching to Portage, move the local copy
out of your PATH so it doesn't shadow `/usr/bin/anitrack`.

### macOS

Open the DMG and drag AniTrack into Applications. These builds are ad-hoc
signed without Developer ID or notarization. If macOS blocks a trusted
download, try opening it once, then follow
[Apple's Open Anyway instructions](https://support.apple.com/en-us/102445)
in System Settings → Privacy & Security.

## Package locally

To package the current Slint source, install Python 3.9+ and Rust 1.96+.
Run commands from the repository root. Cargo compiles the Slint components
and embeds the application assets.

- Linux x86_64 needs development packages for the Slint build's native libraries,
  curl and desktop-file-utils. Run `scripts/package-linux.sh`. The Ubuntu 24.04
  dependency script also installs tools for the packaging smoke test.
  See [the build dependencies script](../scripts/linux-build-deps.sh).
- On a Mac with Xcode command line tools, run `scripts/package-macos.sh`
  for the host architecture.

Find the results under `target/packages/`. Linux caches packaging tools under
`target/packaging-tools/`. Upstream AppImage continuous downloads can change.
If verification fails, review the new upstream binaries and update the
pinned SHA-256 values before rebuilding.

## Gentoo source install

The [4ndrs Gentoo overlay](https://github.com/4ndrs/gentoo-overlay)
provides versioned ebuilds and a live ebuild that follows the default branch.
The builds use the Cargo lockfile. See the
[Gentoo overlay instructions](../README.md#gentoo-overlay) for installation and
updates.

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
for the current Slint source includes Rust and Slint sources, assets,
the lockfile, a local Cargo source configuration and packaging scripts.
The published 0.3.0 archive includes the generated CSS. Recreating the installers also requires the
platform tools described above. Packaging tools may need network access.

To produce the archive locally, run `scripts/package-source.sh` from a
clean checkout on Linux. It packages the committed revision and checks
offline dependency resolution. Keep source and binaries from the same
revision together when redistributing them.

CI runs cargo-deny against the entire dependency graph. Run
`cargo deny --locked check licenses` locally. Review new exceptions and
any changes to native libraries or embedded assets before publishing.
`python3 scripts/notices.py` collects Cargo metadata, top-level notice
files, bundled font licenses and AppImage tool notices. Packaged Slint
executables are distributed under GPL-3.0-only. The AniTrack source uses
GPL-3.0-or-later. Some crates only supply metadata or inline notices. Review those sources and any nested
third-party code separately.
