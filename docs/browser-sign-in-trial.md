# Browser sign-in trial

Run the sample server from [the website PR](https://github.com/4ndrs/anitrack.4ndrs.dev/pull/17)
with `node signin/trial.ts` on Node.js 24.2 or newer. Keep it running and
replace `PORT` below with the number it prints. Only use the sample accounts.

The app reserves `127.0.0.1:49187` before opening your browser. Keep that
port free and use the browser on the same computer. The sample provider
returns to `/api/signin/callback` on that port. The app checks the state
for this attempt, closes the listener and forwards the result to the local
server in a POST body. Closing Account or canceling stops the listener.
Both return options use this local callback.

## macOS

From the desktop source tree, build a separate ad hoc signed bundle in a
new directory. Launch it through macOS so it can receive the trial link.

```sh
trial=$(mktemp -d)
scripts/package-signin-trial.sh "$trial/AniTrack Trial.app"
open -W "$trial/AniTrack Trial.app" --args PORT
```

## Linux

```sh
cargo run --locked --features signin-trial -- PORT
```

The one-time code works without desktop integration. To try automatic
return in a disposable desktop session, put a copy of `target/debug/anitrack`
named `anitrack-signin-trial` on that session’s PATH and install
[the trial desktop entry](../packaging/linux/anitrack-signin-trial.desktop)
in that session’s user applications directory. Refresh its desktop database.
With a private `XDG_RUNTIME_DIR`, the second process forwards a wake-up to
the waiting instance. No change to your installed AniTrack is needed.

## What to check

1. Select **Sign in with AniList** and continue to a sample account.
   Compare the six digits on both screens. If they match, select
   **Open AniTrack** and allow the browser to open the trial.
2. Check the name before confirming. Try **Add account** with the other
   sample profile. This time choose **Use a code instead** in the browser.
   Enter the eight characters in the app within the displayed time.
3. Switch between profiles. Try reconnecting with the wrong profile or
   closing Account during approval. The previous profile must stay selected.

The link only wakes the app. A separate proof held in memory is required for
both paths. The trial verifies a sample identity on the same loopback server
and discards the synthetic token. There is no live sync or credential storage.
Quit the app and stop the server with Ctrl+C to discard the trial state.

Only the simulated provider is supported. It checks a separate PKCE
verifier before issuing a sample token. The desktop proof alone cannot
bind a provider code to its original authorization. This trial does not
establish whether AniList enforces PKCE.

For an automated contract check against a fresh sample server, run

```sh
ANITRACK_TRIAL_PORT=PORT cargo test --locked --features signin-trial sample_handoff -- --ignored
```
