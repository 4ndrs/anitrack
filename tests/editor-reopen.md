# Reopen the native editor after Cancel

Run `dx serve --desktop` with two cached entries. This check needs a desktop session because a hidden webview can stop processing updates.

1. Open the first entry with its pencil button. Move the editor and click Cancel without changing a field.
2. As soon as the library unlocks, open the second entry. Verify the editor is visible above the library, retains its position where supported, and shows the second title and fields.
3. Alternate between the entries at least ten times, using Cancel each time. Also try leaving the window hidden for several seconds. Every Cancel should unlock the library.
4. Open an entry, type a note and click Cancel. Choose Keep editing and verify the note remains. Cancel again and discard the draft.
5. Close the main window with the editor hidden. Verify the application exits.
