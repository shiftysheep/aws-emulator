# Local additions to the Smithy model snapshot

`com-amazonaws-neptunegraph-amazonneptunegraph.json` in this directory is a snapshot of the
published Amazon Neptune Graph model and is kept EXACTLY as shipped: it is a third-party
artefact consumed at build time by `#[smithy_macros::smithy]`, so an edit there would be
invisible to a reader of the crate's source and lost on the next refresh of the snapshot.

`local-additions.json` beside it is the overlay model such an edit would otherwise have to be
made in: a shape declared there is generated the same way every modelled shape is — one
member list, one set of constraint traits, no hand-written schema, serializer or validator.
The same mechanism is used by `services/service-com-amazonaws-invoicing-invoicing`
(`smithy-model/local-additions.json` +
`src/ops/types/create_procurement_portal_preference_request.rs`) and by
`services/service-com-amazonaws-connect-amazonconnectservice`.

## The one local addition: the compute member of the two graph-minting requests

The overlay carries the two requests that MINT a graph — `CreateGraphInput` and
`RestoreGraphFromSnapshotInput` — restated so `computeConfiguration` is a member a request
may omit.

- **What the snapshot declares**: `computeConfiguration` is `@required` AND
  `@clientOptional` on both requests, and on every graph record they answer with
  (`smithy_query(query="shape",shape="CreateGraphInput")`).
- **What the service serves**: a request names the graph's compute through EITHER that member
  or the `provisionedMemory` beside it, which is `@deprecated` ("ProvisionedMemory is
  deprecated. Use ComputeConfiguration instead.") rather than removed and still documents the
  memory "to use for the graph. Min = 16". `@clientOptional` is what says so: no generated
  client may be made to send the required member, which is exactly what keeps the deprecated
  spelling reachable, and the graph record's own `provisionedMemory` is documented as
  carried "for backward compatibility". A restore that names neither member comes up with the
  compute the snapshot captured.
- **What would happen without the overlay**: the request boundary reads `@required` as "error
  if absent", so every request naming the compute the deprecated way would be refused before
  any handler ran, in the framework's absent-member envelope, and the rule that pairs the two
  members (`crate::state::compute_member_clauses`, `crate::state::compute_not_named_clause`)
  would never be reached.
- **Where it is declared**: `src/ops/types/graph_compute_boundary.rs` — a HAND-WRITTEN module
  (a file at a generated path without the `@generated` marker, declared from
  `src/ops/types_local/mod.rs`) — generates `BoundaryCreateGraphInput` and
  `BoundaryRestoreGraphFromSnapshotInput` from the overlay, so `src/ops/create_graph.rs` and
  `src/ops/restore_graph_from_snapshot.rs` take their `Input` and `INPUT_SCHEMA` from it. The
  generated `create_graph_types.rs` and `restore_graph_from_snapshot_types.rs` keep the
  operations' OUTPUT shapes, which the snapshot declares as this service answers them: every
  stored graph HAS one compute configuration, so the member is reported on every graph record
  and on every listing summary.
- **What else the overlay carries**: every shape those two requests' members reach, restated
  against the snapshot's own targets and constraint traits, so the overlay is a model in its
  own right and no bound is lost in the move; and the two operations, for the one fact a
  request schema reads off an operation — the `@http` method and URI, which is what fills the
  restore's `snapshotIdentifier` path label.

`tests/all/compute_configuration_overlay.rs` checks this overlay against the snapshot shape
by shape: every shape it restates must match the snapshot's own declaration (documentation
aside), with the `@required` on that one member as the single difference, and it drives that
difference over the wire for each operation and each spelling of the compute. A failing case
there after a snapshot refresh means the shape has to be RE-COPIED out of the refreshed
snapshot — not that the assertion should be relaxed. `tests/all/graph_compute_configuration.rs`
decides what each spelling then stores and reports.

## Retiring the overlay

A declaration here SHADOWS the snapshot's shape of the same name, so while the overlay
stands, a refresh that adds a member to either request, or re-marks one, has to be mirrored
into `local-additions.json` — nothing else reads the refreshed member list. That is the whole
cost of keeping it, and it is why the overlay holds no more than those two requests, the
shapes they reach and the two operations' HTTP bindings.

Retire it once the published model stops requiring `computeConfiguration` on a request, or
stops declaring `provisionedMemory` on one: delete `src/ops/types/graph_compute_boundary.rs`
with its `mod` line in `src/ops/types_local/mod.rs` and the `types_local` declaration in
`src/service.rs`, point both handlers back at the generated `*_INPUT_SCHEMA` and input type,
delete `local-additions.json`, and delete this file. Run the two suites above afterwards,
because they decide what a minting request may name its compute through.

## After a model refresh

The hand-written module's `mod` line is out of the generator's reach, so the crate keeps
building through it. What a refresh rewrites is `src/ops/types/create_graph_types.rs` and
`src/ops/types/restore_graph_from_snapshot_types.rs` — the generated inputs beside the
boundary ones, which nothing reads once the handlers name the boundary types, and the outputs
which they do. The overlay suite above is what says whether the restatement still follows the
refreshed snapshot.
