# GitHub Issues

Track issues and specs in `4ndrs/anitrack` using `gh`. Before creating
the first issue in a session, check `gh repo view --json nameWithOwner`.
If the target differs, confirm it with the user.

- Publish with `gh issue create --title "..." --body-file -`.
- Fetch with `gh issue view <number> --json number,title,body,labels,comments`.
- List with `gh issue list --state open` and optional `--label` filters.
- Change labels with `gh issue edit <number> --add-label` or `--remove-label`.
- Explain the resolution with `gh issue comment <number> --body "..."` before
  running `gh issue close <number>`.

Use GitHub sub-issues and blocking dependencies when available. Otherwise,
put `Part of #<parent>` and `Blocked by: #<number>` at the top of the child
issue as needed. Work can start when all blockers are closed.

For `/wayfinder`, label the map `wayfinder:map` and each child
`wayfinder:<type>`. Claim the first open, unassigned, unblocked child
in map order with `gh issue edit <number> --add-assignee @me`.
After closing it, link the result under the map's `## Decisions so far`.

## Pull requests as a triage surface

**PRs as a request surface: no.**
