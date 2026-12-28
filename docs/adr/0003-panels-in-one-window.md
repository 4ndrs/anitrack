# Show Find anime and the entry editor in one window

Superseded by [0004](0004-independent-windows.md).

This decision supersedes [0001](0001-native-find-anime.md) and
[0002](0002-editor-and-confirmation-lifetimes.md).

Slint shows Find anime and the entry editor as panels over the library.
AniTrack dims the library and blocks its controls while a panel is open.
The panel shares the main window's position and size.

The Find anime search session retains its query and results when the panel
closes. AniTrack uses current library membership when it reopens the panel
and resets the search on account change.

Each time the editor opens, it starts a fresh draft for the selected list
entry. Confirmations appear over the editor and preserve the draft while
the user decides. Choosing **Keep editing** returns to the same draft.
Closing the app with a changed draft also requires confirmation.
