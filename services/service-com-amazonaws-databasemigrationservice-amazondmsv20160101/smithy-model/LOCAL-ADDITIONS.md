# Local additions to the Smithy model snapshot

`com-amazonaws-databasemigrationservice-amazondmsv20160101.json` in this
directory is a snapshot of the published AWS Database Migration Service model and
is kept EXACTLY as shipped: it is a third-party artefact consumed at build time
by `#[smithy_macros::smithy]`, so an edit there would be invisible to a reader of
the crate's source and lost on the next refresh of the snapshot.

AWS answers three of this service's shapes with a member WIDER than that snapshot
declares: a member the recorded response carries is absent from the snapshot's
member list. Such a shape is declared in this crate's own source instead, from a
small overlay model beside the snapshot (`local-additions.json`), so the
declaration is generated the same way every modelled shape is — one member list,
one set of constraint traits, no hand-written schema and no hand-written
serializer. The same mechanism is used by
`services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921`
(`smithy-model/local-additions.json` + `src/ops/types/image_types.rs`), by
`services/service-com-amazonaws-applicationsignals-applicationsignals` and by
`services/service-com-amazonaws-arczonalshift-percdataplane`.

## `ReplicationSubnetGroup.ReplicationSubnetGroupArn`

- **What AWS does**: every answer that carries a replication subnet group carries
  the group's own Amazon Resource Name beside it —
  `arn:aws:dms:<region>:<account-id>:subgrp:<identifier>`. The recorded
  `CreateReplicationSubnetGroup` response of the `simparity-wire-aws-v1` corpus
  carries `ReplicationSubnetGroup.ReplicationSubnetGroupArn` on the successful
  create, and a client that tags the group, references it by ARN or stores that
  ARN in its own state reads it from there rather than composing one itself.
- **What the snapshot declares**: `ReplicationSubnetGroup` with
  `ReplicationSubnetGroupIdentifier`, `ReplicationSubnetGroupDescription`,
  `VpcId`, `SubnetGroupStatus`, `Subnets`, `SupportedNetworkTypes` and
  `IsReadOnly`, and no member for the group's ARN.
- **Where it is declared**: `src/ops/types/replication_subnet_group_wire.rs`,
  generated from `local-additions.json`, which restates the shape with that
  member (a string) beside the seven the snapshot declares, each against the
  snapshot's own target, so every constraint is captured exactly as the snapshot
  spells it. `src/ops/types/shared_types.rs` — which is rendered from the
  snapshot — therefore declares every other multi-operation shape but not this
  one, and `types/mod.rs` re-exports the local declaration like any other, so
  `ReplicationSubnetGroup` resolves unchanged wherever it is named.
- **What the member carries**: the ARN derived and persisted with the group's own
  record when it was created (`crate::state::ReplicationSubnetGroupRecord::arn`,
  built by `crate::state::dms_arn` from the Region the request was signed for and
  the identifier the group is stored under), reported by the one serializer every
  reading of a group goes through
  (`crate::state::ReplicationSubnetGroupRecord::to_shape`), so the create, a
  describe and the group a replication instance reports all carry the same value.

## `EventSubscription.EventSubscriptionArn`

- **What AWS does**: every answer that carries an event notification subscription
  carries the subscription's own Amazon Resource Name beside it —
  `arn:aws:dms:<region>:<account-id>:es:<subscription-name>`. The recorded
  `CreateEventSubscription`, `DescribeEventSubscriptions`,
  `ModifyEventSubscription` and `DeleteEventSubscription` responses of the
  `simparity-wire-aws-v1` corpus all carry
  `EventSubscription.EventSubscriptionArn`, and a client that tags the
  subscription, references it by ARN or hands that ARN to another service reads
  it from there rather than composing one itself.
- **What the snapshot declares**: `EventSubscription` with `CustomerAwsId`,
  `CustSubscriptionId`, `SnsTopicArn`, `Status`, `SubscriptionCreationTime`,
  `SourceType`, `SourceIdsList`, `EventCategoriesList` and `Enabled`, and no
  member for the subscription's ARN.
- **Where it is declared**: `src/ops/types/event_subscription_wire.rs`,
  generated from `local-additions.json`, which restates the shape with that
  member (a string) beside the nine the snapshot declares, each against the
  snapshot's own target, so every constraint — the lists' member targets and
  `xmlName`s, and the boolean's `false` default — is captured exactly as the
  snapshot spells it. `src/ops/types/shared_types.rs` — which is rendered from
  the snapshot — therefore declares every other multi-operation shape but not
  this one, and `types/mod.rs` re-exports the local declaration like any other,
  so `EventSubscription` resolves unchanged wherever it is named.
- **What the member carries**: the `es` ARN built from the subscription's own
  record (`crate::state::EventSubscriptionRecord::arn`, built by
  `crate::state::dms_arn` from the Region the request was signed for and the name
  the subscription is stored under), reported by the one serializer every reading
  of a subscription goes through
  (`crate::state::EventSubscriptionRecord::to_shape`), so the create, the modify,
  the delete and a describe all carry the same value.

## `EndpointSetting.ServerlessObject`

- **What AWS does**: every entry of the `DescribeEndpointSettings` catalog names
  which object of DMS Serverless that setting may be configured on —
  `DataProvider`, `MigrationProject`, `ReplicationConfig` or `NotSupported`. A
  client that groups an engine's settings to build a serverless configuration
  reads that placement from the answer rather than deciding it itself, and every
  recorded `DescribeEndpointSettings` response of the `simparity-wire-aws-v1`
  corpus carries it on each setting.
- **What the snapshot declares**: `EndpointSetting` with `Name`, `Type`,
  `EnumValues`, `Sensitive`, `Units`, `Applicability`, `IntValueMin`,
  `IntValueMax` and `DefaultValue`, and no member for the serverless object.
- **Where it is declared**: `src/ops/types/endpoint_setting_wire.rs`, generated
  from `local-additions.json`, which restates the shape with that member (a
  string) beside the nine the snapshot declares, each against the snapshot's own
  target, so the value set of `EndpointSettingTypeValue` and the member target of
  `EndpointSettingEnumValues` are captured exactly as the snapshot spells them.
  `src/ops/types/describe_endpoint_settings_types.rs` — which is rendered from the
  snapshot — therefore declares the operation's input and output but not this
  shape, and `types/mod.rs` re-exports the local declaration like any other, so
  `EndpointSetting` resolves unchanged wherever it is named.
- **What the member carries**: the placement held with the setting's own catalog
  record (`crate::state::EndpointSettingRecord::serverless_object`, stated per
  setting — and per engine where two engines reading one settings structure place
  a shared setting differently — by `crate::state::endpoint_setting_catalog`, and
  read off what the setting configures where that catalog states none), reported
  by the one projection every reading of the catalog goes through
  (`crate::state::EndpointSettingRecord::to_shape`).

## What else is in the overlay

Only the shapes those member lists target, and only as much of each as codegen
reads: `String`, `BooleanOptional`, `IntegerOptional` and `Boolean` as the
snapshot declares them (no constraint traits on the first three, the `false`
default on the last), `EndpointSettingTypeValue` as the enumeration it is with
the snapshot's own four values, `EndpointSettingEnumValues`, `StringList`,
`SubnetList`, `SourceIdsList` and `EventCategoriesList` as the lists they are with
the snapshot's own member target and `xmlName`, and `Subnet`
— reached only as a nested structure, where codegen takes the member list from
the nested shape's own Rust type, generated from the snapshot in
`src/ops/types/shared_types.rs` — declared as the structure it is with no member
of it restated.

`tests/all/subnet_group_arn.rs` pins the subnet group's member on the wire over a
set of identifiers and Regions, and `tests/all/subnet_group_handle.rs` holds
every reading of a group to the member set including it;
`tests/all/event_subscription_arn.rs` does the same for the subscription's
member, over every operation that reports a subscription, and pins the overlay's
`EventSubscription` against the snapshot's own declaration;
`tests/all/endpoint_settings_report.rs` holds every entry of the settings catalog
to carrying a serverless object, over the engines of every settings family. If the
snapshot is ever refreshed WITH one of these members, that shape's local
declaration should give way to the modelled shape: delete the local module and its
overlay entry and let the snapshot declare the shape again.
