# Local additions to the Smithy model snapshot

`com-amazonaws-lightsail-lightsail-20161128.json` in this directory is a snapshot
of the published Lightsail model and is kept EXACTLY as shipped: it is a
third-party artefact consumed at build time by `#[smithy_macros::smithy]`, so an
edit there would be invisible to a reader of the crate's source and lost on the
next refresh.

AWS answers some operations with members that snapshot does not declare. Each is
declared in this crate's own source instead, from the small overlay model
`local-additions.json` beside the snapshot, so the declaration is generated the
same way every modelled shape is — one member list, one set of constraint
traits, no hand-written schema or serializer. The same mechanism is used by
`services/service-com-amazonaws-workspaces-workspacesservice`
(`smithy-model/local-additions.json` +
`src/ops/types/workspace_properties_types.rs`) and by
`services/service-com-amazonaws-cloudwatchlogs-logs-20140328`
(`smithy-model/local-additions.json` + `src/ops/types/shared_types.rs`).

## `StaticIp$tags`

- **What AWS does**: every recorded read of a static IP carries `tags` — the
  recorded `GetStaticIp` response of the `simparity-wire-aws-v1` wire fixture
  `lightsail-gui-session-and-verification-refusals` (step `task#2`) reports
  `staticIp.tags` as `[]`, present rather than omitted. A client that reads the
  tag list off the resource without a null guard — the natural shape when the
  member is always there — would otherwise fault on a resource that simply has
  no tags.
- **What the snapshot declares**: `com.amazonaws.lightsail#StaticIp` with nine
  members (`name`, `arn`, `supportCode`, `createdAt`, `location`,
  `resourceType`, `ipAddress`, `attachedTo`, `isAttached`) and no `tags` among
  them. The shape `TagList` the member targets IS declared there, for the many
  other Lightsail resources that carry tags.
- **Where it is declared**: `src/ops/types/static_ip_types.rs`, whose `StaticIp`
  is the single type every reader of a static IP reports it through
  (`GetStaticIp`, `GetStaticIps`). It is generated from `local-additions.json`,
  which restates the nine modelled members — with their own targets, so each
  pattern is captured as the snapshot spells it — and adds the tenth. The
  `@generated` `shared_types.rs` beside it declares the shape no longer: only a
  re-export of this one declaration stands there, so every module rendered from
  the snapshot still resolves the type through `types/mod.rs`.
- **Where the module is DECLARED**: `src/ops/types_local/mod.rs`, reached as
  `crate::service::types_local`. `types/mod.rs` carries `@generated`, so a model
  refresh rewrites it from the model and lists only the modules the generator
  rendered — which would drop a hand-authored module's `mod` line and stop the
  crate building. The `mod` line therefore lives in a module the generator does
  not write, declared from `src/service.rs`, the one file this crate's scaffold
  emits once and never regenerates.
- **What else is in the overlay**: only the shapes those ten members target, and
  only as much of each as codegen reads. Codegen resolves a STRUCTURE a member
  targets through the Rust field's type — the modelled type rendered from the
  snapshot — reading nothing but the shape's kind from the model, so
  `ResourceLocation` and `Tag` are restated for their type alone, with no
  members. `ResourceType` carries its value set (that is what validation
  enforces) and the scalars their type and pattern.
- **Why the stored record holds the member**: a static IP is not one of the
  resource kinds this service's tag plane resolves a name to
  (`crate::state::ComAmazonawsLightsailLightsail20161128State::with_tagged_record`),
  so nothing can put a tag on one and the list the record holds stays empty.

`tests/all/static_ip_tag_list.rs` pins the wire half: the member on the wire,
through both readers and whether or not the address is attached, and the refusal
of a tag change naming a static IP. `tests/all/static_ip_overlay_model.rs` pins
the model half: everything the overlay restates is still what the snapshot says,
the snapshot still lacks the member, a read reports every member the two models
declare between them, and the shape is one Rust type whichever module path
reaches it. If the snapshot is ever refreshed with the member, that suite fails
and the local declaration should give way to the modelled shape.

## Keeping the two models in step

`#[smithy_macros::smithy]` reads the overlay during macro expansion, and a file a
proc macro reads is invisible to cargo. `static_ip_types.rs` therefore
`include_str!`s the overlay as well, so editing it recompiles the declaration
rather than leaving the previous build's member list in place.

A model refresh renders the service's types from the snapshot alone. It rewrites
the `@generated` files, so after one, `shared_types.rs` declares `StaticIp`
itself again — without the member — and the re-export above has to be put back in
its place until the snapshot declares the member itself, when this file goes away
entirely. What a refresh does NOT touch is `src/ops/types/static_ip_types.rs`
(hand-written, at a generated path), `src/ops/types_local/mod.rs` or
`src/service.rs`.
