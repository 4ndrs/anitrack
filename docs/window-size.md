# Window size regression check (#1)

Run on macOS and Gentoo Linux with an isolated desktop account. Keep the
window on the same display and use a normal, unmaximized window throughout.

1. Resize AniTrack, wait one second, and close it with the header × button.
   Relaunch and verify the window matches the chosen size.
2. Resize to a noticeably different width. Immediately press the app's quit
   shortcut (Command-Q on macOS) or click × within 350 ms of releasing the
   resize handle. Relaunch and verify the new width was restored.
3. Repeat with the window manager's native close command where available.

For precise comparisons, read the isolated database after each exit and
before relaunch. Compare the saved width and height with the logical inner
size on startup, accounting for the display scale factor.

```sql
SELECT value FROM settings WHERE key = 'window_size';
```
