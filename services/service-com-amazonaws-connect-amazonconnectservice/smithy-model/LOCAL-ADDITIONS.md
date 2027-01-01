# Local additions to the Smithy model snapshot

`com-amazonaws-connect-amazonconnectservice.json` in this directory is a snapshot of the
published Amazon Connect model and is kept EXACTLY as shipped: it is a third-party artefact
consumed at build time by `#[smithy_macros::smithy]`, so an edit there would be invisible to a
reader of the crate's source and lost on the next refresh of the snapshot.

One member this service SERVES is not declared by the published snapshot. The shape that
carries it is declared in this crate's own source instead, from a small overlay model beside
the snapshot (`local-additions.json`), so the declaration is generated the same way every
modelled shape is — one member list, one set of constraint traits, no hand-written schema or
serializer. The same mechanism is used by `services/service-com-amazonaws-aiops-aiops`
(`smithy-model/local-additions.json` + `src/ops/types/create_investigation_group_types.rs`),
by `services/service-com-amazonaws-cloudwatchomni-cloudwatchomnifrontend` and by
`services/service-com-amazonaws-eks-awswesleyfrontend`.

## `ContactFlow$IsDefault`

- **What AWS does**: a read of a flow (`DescribeContactFlow`) carries an `IsDefault` member
  beside the flow's other metadata, as the WORD rather than as a JSON boolean — the recorded
  read of a flow a caller created carries `"IsDefault": "false"`. A client that reads
  `response.ContactFlow.IsDefault` therefore gets a value, and one that distinguishes the
  flows the service provisions from the flows a caller created has something to read it from.
- **What the snapshot declares**: nothing — the published `ContactFlow` structure has no such
  member, so the generated wire type cannot carry it and the member is dropped on the way out.
- **Where it is declared**: `src/ops/types/contact_flow_wire.rs`, which holds the ONE
  `ContactFlow` type of this crate and names `local-additions.json` as the model it is
  generated from. The module is DECLARED from `src/ops/types_local/mod.rs` (reached as
  `crate::service::types_local`), not from the `@generated` `types/mod.rs`, which a model
  update rewrites listing only the modules the generator rendered; the generated
  `shared_types.rs` re-exports the type, so every module rendered against the snapshot
  resolves `ContactFlow` through `types/mod.rs` as before. The overlay restates
  `ContactFlow` against the snapshot's own members and targets, with `IsDefault`
  added last and targeting the snapshot's own unconstrained `String` — the type the recorded
  value has. Every other member, every length bound, pattern and enum is the snapshot's own,
  so that one member is the only thing this declaration decides for itself.
- **Where the value comes from**: `ContactFlowRecord::is_default` in `src/state.rs`, set when
  the flow is stored — true for the DEFAULT flows an instance is provisioned with
  (`DEFAULT_CONTACT_FLOWS`), false for the samples beside them and for every flow a caller
  creates. It is read off the stored flow, never taken from the request.
- **What is NOT in the overlay**: `ContactFlowSummary`, which `ListContactFlows` returns, and
  every other shape of the flow plane; they keep the snapshot's own declaration, since no
  recorded listing carries this member.

`tests/all/contact_flow_and_queue_mutations.rs` pins the member on the wire — that a read of
each provisioned default flow, of each sample and of a caller-created flow reports the value
the stored flow carries. `tests/all/contact_flow_overlay.rs` pins the arrangement itself:
that a flow read reports only the members this declaration carries, and that the overlay
still restates the snapshot — every restated shape is compared declaration for declaration,
and `ContactFlow` must differ from the snapshot's by exactly `IsDefault`. A refreshed
snapshot that adds a member, declares `IsDefault` itself, or changes a target, value set or
constraint fails there rather than silently narrowing what a flow read reports.

## Retiring the overlay

A declaration here SHADOWS the snapshot's shape of the same name, so while the overlay stands,
a refresh that adds a member to `ContactFlow`, or re-marks one, has to be mirrored into
`local-additions.json` — nothing else reads the refreshed member list. That is the whole cost
of keeping it, and it is why the overlay holds no more than that one shape and the shapes it
targets.

The overlay exists for the one member, so retire it once the published model declares
`ContactFlow$IsDefault`: delete `src/ops/types/contact_flow_wire.rs` with its `mod` line in
`src/ops/types_local/mod.rs`, leave the declaration the generator renders into
`shared_types.rs` in place of that file's re-export, delete `local-additions.json`, and
delete this file. Run the suites above afterwards, because they decide what a flow read
reports.

## After a model refresh

The module's `mod` line is out of the generator's reach, so the crate keeps building through
it. What a refresh does rewrite is `src/ops/types/shared_types.rs`, into which the generator
renders a `ContactFlow` of its own — which the compiler rejects, because that module loads
the snapshot alone and the snapshot declares no `IsDefault`. Drop the rendered declaration
and leave the re-export of the local one in its place, then restate in
`local-additions.json` whatever members the refreshed snapshot added, which is what the
overlay test above asks for.

Two more edits of that same file a refresh takes back with it, for the same reason — the
generator renders `shared_types.rs` from the model and nothing else:

- the rendered `GranularAccessControlConfiguration`, which shadows the one
  `src/ops/types/granular_access_control_wire.rs` declares for the member the service reports
  and the snapshot does not declare. Drop the rendered declaration as above, or the crate
  carries two types of that name. That module's `mod` line lives in
  `src/ops/types_local/mod.rs` beside the one above, for the same reason: a refresh rewrites
  the `@generated` `types/mod.rs` from the model and drops a hand-written module's
  declaration from it. Because it is declared from there, the module reaches the modelled
  shape it targets by its own path (`crate::ops::types::DataTableAccessControlConfiguration`)
  rather than through `super`, which is that declaring module.
- `skip_validation = ["Queues", "RoutingProfiles"]` on the rendered `Filters`. Those two
  members' `@length` is judged by the v1 metric handlers, which state the limit in Amazon
  Connect's own sentence (`src/state/metric_requests.rs`); rendered without it, the request
  boundary refuses the same requests first, in its member-path envelope under another error
  shape. `tests/all/metric_filter_resource_bounds.rs` decides that one on the wire.

A refresh also renders a declaration of the hand-written module into the `@generated`
`types/mod.rs` itself (`mod local;` beside `pub use local::*;`). That is the same module
`src/service.rs` declares, so the files below it are loaded under two module paths and
`clippy::duplicate_mod` fires; the declaration in `src/service.rs` carries the `allow` for it
and says why. Do not delete that declaration in favour of the generated one: it is what keeps
the crate building through a later refresh that renders no declaration of its own.
