# Browser sign-in trial

This local demo uses two fictional accounts. The regular app still uses
manual sign-in. No real AniList account, library or saved login is needed.

1. Start the sample server and the trial app as described below. Select
   **Sign in with AniList** and approve **Evening Post** in your browser.
2. Compare the six digits on both screens. Cancel if they differ or if
   you didn’t start the request. Otherwise check **The numbers match**
   and select **Open AniTrack**. Allow the browser to open the trial.
3. If the app doesn’t open, choose **Copy sign-in response** in the browser,
   then **Paste sign-in response** in the waiting app. The response expires
   in at most a minute. AniTrack reads the clipboard only when you click.
4. Check the name before choosing **Confirm account**. Try **Add account**
   with **Summer Letters**, switch profiles, then select **Try reconnecting**
   with the other account. A mismatch should leave your profile unchanged.

Closing Account or selecting **Cancel** discards the temporary key. If you
deny access in the browser, cancel in the app too. The app stops waiting
after five minutes. Quit to discard both sample profiles.

## Start the sample server

In the matching local checkout of [the website](https://github.com/4ndrs/anitrack.4ndrs.dev),
run the following with Node.js 24.2 or newer.

```sh
npm ci
node signin/trial.ts
```

Leave it running and replace `PORT` below with the number it prints.
Use the same computer for the app and browser. Run the remaining commands
from the AniTrack source tree. Stop the server with Ctrl+C when finished.

## macOS

Build a separate ad hoc signed bundle in a new directory. Launch it
through macOS so it can receive the trial link.

```sh
trial=$(mktemp -d)
scripts/package-signin-trial.sh "$trial/AniTrack Sealed Trial.app"
open -W "$trial/AniTrack Sealed Trial.app" --args PORT
```

## Linux

```sh
cargo run --locked --features signin-trial -- PORT
```

Paste works without desktop integration. To try automatic return in a
disposable desktop session, put a copy of `target/debug/anitrack` named
`anitrack-sealed-trial` on that session’s PATH. Install
[the trial desktop entry](../packaging/linux/anitrack-signin-trial.desktop)
as `anitrack-sealed-trial.desktop` in the session’s user applications
directory. Refresh its desktop database. With a private `XDG_RUNTIME_DIR`,
the second process forwards the encrypted response to the waiting app.

## How it works

The local server stands in for the website and simulates a provider.
AniTrack creates a temporary key pair for each attempt. The website signs
the sample response and encrypts it with the public key. Both the link
and paste carry that same response, so the website needs no database of
pending results. Browser history, process arguments or clipboard managers
may retain encrypted copies.

Only the waiting app has the private key. It checks the signature, attempt
and expiry, accepts one response, then discards the key. It asks the sample
provider for the profile name and discards the synthetic token. The app
never listens for HTTP requests, stores credentials or syncs a library.

The trial trusts the signing key supplied by the local server. It cannot
establish production trust, AniList’s protection against code substitution
or how a hosted service would log callbacks. Live browser sign-in remains
disabled in trial builds.

## Optional integration check

Set `ANITRACK_TRIAL_DRIVER` to a trusted local Node script that reads the
begin URL from one line of standard input, approves Evening Post in the
sample browser, and writes only the encrypted response to standard output.
Keep both values out of logs.

```sh
ANITRACK_TRIAL_PORT=PORT ANITRACK_TRIAL_DRIVER=/path/to/driver.cjs \
  cargo test --locked --features signin-trial sample_browser_signin -- --ignored
```
