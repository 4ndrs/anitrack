# Browser sign-in in desktop builds

Standard builds offer browser sign-in and manual token entry. The
[local trial](browser-sign-in-trial.md) uses sample accounts and a separate
URL scheme. The offline demo never contacts the sign-in service.

## Connect or reconnect

Choose **Sign in with AniList** or **Use a client ID and token instead**.
The second option keeps the existing manual flow. Only use the browser
flow for a request you just started on this computer.

![Account offering browser sign-in and the manual client ID and token form](previews/browser-account.png)

The website exchanges the code and briefly handles the token before
you compare the numbers. If they differ, cancel. Never approve a link
someone else sent you. With a match, choose **Open AniTrack** or
**Copy sign-in response** and then **Paste sign-in response** in the
waiting app. Clipboard managers, process arguments and browser history
may retain encrypted copies. The [privacy notice](https://anitrack.4ndrs.dev/privacy#browser-sign-in)
explains what the website receives and what hosting logs may retain.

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

- [The public verification key](../src/signin/production.pub) pins the
  service’s Ed25519 signer. The build checks that it encodes 32 bytes as
  unpadded base64url. No local environment setting or server response can
  replace it. The desktop needs no AniList application credentials.
- The only start and browser destinations are `start` and `browser/begin`
  under `https://anitrack.4ndrs.dev/api/signin/`. The advertised signing
  key must match the pin. The signed, sealed response binds the issuer,
  desktop audience, attempt ID, temporary public key, token and expiry.
  Delivery is valid for at most a minute within a five-minute attempt.
  Both delivery methods share the same one-use private key in memory.
  The signed response cannot prove that AniList bound the authorization
  code to the original browser request. Hosting logs may contain callback
  query parameters.
- The macOS bundle declares `dev.4ndrs.anitrack:/signin?reply=…` before
  signing. AppKit can launch the app for a cold link, but only a waiting
  attempt can accept the reply.
- AppImage and Gentoo share the [desktop entry](../packaging/linux/anitrack.desktop).
  The desktop must recognize that entry to open the link. A second process
  forwards the reply through a socket in the user’s private `XDG_RUNTIME_DIR`.
  If desktop integration is missing or the socket is busy, use paste.
- Run `cargo test --locked` and `cargo test --locked --features signin-trial`
  with cached dependencies. Linux CI also uses `gio launch` to send a
  synthetic reply through the desktop entry to an isolated socket.
- Rotating the pin needs a new build. Disable starts and exchanges on
  the website first. Let active attempts expire and coordinate replacement
  clients before enabling a new signer. Old clients reject the new key.
  Manual sign-in and direct sync remain available.

Before releasing, verify registered link delivery and paste on macOS and Linux
in isolated sessions, including missing handlers, cold starts and truncated
links. Check account confirmation, reconnect rejection, offline edits,
revocation and credential-store failures. Provider tests, deployment and
activation each need separate approval.
