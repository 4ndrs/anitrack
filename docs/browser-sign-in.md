# Browser sign-in in desktop builds

**Disabled by default.** Standard builds use the client ID and token form.
The [local trial](browser-sign-in-trial.md) uses sample accounts and a
separate URL scheme. Neither a runtime setting nor a key sent by a server
can enable hosted sign-in. Keep the build pin unset for distribution until
the [website review](https://github.com/4ndrs/anitrack.4ndrs.dev/issues/6)
is complete and rollout is approved. In particular, sealed responses
cannot prove that AniList bound an authorization code to the right browser
attempt. Hosting logs may also contain callback query parameters.

## Account in a pinned build

Choose **Sign in with AniList** or **Use a client ID and token instead**.
The second option keeps the existing manual flow. Only use the browser
flow for a request you just started on this computer.

![Account offering browser sign-in and the manual client ID and token form](previews/browser-account.png)

The website exchanges the code and briefly handles the token before
you compare the numbers. If they differ, cancel. Never approve a link
someone else sent you. With a match, choose **Open AniTrack** or
**Copy sign-in response** and then **Paste sign-in response** in the
waiting app. Clipboard managers, process arguments and browser history
may retain encrypted copies.

AniTrack checks the response and asks AniList directly for your username.
Only **Confirm account** saves access in the OS credential store.
Browser reconnection requires the same account ID. The manual token form
also accepts a different account and opens its profile. Pending edits stay
with their original profile. **Sync list** remains a separate step.
Canceling, closing Account, changing profiles or quitting discards
an unconfirmed sign-in. Canceling locally cannot revoke access already
granted. Review or revoke it in [AniList settings](https://anilist.co/settings/apps).

The OS may ask to read the previous credential when you confirm. If the
database fails to commit, AniTrack tries to restore the prior value or
remove the new one. A crash, credential-store error or a competing change
can prevent recovery. Check the active profile before syncing after a
failed save.

## Build and verification

- The build input `ANITRACK_SIGNIN_PUBLIC_KEY` is the hosted Ed25519
  **public** key, 32 bytes encoded as canonical unpadded base64url. An
  invalid encoding fails the build. Never supply a secret. The offline
  demo and the trial always ignore the hosted service.
- The only start and browser destinations are `start` and `browser/begin`
  under `https://anitrack.4ndrs.dev/api/signin/`. The advertised signing
  key must match the pin. The signed, sealed response binds the issuer,
  desktop audience, attempt ID, temporary public key, token and expiry.
  Delivery is valid for at most a minute within a five-minute attempt.
  Both delivery methods share the same one-use private key in memory.
- Only pinned packages advertise `dev.4ndrs.anitrack:/signin?reply=…`.
  The macOS script declares the scheme before signing. AppKit can launch
  the app for a cold link, but no attempt can accept it. The AppImage
  script adds `%u` and the scheme MIME type to the staged desktop entry.
  Desktop integration is still needed. Neither script selects a default
  handler. A separate Linux process forwards the reply only through a
  socket in the user's private `XDG_RUNTIME_DIR`. If another attempt or
  a stale socket occupies the path, use paste.
- The static Linux desktop entry used by Gentoo has no scheme handler.
  Enabling packaged return links there would require a companion ebuild
  change to install the pinned desktop entry with `Exec=anitrack %u`
  and `MimeType=x-scheme-handler/dev.4ndrs.anitrack;` during an approved
  rollout. Ordinary builds need no overlay change.
- Run `cargo test --locked` and `cargo test --locked --features signin-trial`
  offline with dependencies cached. CI repeats the sign-in tests with
  a public test vector. This checks the build switch, validation,
  cancellation, confirmation and manual fallback without sending a
  hosted request, opening a browser or writing credentials.
- Rotating the pin needs a new build. Disable starts and exchanges on
  the website first. Let active attempts expire and coordinate replacement
  clients before enabling a new signer. Old clients reject the new key.
  Manual sign-in and direct sync remain available.

Before rollout, verify registered link delivery and paste on macOS and Linux
in isolated sessions, including missing handlers, cold starts and truncated
links. Check account confirmation, reconnect rejection, offline edits,
revocation and credential-store failures. Provider tests, deployment and
activation each need separate approval.
