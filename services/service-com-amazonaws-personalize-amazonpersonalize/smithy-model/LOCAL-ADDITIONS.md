# Local additions to the Smithy model snapshot

`com-amazonaws-personalize-amazonpersonalize.json` in this directory is a snapshot of the
published Amazon Personalize model and is kept EXACTLY as shipped: it is a third-party
artefact consumed at build time by `#[smithy_macros::smithy]`, so an edit there would be
invisible to a reader of the crate's source and lost on the next refresh of the snapshot.

One shape of this service differs on the wire from what the snapshot declares. The
declaration that carries it lives in this crate's own source and names a small overlay model
beside the snapshot (`local-additions.json`), so it is generated the same way every modelled
shape is — one member list, one set of constraint traits, no hand-written schema, serializer
or validator. The same mechanism is used by
`services/service-com-amazonaws-cloudwatchlogs-logs-20140328`
(`smithy-model/local-additions.json` + `src/ops/types/shared_types.rs`) and by
`services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921`.

## `MetricAttribution` carries `publishEventsMetricToS3`

- **What AWS does**: `DescribeMetricAttribution` reports, beside the rest of the
  attribution, a boolean saying whether the attribution's events are published to Amazon S3.
  The member is always present, and it is `false` for an attribution created without that
  publishing — which is every attribution, since no member of `CreateMetricAttribution` or
  `UpdateMetricAttribution` asks for it. A client that reads the flag to decide whether
  attribution events are being published therefore reads a boolean rather than a null.
- **What the snapshot declares**: `MetricAttribution` with its eight other members only, so
  the member could not be reported at all and a read of a stored attribution omitted it.
- **Where it is declared**: `src/ops/types/describe_metric_attribution_types.rs`, naming
  `local-additions.json`, which restates the structure against the snapshot's own member
  targets with that one member added, carrying `@default false` so it is materialised on
  every read.

## What else is in the overlay

Only the shapes that member list targets, and only as much of each as codegen reads: `Name`,
`Arn`, `Status`, `Date` and `FailureReason`, each with the constraint traits the snapshot
spells for it, and `MetricAttributionOutput`, of which codegen reads only that it is a
structure — the type that carries it is generated from the snapshot, and a nested structure
serializes through its own declaration.

`tests/all/dataset_group_lifecycle/metric_attributions.rs` pins the member on the wire. If
the snapshot is ever refreshed with it, the local declaration should give way to it: drop
the `model = …` argument from the declaration and delete the overlay.
