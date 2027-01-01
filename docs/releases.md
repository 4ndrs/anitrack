# Install and release AniTrack

## Try a build

Open **Actions → Package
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

The 0.6.1 AppImage needs SQLite, D-Bus, Fontconfig and the native Wayland
or X11 libraries, including xkbcommon. Slint uses winit and the FemtoVG wgpu
renderer with a software fallback. Vulkan is optional. Login needs a running
Secret Service provider. Use a recent distribution with a compatible glibc.
CI builds on Ubuntu 24.04.

The older 0.3.0 AppImage bundles libxdo and uses system GTK 3, WebKitGTK 4.1,
SQLite, OpenSSL 3 and D-Bus.

Follow the [AppImage install and update steps](../README.md#appimage-on-x86_64)
for release downloads. For a manual Actions build, use the extracted AppImage
filename in the install command. If switching to Portage, move the local copy
out of your PATH so it doesn't shadow `/usr/bin/anitrack`.

### macOS

Download the DMG for your Mac from [Releases](https://github.com/4ndrs/anitrack/releases).
Choose `arm64` for Apple silicon or `x86_64` for Intel. Quit AniTrack, open
the DMG and drag AniTrack into Applications. Eject the image before launching.

Starting with 0.6.0, release DMGs and their apps are signed with Developer ID
and notarized by Apple. Version 0.5.1 and raw Actions builds use ad hoc
signatures. Keep quarantine enabled. If macOS blocks the app, stop and
check the download or
[build from source](../README.md#build-from-source).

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

The tag workflow only builds artifacts. The [local release tool](../scripts/release.py)
signs and notarizes the two DMGs on a Mac. It preserves the Linux AppImage,
vendored source, license and notices from the same run.

### Prepare the inputs

1. Merge the reviewed version change in `Cargo.toml` and `Cargo.lock`.
   Confirm CI passed on the exact commit. Use a clean checkout of that revision.
2. With release approval, create and push a signed annotated tag matching
   the Cargo version. Push only the tag. Never move a published tag.
3. Wait for **Package AniTrack** on that tag to succeed. Copy the numeric
   run ID from the Actions URL. Manual runs are for testing only.
   Finish within the 14-day artifact retention period.

Use Python 3.9+, Xcode with `notarytool` and `stapler`, Git with GnuPG,
and an authenticated GitHub CLI. Set these environment variables locally.

| Variable | Value |
| --- | --- |
| `ANITRACK_TAG_SIGNER` | Trusted primary GPG fingerprint (40 hex digits), confirmed independently of the tag |
| `ANITRACK_IDENTITY` | SHA-1 fingerprint of the Developer ID Application certificate from `security find-identity -v -p codesigning` |
| `ANITRACK_TEAM_ID` | Expected ten-character Apple team ID |
| `ANITRACK_NOTARY_PROFILE` | Existing Keychain profile name for `notarytool` |

Keep keys, passwords and signing configuration off GitHub. The signed
app and DMG will identify the certificate holder. Use the same tag and
run ID for each step. Replace the example values below.

```sh
tag=v1.2.3
run=123456789
python3 -B scripts/release.py verify "$tag" "$run"
python3 -B scripts/release.py sign "$tag" "$run"
```

The tool checks the local signature, remote tag object, commit, version,
workflow run and artifact digests. It mounts both CI images read-only
and verifies the app, version and architecture. Signing uses Developer ID,
hardened runtime for the app and secure timestamps for both signatures.

### Notarize and test

With separate approval to send both DMGs to Apple, run

```sh
python3 -B scripts/release.py notarize "$tag" "$run"
```

Following [Apple’s packaging guidance](https://developer.apple.com/documentation/xcode/packaging-mac-software-for-distribution),
only the outer images go to Apple. The tool staples each accepted ticket,
validates it and checks Gatekeeper on the image and the enclosed app.
It then writes the six files and `SHA256SUMS` under
`target/release-$tag-$run/dist/`. Keep the working directory intact
until public downloads have been verified. After an interruption check
Apple’s submission history before retrying. A completed image is rechecked
and reused. Stop on any mismatch or rejection.

Before publication, record the results privately against the final hashes.
Use disposable macOS accounts or VMs for each architecture. A separate
home directory alone does not isolate the login Keychain.

1. For a fresh install, download the final image with quarantine intact.
   Install, eject and launch. Check Gatekeeper, version, an empty library
   and the Account panel.
2. In a separate test account, start with the previous ad hoc build.
   Use only a disposable AniList account, with approval for credential
   changes. While offline, queue an edit. Quit and back up the test data.
3. Replace only the app. Launch offline and verify the library and pending
   edit remain. Check whether Keychain requests access again. Confirm
   the same account reconnects before any authorized sync. Never reset
   the Keychain or clear pending edits to make this test pass.

### Verify the draft and publish

With approval to upload, create the draft. The tool downloads every asset
and compares it with the local files. Review the draft notes and the
installation results before requesting publication approval.

```sh
python3 -B scripts/release.py draft "$tag" "$run"
```

Only after approval, publish the verified draft.

```sh
python3 -B scripts/release.py publish "$tag" "$run"
```

Publication rechecks the draft and tag, then verifies every public download.
If the final check fails, the release may already be visible. Stop packaging
updates, inspect the release and rerun `verify-public` with the same tag and
run ID. Only update Homebrew and Gentoo after the downloads match.

## Source and notices

Download the **AniTrack-source** artifact from the same manual run as
the binary, or use the versioned source tarball attached to the release.
GitHub's automatic source snapshots omit the vendored dependencies.

Extract the tarball and run `cargo build --frozen --release` in its root
with Rust 1.96 or later and the native development libraries installed.
The 0.6.1 archive includes Rust and Slint sources, assets, the lockfile,
a local Cargo source configuration and packaging scripts. Recreating the
installers also requires the platform tools described above. Packaging tools may need network access.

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
