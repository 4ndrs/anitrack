# Working on AniTrack

AniTrack is a Rust desktop app for Linux and macOS. It imports a user's
AniList library and keeps the last synced list and covers available offline.

## Where to work

- `ui/` contains the Slint window, library and panels.
- `src/main.rs` starts the app. `src/library.rs` handles library filtering, and
  `src/catalog.rs` handles catalog search and add-to-list state.
- `src/editor.rs` handles list entry drafts and field validation.
- `src/sync.rs` handles credentials, AniList GraphQL requests, and cover downloads.
- `src/storage.rs` handles SQLite through Diesel. Add schema changes as new
  migrations under `migrations/` so existing installations can upgrade.

## Keep these behaviors intact

- List refreshes are manual. Episode buttons and editor saves send changed fields to AniList.
  Save locally first and retry pending edits for the same account on sync.
  New entries require an online response before local insertion.
  Deletion requires confirmation and a successful online response.
- Keep the cached list usable when offline or when a list request fails.
  Fetch all pages successfully before replacing the list.
- Store tokens only in the OS credential store. Keep them out of logs,
  error messages, fixtures, and commits.

## Make changes easy to review

- Keep changes focused. Avoid unrelated formatting and refactors.
- For behavior changes, add a focused regression test where practical.
  Use fixtures and isolated databases so tests can run without an AniList
  account or access to the user's library.
- Explain important trade-offs in plain language. Summarize what changed,
  which checks ran, and anything that still needs verification.

## README screenshots

- Pair each user-facing feature with a screenshot immediately after the
  instructions it illustrates. Use descriptive alt text and relative links
  to stable, lowercase PNG filenames under `docs/previews/`.
- Use the Completed tab for library views. Keep the same window size and
  search term across related steps where practical. Show the relevant
  control or dialog clearly at GitHub reading width.
- Refresh screenshots whenever useful. Whenever anime appears in the
  README, show real titles and their matching cover art. Keep fictional
  anime and placeholder covers in tests and demos only. Review each
  capture before replacing a preview, especially after a bulk export.
- The approved Completed examples are Sousou no Frieren, Mob Psycho 100,
  Bocchi the Rock!, Kimi no Na wa., Ousama Ranking and Violet Evergarden.
  The walkthrough also uses Koe no Katachi for adding a title and
  Boku dake ga Inai Machi for completing one. Reuse these examples or
  other real anime with permission.
- Capture only the app in an isolated demo session. Use fictional account
  details and sample notes. Keep credentials, account IDs, avatars and
  private data out of images. Never submit changes to a live account for
  screenshots.
- When UI or behavior changes, check the affected README text and images
  together. Update stale examples when possible. In the handoff, suggest
  specific new or replacement shots for any gaps, naming the feature,
  image and state to capture. Verify links and inspect the rendered images
  for readability and privacy before publishing.

## Verify your work

- For Rust changes, run `cargo check` and `cargo test`. Use `cargo fmt --check`
  to spot formatting issues and distinguish existing differences from new ones.
- For UI changes, run `cargo run --locked --features demo` in an
  isolated desktop session and check the affected interaction. See
  `README.md` for platform setup.

## Licensing

- Keep dependencies compatible with GPL-3.0-or-later. Run
  `cargo deny --locked check licenses` after dependency changes. Review
  new licenses and attribution requirements before editing `deny.toml`.
- Check native libraries, frontend assets and bundled tools separately.
  Keep notices and the matching source archive in the release workflow.

## Releases

- Before preparing, tagging or resuming a release, follow
  [Publish a version](docs/releases.md#publish-a-version). Obtain separate
  approvals for Apple submission, draft upload and publication. Use the successful
  **Package AniTrack** run triggered by the signed tag. Manual runs are for
  testing only.
- On a trusted Mac, use [scripts/release.py](scripts/release.py) to verify the
  inputs, sign the apps and DMGs for both architectures with Developer ID, then
  notarize and staple both DMGs. Stop if Gatekeeper rejects either image or
  its app. Run the [upgrade and install checks](docs/releases.md#notarize-and-test)
  in disposable macOS accounts or VMs with quarantine intact.
- Preserve the tag build’s AppImage, vendored source, license and notices.
  Verify the draft and public downloads against the final files before updating
  packages. Keep signing configuration and credentials outside the repository.

## Gentoo packaging

- The live ebuild lives in https://github.com/4ndrs/gentoo-overlay at
  `media-video/anitrack/anitrack-9999.ebuild`. The usual local checkout is
  `~/Suzume/Developer/gentoo-overlay`. Keep the overlay in that repository.
- When changing native dependencies, minimum Rust version, build commands,
  licensing or installed files, check whether the ebuild needs updating.
  Flag any required companion changes in the handoff. When editing the
  overlay, run `pkgcheck scan --exit error media-video/anitrack` there.
- The live ebuild fetches AniTrack's default branch. Ordinary commits and
  release tags need no version bump or cross-repository publication.

## Agent skills

### Issue tracker

Use GitHub Issues in `4ndrs/anitrack`. See `docs/agents/issue-tracker.md`.

### Triage labels

Use the five default triage labels. See `docs/agents/triage-labels.md`.

### Domain docs

AniTrack uses a single-context layout. See `docs/agents/domain.md`.

### Feature and fix PRs

- Run PR jobs only for owner-authored branches in this repository. Review
  external PRs manually and require fork approval for all external contributors.
  Linux checks also run on main pushes and through the packaging workflow.
- Work on one GitHub issue per branch and PR. Use a separate worktree for
  parallel work or an occupied checkout. Use signed Conventional Commits.
- Include `Closes #N`, behavior changes, checks run and pending desktop tests
  in the PR. Add `needs-testing` after Linux and macOS checks pass.
- Only the owner applies `tested` or `changes-requested`. The approval
  workflow records the tested commit and clears stale approvals on updates,
  reopening or requested changes. Remove `tested` before pushing revisions.
- Merge only on explicit instruction. Check the owner label event, recorded
  SHA and passing CI against the current revision. Use `--match-head-commit`
  and recheck integration after each merge in a batch.
