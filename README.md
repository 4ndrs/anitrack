# AniTrack

A desktop anime list for macOS and Linux, built with Dioxus and SQLite. Your last synced list and cover images are available offline. This first version only reads your AniList data.

## Run

Install Rust and the Dioxus 0.7 CLI, then run `npm install`, `npm run css`, and `dx serve --desktop`. Re-run `npm run css` after changing Tailwind classes or styles. Linux also needs the system libraries listed in the Dioxus desktop documentation, including WebKitGTK and GTK development packages, plus a running Secret Service provider for storing the access token.

## Connect

1. In AniList developer settings create an application with redirect URL `https://anilist.co/api/v2/oauth/pin`.
2. Open Account in AniTrack and enter the application's numeric client ID.
3. Authorize in your browser and paste the access token displayed by AniList into the app. Do not share the token.
4. Select Connect, then Sync list.

The token is stored in the OS credential store. The SQLite database is stored in the platform's application data directory. Sync is manual. Cover images are downloaded during sync and cached in SQLite; failed cover downloads are retried on the next sync. AniList tokens expire and require authorization again.
