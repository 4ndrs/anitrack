# Keep library interaction under AniTrack’s control

Superseded by [0003](0003-panels-in-one-window.md).

Find anime uses a transient native window so the desktop can group it with the main window. AniTrack dims the library and blocks its controls itself because native modality can also prevent moving or closing the main window. The hidden search window retains results for the current account, so the main window sends fresh library membership on every reopening and ends the session when the account changes.
