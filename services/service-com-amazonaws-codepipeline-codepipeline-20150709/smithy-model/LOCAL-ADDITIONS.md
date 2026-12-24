# Local additions to the Smithy model snapshot

`com-amazonaws-codepipeline-codepipeline-20150709.json` in this directory is a
snapshot of the published CodePipeline model and is kept EXACTLY as shipped: it
is a third-party artefact consumed at build time by `#[smithy_macros::smithy]`,
so an edit there would be invisible to a reader of the crate's source and lost on
the next refresh.

The service admits five failure types the snapshot does not declare. They are
declared in this crate's own source instead, from the small overlay model
`local-additions.json` beside the snapshot, so the declaration is generated the
same way every modelled shape is — one member list, one set of constraint
traits, no hand-written schema or serializer. The same mechanism is used by
`services/service-com-amazonaws-xray-awsxray`
(`smithy-model/local-additions.json` +
`src/ops/types/update_trace_segment_destination_types.rs`) and by
`services/service-com-amazonaws-connectcampaigns-amazonconnectcampaignservice`,
whose overlay restates an operation input whose enforced constraint is not the
published one.

## `FailureDetails$type`

- **What AWS does**: a job worker reporting a failure
  (`PutJobFailureResult`, `PutThirdPartyJobFailureResult`) may classify it as any
  of eleven failure types — the six the snapshot declares plus
  `ReplicationFailed`, `InternalError`, `CancelInternalError`, `CancelFailed`
  and `CancelIgnored` — and a request naming a value outside that set is refused
  stating all eleven of them.
- **What the snapshot declares**: `com.amazonaws.codepipeline#FailureType` with
  `JobFailed`, `ConfigurationError`, `PermissionError`, `RevisionOutOfSync`,
  `RevisionUnavailable` and `SystemUnavailable` only, so a worker reporting a
  cancellation or a replication failure would have its well-formed call refused
  as a value outside the type, and the refusal of any other value would state a
  set short of what the service admits.
- **Where it is declared**: `src/ops/types/failure_details_types.rs` — the one
  structure that carries the type, so every operation that takes a
  `FailureDetails` admits the same set. The value catalogue is
  `ADMITTED_FAILURE_TYPES` beside it. The ORDER a refusal states the set in is
  not a property of the model and lives where every other value-set order of
  this service does, in `src/service/enum_value_sets.rs`.
- **What else is in the overlay**: only the shapes those members target, and
  only as much of each as codegen reads — the two strings their length bounds,
  restated exactly as the snapshot spells them.

`tests/all/enum_value_set_order.rs` pins both halves: every admitted value is
accepted by the worker planes, and a value outside the set is refused stating
the whole set. If the snapshot is ever refreshed with the five further failure
types, that suite still passes and the local declaration should then give way to
the modelled shape.
