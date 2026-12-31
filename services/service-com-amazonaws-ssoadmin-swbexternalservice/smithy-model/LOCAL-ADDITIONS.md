# Local additions to the Smithy model snapshot

`com-amazonaws-ssoadmin-swbexternalservice.json` in this directory is the
UPSTREAM model of this service and is kept EXACTLY as the model update wrote
it: it is a third-party artefact consumed at build time by
`#[smithy_macros::smithy]`, so an edit there would be invisible to a reader of
the crate's source and lost on the next refresh.

AWS answers several of this service's reads with a member set WIDER than that
snapshot declares. Those shapes are declared from a small overlay model
beside the snapshot (`local-additions.json`), so the declaration is generated
the same way every modelled shape is — one member list, one set of constraint
traits, no hand-written schema or serializer. The same mechanism is used by
`services/service-com-amazonaws-gameliftstreams-gameliftstreams`
(`smithy-model/local-additions.json` +
`src/ops/types/get_stream_group_types/overlay.rs`) and by
`services/service-com-amazonaws-dynamodb-dynamodb-20120810`.

## `InstanceMetadata.State` on every served instance view

- **What AWS does**: every read that reports an Identity Center instance view —
  each `ListInstances` entry, and the `Instance` envelope below — carries a
  `State` structure whose single `Name` is that instance's own lifecycle value,
  beside the `Status` member the snapshot declares.
- **What the snapshot declares**: `InstanceMetadata` with `InstanceArn`,
  `IdentityStoreId`, `IdentityStoreArn`, `OwnerAccountId`, `Name`,
  `CreatedDate`, `Status`, `StatusReason`, `PrimaryRegion` and `Regions`, and
  no member for that structure.
- **Where it is declared**: `src/ops/types/list_instances_types/overlay.rs`,
  generated from `local-additions.json`, which restates the shape with that one
  member against the snapshot's own member targets. What `State` carries is read
  from the one field the instance's status lives in
  (`crate::state::Instance::state`), so the two views of one instance's
  lifecycle cannot disagree.

## `DescribeInstanceResponse.Instance`, the instance envelope

- **What AWS does**: `DescribeInstance` answers with the instance VIEW above as
  an `Instance` member, beside the flat members it reports, and reports the
  instance's trusted-identity-propagation setting as a
  `SimplifiedTrustedIdentityPropagationEnabled` boolean beside them.
- **What the snapshot declares**: `DescribeInstanceResponse` with those flat
  members only (`InstanceArn` … `DelegatedAdministrators`), and neither the
  envelope nor that boolean. Every one of them is restated in the overlay: a
  member left out of the shape the response is generated from is dropped from
  the wire whatever the handler fills in, which is what
  `tests/all/listed_instance_state_beside_the_modelled_members.rs` reads off
  both the overlay document and the generated shape.
- **Where it is declared**: `src/ops/types/describe_instance_types/overlay.rs`,
  generated from `local-additions.json`. Both views are projected from the one
  instance record the handler read, so they cannot disagree, and the boolean is
  the property the record holds
  (`crate::state::Instance::simplified_trusted_identity_propagation_enabled`).

## `Application.AssignmentConfig` on every served application view

- **What AWS does**: every read that reports an application — each
  `ListApplications` entry, and the `Application` envelope below — carries an
  `AssignmentConfig` structure whose single `AssignmentRequired` is that
  application's own assignment configuration, the one
  `GetApplicationAssignmentConfiguration` reports.
- **What the snapshot declares**: `Application` with `ApplicationArn`,
  `ApplicationProviderArn`, `Name`, `ApplicationAccount`, `InstanceArn`,
  `IdentityStoreArn`, `Status`, `PortalOptions`, `Description`, `CreatedDate`
  and `CreatedFrom`, and no member for that structure.
- **Where it is declared**: `src/ops/types/list_applications_types/overlay.rs`,
  generated from `local-additions.json`. What it carries is read from the one
  field the application's assignment configuration lives in
  (`crate::state::ApplicationRecord::assignment_required`), so the two reads of
  one configuration cannot disagree.

## `DescribeApplicationResponse.Application`, the application envelope

- **What AWS does**: `DescribeApplication` answers with the application VIEW
  above as an `Application` member, beside the flat members it reports.
- **What the snapshot declares**: `DescribeApplicationResponse` with those flat
  members only, and no envelope. Every one of them is restated in the overlay,
  for the reason the instance envelope above gives.
- **Where it is declared**:
  `src/ops/types/describe_application_types/overlay.rs`, generated from
  `local-additions.json`. Both views are projected from the one application
  record the handler read.

## `PortalOptions.Visible` on every served application view

- **What AWS does**: the access portal options of a reported application carry
  the visibility TWICE — as the `ApplicationVisibility` enum the snapshot
  declares and as a `Visible` boolean beside it.
- **What the snapshot declares**: `PortalOptions` with `SignInOptions` and
  `Visibility` only.
- **Where it is declared**: `src/ops/types/shared_types/overlay.rs`, generated
  from `local-additions.json`. The boolean is the boolean FORM of the stored
  visibility, decided in one place
  (`crate::state::portal_options_record`), so the two members of one stored
  value cannot disagree.

## `DescribeApplicationProviderResponse.ApplicationProvider`

- **What AWS does**: `DescribeApplicationProvider` answers with the whole
  application-provider catalog entry — the `ApplicationProvider` structure
  `ListApplicationProviders` reports — beside the flat members it reports.
- **What the snapshot declares**: `DescribeApplicationProviderResponse` with
  `ApplicationProviderArn`, `FederationProtocol`, `DisplayData` and
  `ResourceServerConfig` only.
- **Where it is declared**:
  `src/ops/types/describe_application_provider_types/overlay.rs`, generated from
  `local-additions.json`, with the modelled members keeping the model's own
  order and the local one stated last. Both the flat members and the entry are
  projected from the one catalog record the handler read.

## What else is in the overlay

Only the shapes those members target, and only as much of each as codegen
reads. `InstanceState` is the structure the instance view's local member
carries and `AssignmentConfig` the one an application view's carries: those two
are the shapes the overlay ADDS, and the snapshot declares neither.
`RegionMetadata`, `EncryptionConfigurationDetails`,
`NetworkConfigurationInfo`, `DisplayData`, `ResourceServerConfig`,
`ApplicationProvider` and `SignInOptions` are reached ONLY as structure
members, where codegen takes the member list from the member's own Rust type —
generated from the snapshot, in `types/shared_types/snapshot.rs`,
`types/describe_instance_types/snapshot.rs` and
`types/list_application_providers_types.rs` — so the overlay declares them as
the structures they are and restates no member of any of them. Every string,
enum, timestamp and list a restated member targets is restated with the
snapshot's own constraint traits, because those are the bounds the framework's
validating walk enforces.

The two models are named from two submodules of each of
`src/ops/types/describe_instance_types.rs`,
`src/ops/types/list_instances_types.rs`,
`src/ops/types/describe_application_provider_types.rs`,
`src/ops/types/describe_application_types.rs`,
`src/ops/types/list_applications_types.rs` and
`src/ops/types/shared_types.rs` rather than from one file
each, because `smithy_macros::smithy_model!` defines the local `smithy!` macro
that `#[smithy]` expands into, and that definition covers the whole file it
appears in — nested modules included.

Those six files are therefore HAND-WRITTEN at generated paths: they carry no
`@generated` marker, so a model refresh neither overwrites nor deletes them, and
their `snapshot` halves have to be kept in agreement with a refreshed snapshot
by hand. Everything else under `src/ops/types/` is still rendered from the
model.

`tests/all/listed_instance_state_beside_the_modelled_members.rs` pins both
halves: the overlay against the snapshot shape by shape, and the member set a
served instance view carries against the overlay it is generated from. If the
snapshot is ever refreshed with these members declared, that suite fails and the
local declarations should give way to the modelled shapes.

