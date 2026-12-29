# Local additions to the Smithy model snapshot

`com-amazonaws-medialive-medialive.json` in this directory is a snapshot of the
published MediaLive model and is kept EXACTLY as shipped: it is a third-party
artefact consumed at build time by `#[smithy_macros::smithy]`, so an edit there
would be invisible to a reader of the crate's source and lost on the next
refresh.

AWS answers some operations with members that snapshot does not declare. Each is
declared in this crate's own source instead, from the small overlay model
`local-additions.json` beside the snapshot, so the declaration is generated the
same way every modelled shape is — one member list, one set of constraint
traits, no hand-written schema or serializer. The same mechanism is used by
`services/service-com-amazonaws-workspaces-workspacesservice`
(`smithy-model/local-additions.json` +
`src/ops/types/workspace_properties_types.rs`).

## `SdiSource$Tags`

- **What AWS does**: an operation that reports an SdiSource reports the source's
  tag set with it. Recorded in the `simparity-wire-aws-v1` wire fixtures
  `medialive-sdi-source-lifecycle` (step `task#1`),
  `medialive-sdi-source-quad-mode-transition` (step `task#1`) and
  `medialive-sdi-source-update-changes-type` (step `task#1`), whose
  `CreateSdiSource` body carries `sdiSource.tags` — the empty map, for a create
  that named no tags.
- **What the snapshot declares**: `com.amazonaws.medialive#SdiSource` with seven
  members (`Arn`, `Id`, `Inputs`, `Mode`, `Name`, `State`, `Type`), none of them
  `Tags`.
- **Where it is declared**: `src/ops/types/sdi_source_types.rs`, whose
  `SdiSource` is the single type every operation of this crate reports a source
  through (`CreateSdiSource`, `DescribeSdiSource`, `UpdateSdiSource`,
  `DeleteSdiSource`). It is generated from `local-additions.json`, which restates
  the seven modelled members — with their own targets and `jsonName`s, so every
  enum value and the wire spelling of each key is captured exactly as the
  snapshot spells it — and adds the eighth, targeting the snapshot's own
  `com.amazonaws.medialive#Tags` map.
- **What else is in the overlay**: only the shapes those eight members target,
  and only as much of each as codegen reads — the three enums carry their values
  (that is what validation enforces), the map and the list their key, value and
  member targets, and `__string` its type.

`tests/all/sdi_source_tags_and_statuses.rs` pins both halves: the member on the
wire (the tag set a create reports, tracking the tag writers and agreeing with
`ListTagsForResource`), and that a reported source carries no key outside the
eight the overlay declares. If the snapshot is ever refreshed with `Tags`, the
local declaration should give way to the modelled shape.

## The MediaLive Anywhere resource responses' `Tags`

- **What AWS does**: an operation that reports a Network, a Cluster or a
  ChannelPlacementGroup reports that resource's tag map with it. Recorded in the
  `simparity-wire-aws-v1` wire fixtures `medialive-anywhere-cluster-without-nodes-refusals`
  (steps `setup#2` CreateNetwork, `setup#3` CreateCluster, `task#4`
  DescribeCluster, `task#10` DeleteCluster, `task#13` DescribeNetwork),
  `medialive-cluster-alerts-on-a-node-less-cluster` (step `task#13`
  DeleteNetwork), `medialive-anywhere-network-lifecycle` (UpdateNetwork) and
  `medialive-channel-placement-group-lifecycle`, whose bodies all carry `tags` —
  the empty map for a resource created with no tags.
- **What the snapshot declares**: the twelve per-operation response shapes
  (`CreateNetworkResponse`, `DescribeNetworkResponse`, `UpdateNetworkResponse`,
  `DeleteNetworkResponse` and the same four for a Cluster and for a
  ChannelPlacementGroup) with seven or eight members each, none of them `Tags`.
  The LISTING's own summary shapes (`DescribeNetworkSummary`,
  `DescribeClusterSummary`, `DescribeChannelPlacementGroupSummary`) are NOT
  shadowed: the recorded listings carry no tag map.
- **Where it is declared**: `src/ops/types/anywhere_resource_types.rs`, whose
  twelve types are the single ones this crate reports those resources through.
  They are generated from `local-additions.json`, which restates each shape's
  modelled members — with their own targets and `jsonName`s — and adds `Tags`,
  targeting the snapshot's own `com.amazonaws.medialive#Tags` map.
- **What else is in the overlay**: only the shapes those members target, and only
  as much of each as codegen reads.

`tests/all/anywhere_resource_tags.rs` pins the member on the wire for all three
resources: the map every create, describe, update and delete reports, agreeing
with `ListTagsForResource` and following the tag writers.

`tests/all/overlay_model_follows_the_snapshot.rs` pins the overlay against the
snapshot the other way round: every shape the overlay copies restates the
snapshot's shape type, member targets and wire names, enum value set and
collection targets, the overlay carries the whole closure codegen reads, and the
type it renders is the one every operation reports a source through. A refresh
that moves any of those fails there rather than leaving the crate serving a wire
the model no longer describes.

## Keeping the two models in step

Two things follow from the overlay being a second model file:

- The scaffold generator renders the service's types from the snapshot AND this
  overlay together, so a refresh can write a shadowed shape back into the
  `@generated` module it belongs to, carrying the member the overlay adds. That
  rendering cannot compile: the module it lands in is generated against the
  snapshot alone, which declares neither the member nor its target. Each shadowed
  shape therefore stays declared once — `SdiSource` in
  `src/ops/types/sdi_source_types.rs`, the twelve Anywhere resource responses in
  `src/ops/types/anywhere_resource_types.rs` — against the overlay, and the
  duplicate a refresh writes into the generated module is removed, leaving the
  comment that points at this file.
  `tests/all/type_declarations_against_the_model.rs` and
  `tests/all/modelled_shape_coverage.rs` pin that: the first reads every
  declaration out of the crate's source and judges it against the document it
  names, the second walks each operation's closure in the model and judges the
  crate's declarations against it, so neither a duplicate nor a shape left
  undeclared survives a refresh.
- `smithy_model!` reads the overlay during macro expansion, and a file a proc
  macro reads is invisible to cargo. Both modules therefore
  `include_str!` the overlay as well, so editing it recompiles the declarations —
  and the value sets they validate against — rather than leaving the previous
  build's constraints in place.
