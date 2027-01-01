# Local additions to the Smithy model snapshot

`com-amazonaws-mediatailor-mediatailor.json` in this directory is a snapshot of the
published model and is kept EXACTLY as shipped: it is a third-party artefact consumed at
build time by `#[smithy_macros::smithy]`, so an edit there would be invisible to a reader
of the crate's source and lost on the next refresh of the snapshot.

Two settings MediaTailor holds with a playback configuration are absent from that
snapshot. The shapes that carry them are declared from a small overlay model beside the
snapshot (`local-additions.json`), so each declaration is generated the same way every
modelled shape is — one member list, one set of constraint traits, no hand-written schema,
serializer or validator. The same mechanism is used by
`services/service-com-amazonaws-codeconnections-codeconnections-20231201`
(`smithy-model/local-additions.json` + `src/ops/types/connection_types.rs`).

## A playback configuration holds an ad buffet mode for live and for VOD content

- **What AWS does**: the recorded `GetPlaybackConfiguration` and `PutPlaybackConfiguration`
  200s carry top-level `LiveAdBuffetMode` and `VodAdBuffetMode`, each the configuration's
  stored mode for that content kind. MediaTailor reports both on every read and on the
  write's own echo, including for a configuration stored before the setting existed, the way
  it always reports `InsertionMode` and `BeaconingConfiguration`. Recorded behaviour: the
  snapshot declares neither member and no shape of either name; the recorded list item
  carries neither, so the list is the one surface they are not declared on.
- **Where it is declared**: `src/ops/types/get_playback_configuration_types.rs` for the
  read and `src/ops/types/put_playback_configuration_types.rs` for the write — its request
  and its response — each naming `local-additions.json`, which restates the members the
  snapshot declares for those two shapes against their own targets — so every length,
  range, value set, `jsonName` and `@required` marking is the snapshot's own — and adds
  the two. They are stored on the playback-configuration record
  (`state::PlaybackConfigurationRecord`) and read back by the one projection every view of
  a configuration goes through, so a read reports the modes the write retained; a write
  that names a side nothing stores `state::DEFAULT_AD_BUFFET_MODE` for it.
- **Why the member has no value set**: nothing published states one, so the overlay
  declares `AdBuffetMode` as an open string rather than inventing an enum. The only value
  the corpus evidences is the service default named above.

## What else is in the overlay

Only the shapes those two member lists target, and only as much of each as codegen reads:
`__string`, `__integerMin1`, `__mapOf__string`, the two configuration-alias maps,
`FunctionMapping` with its `EventName` key, `InsertionMode`, and the nested configuration
structures as bare structures — their own Rust types are generated from the snapshot, and
a nested structure serializes through that type's own declaration.

## A client-side beaconing session reports in one of THREE modes

- **What AWS does**: the recorded refusal of a `BeaconingConfiguration.ClientSide.ReportingMode`
  outside the accepted set names three values — the two the snapshot declares and a proxying
  mode — so the live service admits a value the snapshot does not enumerate, and a write
  carrying it is accepted rather than refused.
- **Where it is declared**: `src/ops/types/shared_types.rs` declares
  `ClientSideBeaconingConfiguration` from `local-additions.json`, which restates both of its
  members against their snapshot targets — the `@required` marking and the
  `AdditionalEventTypes` element set are the snapshot's own — with the reporting mode pointing
  at an overlay `ClientSideBeaconingMode` carrying the three values in the order the refusal
  lists them. A nested structure is validated and serialized through its own declaration, so
  the member list of `BeaconingConfiguration` stays the snapshot's.
- **Why the value is not invented**: nothing is added that the recorded refusal does not name;
  the overlay enumerates exactly the set that refusal advertises. If the snapshot is ever
  refreshed with the third value, the local declaration should give way to it: drop the
  `model = …` argument and the four overlay shapes it reaches.

`tests/all/playback_configuration.rs` pins the round trip over a table of writes (both
sides named, one side named, neither) and that a read otherwise reports exactly what the
write stored; `tests/all/playback_configuration_logging.rs` pins that the list item is the
one of the three views carrying neither. If the snapshot is ever refreshed with the two
members, the local declarations should give way to it: drop the `model = …` arguments and
delete the overlay.
