# Local Markdown issue tracker

Specs live at `.scratch/<feature>/spec.md`. Each issue gets its own file at `.scratch/<feature>/issues/<NN>-<slug>.md`, numbered from `01`. Record triage state on a `Status:` line near the top using `triage-labels.md`. Append discussion under `## Comments`.

To publish a spec or ticket, create the appropriate file and any parent directories it needs. To fetch a ticket, read the referenced path or locate its issue number.

## Wayfinding

For `/wayfinder`, keep the map at `.scratch/<effort>/map.md` and its tickets under `.scratch/<effort>/issues/`. Record each ticket's `Type:` (`research`, `prototype`, `grilling`, or `task`) and list dependencies on a `Blocked by: NN, NN` line. A ticket is unblocked when every dependency has `Status: resolved`.

Pick the lowest-numbered open, unblocked, unclaimed ticket and save `Status: claimed` before starting. To resolve it, add an `## Answer`, set `Status: resolved`, and append a summary and link to the map's Decisions-so-far section.
