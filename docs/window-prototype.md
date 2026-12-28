# Independent windows experiment

This branch revisits [ADR 0003](adr/0003-panels-in-one-window.md) in the offline
demo. Can you look up a title or keep a draft open while browsing your list?
The normal build still uses the layout in ADR 0003.

```sh
cargo run --locked --features demo
```

Use the arrows at the bottom of the library, or the left and right arrow keys
outside the search field. Close the editor before switching. The same sample
library carries over between layouts. Restarting restores the original data.
Account and Anime details keep their sliding side panels in all three layouts.

| Layout | Find anime | List entry editor | Delete and discard |
| --- | --- | --- | --- |
| A · Separate windows | Window | Window | Compact dialog |
| B · Mixed | Window | In the library | Over the editor |
| C · In-app panels | In the library | In the library | Over the editor |

The demo starts in A. Append `-- --mixed` or `-- --panels` to the command
to start in B or C.

## Try it

1. Open **Find anime** and search for `ferry`. Select a result. In A and B
   you can keep the preview open while filtering the library. Close and
   reopen Find anime to check the search and selection.
2. In A, edit a title and change its notes. Open the same title's details
   in the library. Save and check that the drawer reflects the change.
3. Edit another entry and press Escape with an unsaved draft. Choose
   **Keep editing**. Try **Delete**, then cancel. Closing the library with
   an unsaved draft also asks before quitting.
4. Compare with B and C. Open Account and click a cover in each layout.
   Both drawers should still slide over the library.

## Findings and limits

A keeps browsing available during an edit. One draft can be open at a time.
The library disables progress changes for the entry being edited. Closing
a drawer leaves the draft alone. **View in list** waits until the library
is uncovered. The calendar and status picker stay with the editor.

On a private Sway desktop, resizable confirmation windows took up an entire
tile. A fixed-size prompt floated above the two windows. On macOS, centering
needed the requested window size and the parent display's scale factor.
The desktop environment controls final placement and focus.

Run `cargo test --locked --features demo` to exercise the window flows.
The experiment uses an in-memory library. A production port would need to
route background sync, account changes and errors to the right windows.
The demo cannot validate those interactions.
