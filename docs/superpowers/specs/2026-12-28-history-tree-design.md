# LiteRust 0.22.0 / Time Machine (#1)

## User contract
The user wants actual interactive branching browser history in addition to the familiar chronological list. Example: open A, navigate to B, go back to A, navigate to C; B and C remain separate children of A even if the normal Forward stack has changed.

## Approaches
- Group by URL/time or reconstruct from old list: simple, but invents edges and collapses repeated visits. Rejected.
- Persist a bounded forest of confirmed navigation occurrences alongside the existing list, using platform-specific confirmed document navigation signals, with explicit unlinked roots for unknown origin. Chosen; independent visit IDs and preserved old flat list prevent fabricated relationships.
- Record complete page state: unnecessary for history tree, adds private data, storage and compatibility risk. Not in scope of #1.

## Product and constraints
- List and Tree controls, RU/EN, search URLs/titles, collapsible nodes, connector lines, keyboard navigation, pan/zoom, explicit open, readable narrow layout. No automatic visits/network. A selected historical node reopens its address, not a saved copy of its old DOM.
- Existing old linear visits remain untouched. No attributed edges without confirmed source identity; same-URL visits are independently identified. Clearly distinguish supported/unknown navigation.
- Graph cap 1500 nodes and 512 KiB encoded conservative budget; keep 8 MiB total profile cap, do not discard unrelated profile data. Numeric IDs never reused after clear, JS-safe or strings. Independent runtime scope per window/workspace/tab/controller/recording epoch; history off and private sessions do not record. Clear invalidates pending records and both ordinary/automatic recovery snapshots. No site content, passwords or cookies captured.
- On Windows use successful top-level NavigationStarting/Completed paired by native navigation ID; unsupported signals produce no invented relationships. Redirects and reloads tested separately. No third-party websites or user profile in tests.
- Work in draft branch based on verified 0.21.1-alpha.5. No stable release until all 16 feature acceptance gates, CI, native installer and user approval.
