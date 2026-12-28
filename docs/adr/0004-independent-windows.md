# Keep the library available while searching or editing

This decision supersedes [0003](0003-panels-in-one-window.md).

A search result or a draft often needs to be compared with the library.
The single-window layout covered the list and blocked browsing until the
panel closed. The [window experiment](https://github.com/4ndrs/anitrack/issues/48)
showed that Slint can keep these tasks open side by side.

Find anime and the list entry editor each use a separate desktop window.
Account and Anime details remain sliding panels in the library. The
calendar and status picker stay attached to their fields. A fixed-size
dialog holds each confirmation so tiling window managers can float it.

Each window has its own selection and keyboard focus. A single session
owns the library, pending edits and worker queue. Find anime retains its
search for the current account and updates membership when the library
changes. An account change clears the search and invalidates late replies.

Only one draft can be open at a time. While the editor is open, progress
controls for its entry, manual sync and account changes are unavailable.
This protects a draft while other entries remain usable. Closing a
drawer or the search window leaves the draft alone. Closing the editor
or quitting asks before discarding changes. Additions and deletions
wait for the online result before the requesting window can close.
