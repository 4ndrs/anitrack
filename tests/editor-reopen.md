# Reopen the entry editor after Cancel

In an isolated desktop session, run `cargo run --locked --features demo`.
Open the **Completed** tab and choose two different fictional list entries.

1. Open the first entry with its pencil button. Select **Cancel** without
   changing a field. Verify the library accepts input again.
2. Open the second entry immediately. Verify that the editor is visible,
   shows the second title and fields, and blocks interaction with the library.
3. Alternate between the entries at least ten times, selecting **Cancel**
   each time. Pause for several seconds before one reopening.
4. Open an entry, type a note and select **Cancel**. Choose **Keep editing**
   and verify the note remains in the same draft. Cancel again and confirm
   discarding the draft. Reopen the entry and check that its saved note
   is restored.
5. With a changed draft, try quitting from the desktop or with the app's quit
   shortcut. Choose **Keep editing** and verify the draft is still open.
   Quit again and confirm discarding the draft. Verify that AniTrack exits.
