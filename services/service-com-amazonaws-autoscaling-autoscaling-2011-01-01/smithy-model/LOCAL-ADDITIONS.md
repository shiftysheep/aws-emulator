# Local additions to the Smithy model snapshot

`com-amazonaws-autoscaling-autoscaling-2011-01-01.json` in this directory is a
snapshot of the published Amazon EC2 Auto Scaling model and is kept EXACTLY as
shipped: it is a third-party artefact consumed at build time by
`#[smithy_macros::smithy]`, so an edit there would be invisible to a reader of
the crate's source and lost on the next refresh of the snapshot.

AWS answers two of this service's shapes DIFFERENTLY from what that snapshot
declares: one carries a member the snapshot's member list does not hold, and one
leaves out a member the snapshot marks required. Such a shape is declared in this
crate's own source instead, from a small overlay model beside the snapshot
(`local-additions.json`), so the declaration is generated the same way every
modelled shape is — one member list, one set of constraint traits, no
hand-written schema and no hand-written serializer. The same mechanism is used by
`services/service-com-amazonaws-databasemigrationservice-amazondmsv20160101`
(`smithy-model/local-additions.json` + `src/ops/types/event_subscription_wire.rs`)
and by `services/service-com-amazonaws-ssoadmin-swbexternalservice`
(`src/ops/types/describe_instance_types/overlay.rs`).

## `InstanceCollection.Origin`

- **What AWS does**: every collection of instances a successful synchronous
  `LaunchInstances` answers with carries, beside the type, the market and the
  placement of the instances in it, WHERE those instances came into the group
  from. The recorded `LaunchInstances` responses of the `simparity-wire-aws-v1`
  corpus carry `Instances.member.Origin` on every collection — `EC2` for a
  collection satisfied from Amazon EC2 capacity — and a client that branches on
  the capacity a launch was satisfied from reads it off the collection rather
  than inferring it.
- **What the snapshot declares**: `InstanceCollection` with `InstanceType`,
  `MarketType`, `SubnetId`, `AvailabilityZone`, `AvailabilityZoneId` and
  `InstanceIds`, and no member for where the instances came from.
- **Where it is declared**: `src/ops/types/launch_instances_types/overlay.rs`,
  generated from `local-additions.json`, which restates the shape with that
  member beside the six the snapshot declares, each against the snapshot's own
  target — the member carrying a short token is declared against the same target
  the shape's other token-valued member (`MarketType`) carries, so its length and
  pattern are the snapshot's own.
  `src/ops/types/launch_instances_types/snapshot.rs` — which is rendered from the
  snapshot — therefore declares every other shape the operation reaches but not
  this one, and `launch_instances_types` re-exports both, so `InstanceCollection`
  resolves unchanged wherever it is named.
- **What the member carries**: the place each instance of the collection came
  from, read off that instance's own record
  (`crate::state::StoredInstance::arrived_from`) and named as this service names
  the two ends of an instance's move
  (`crate::state::LifecycleEndpoint::name` — `EC2` for capacity Amazon EC2
  provided, `WarmPool` for an instance the group had already prepared in its warm
  pool), by the one projection every launched collection goes through
  (`crate::state::AutoScalingState::launched_collections`). So the launch's answer
  and the lifecycle event the same move publishes report one origin, and
  instances that came from different places are reported as different
  collections.

## `GetPredictiveScalingForecastAnswer.UpdateTime`

- **What AWS does**: `UpdateTime` is "the time the forecast was made", and a
  forecast is made from history — "A minimum of 24 hours of data is required to
  create the initial forecasts" (`GetPredictiveScalingForecast`). The recorded
  200 response of the `simparity-wire-aws-v1` corpus for a just-created
  `ForecastOnly` predictive-scaling policy carries NO `UpdateTime` member at all,
  while the load and capacity forecasts are reported: the member's presence is how
  a client tells "no forecast has been produced for this policy yet" from "a
  forecast exists and was last made at T".
- **What the snapshot declares**: `GetPredictiveScalingForecastAnswer` with
  `LoadForecast`, `CapacityForecast` and `UpdateTime`, all three `@required`
  (and `@clientOptional`), which leaves a shape that cannot report that
  difference.
- **Where it is declared**:
  `src/ops/types/get_predictive_scaling_forecast_types/overlay.rs`, generated
  from `local-additions.json`, which restates the shape with `UpdateTime`
  optional and the other two against the snapshot's own targets and traits.
  `src/ops/types/get_predictive_scaling_forecast_types/snapshot.rs` declares
  every other shape the operation reaches.
- **When the member is filled**: for a policy whose forecast was actually
  computed — one whose load series the account holds the documented minimum of
  history for, so there is a daily pattern to forecast from
  (`crate::state::predictive_forecast::Forecast::computed`). It is a fact of the
  POLICY rather than of the window asked for, so a window whose hours of the day
  the pattern says nothing about is still answered with the time the policy's
  forecast was made.

## What else is in the overlay

Only the shapes those member lists target, and only as much of each as codegen
reads: `XmlStringMaxLen255`, `XmlStringMaxLen64` and `XmlStringMaxLen19` as the
snapshot declares them (each with its own length bound and the shared string
pattern), `InstanceIds` as the list it is with the snapshot's own member target,
`TimestampType` as the timestamp it is, `LoadForecasts` as the list of
`LoadForecast` it is, and `LoadForecast` and `CapacityForecast` — reached only as
nested structures, where codegen takes the member list from the nested shape's own
Rust type, generated from the snapshot in
`src/ops/types/get_predictive_scaling_forecast_types/snapshot.rs` — declared as
the structures they are with no member of either restated.

`tests/all/launch_instances_origin.rs` pins the collection's member on the wire
over a set of launches, deriving the place it expects for each reported instance
id from the ids the group's warm pool had prepared, and
`tests/all/predictive_forecast_update_time.rs` pins the forecast member's
presence on both sides of the documented minimum of history. If the snapshot is
ever refreshed WITH the collection's member, or with the forecast member
optional, that shape's local declaration should give way to the modelled shape:
delete the overlay module and its entry here and let the snapshot module declare
the shape again.
