# Window size regression check (#1)

Run a production build on macOS and Linux under an isolated desktop account
or with an isolated profile. Start with `cargo run --locked`. The demo build
does not read or write saved window dimensions. Keep the window on the same
display and resize it in its normal state.

1. Resize AniTrack, wait one second, and select the window's × button.
   Relaunch and verify the window matches the chosen size.
2. Resize to a noticeably different width. Immediately press Command-Q
   on macOS or select the window's × button within 350 ms of releasing
   the resize handle. Relaunch and verify the new width was restored.
3. Repeat with the window manager's native close command where available.
4. Maximize the window, then close and reopen AniTrack. Verify that it
   restores the previous normal window size.

For precise comparisons, read the isolated database after each exit and
before relaunch. Compare the saved width and height with the logical inner
size on startup, accounting for the display scale factor.

```sql
SELECT value FROM settings WHERE key = 'window_size';
```
