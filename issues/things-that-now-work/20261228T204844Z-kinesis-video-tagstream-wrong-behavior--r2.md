Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.kinesisvideo#KinesisVideo_20170930
Issue-Commit: 83c63d38d6e357ff996ee1786479198009402302

# The stream state-gate census names "every other write of a stored stream record", while five writes in this crate skip it

_Filed: 2026-12-28T20:48:44Z_
_Operation: TagStream | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `83c63d38d6e357ff996ee1786479198009402302`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`Stream::is_active` is documented as the ONE statement of the gate every mutation of a stored stream reads, and `UpdateStream` restates that census verbatim ("as every other write of a stored stream record reads it"), as does the test that pins it ("as it gates every other write of a stored stream"). Five handlers of this same crate write a stored stream record — mutating the record AND re-minting its `Version` — without ever reading that gate:

* `TagStream` / `UntagStream` (merge/remove on `stream.tags`, then `remint_stream_version`)
* `TagResource` / `UntagResource` (the same maps reached through `resource_tags_mut`, then `remint_resource_version`)
* `DeleteEdgeConfiguration` (rewrites `stream.edge.sync_status`/`synced_at`/`deletes_at`/`last_updated_time_millis`, then `remint_stream_version`) — while its own sibling `StartEdgeConfigurationUpdate` DOES read the gate on the very same record

The consequence the gate's own comment names is exactly what these five produce: `UpdateStream` explains the gate as "a record this service holds in a transient status is either on its way to `ACTIVE` or on its way out of the store with the record, so metadata accepted here would be reported stored and then lost". A `TagStream` against a stream that `DeleteStream` has marked `DELETING` is answered 200, re-mints the record's `Version` (invalidating the caller's `CurrentVersion`), and the tags vanish with the record when `settle_clock` removes it — the very "reported stored and then lost" outcome the census claims every write of this record is protected from. Either the census is wrong about its own crate, or these five writes are missing the check it says they all make.

## Evidence

The census, stated once in the state module:
`services/service-com-amazonaws-kinesisvideo-kinesisvideo-20170930/src/state.rs:688-689` — "reported with [`STREAM_NOT_ACTIVE_MESSAGE`]. Stated once here so every stream mutation / reads the status one way."

Restated by the handler that reads it:
`services/service-com-amazonaws-kinesisvideo-kinesisvideo-20170930/src/ops/update_stream.rs:211-215` — "// The state gate, before the version guard, as every other write of a stored / // stream record reads it ([`crate::state::Stream::is_active`]): a record this / // service holds in a transient status is either on its way to `ACTIVE` or on its / // way out of the store with the record, so metadata accepted here would be / // reported stored and then lost."
and `.../src/ops/update_stream.rs:219` — `if !stream.is_active() {`

And by the test that pins it:
`services/service-com-amazonaws-kinesisvideo-kinesisvideo-20170930/tests/all/stream_lifecycle.rs:2115-2116` — "/// RULE: the status of the stream record gates this write as it gates every other write / /// of a stored stream"

The writes that skip it (no `is_active` call anywhere in the handler):
`services/service-com-amazonaws-kinesisvideo-kinesisvideo-20170930/src/ops/tag_stream.rs:200-203` — `let stream = store.region_mut(&region).resolve_mut(input.stream_name.as_deref(), input.stream_arn.as_deref()).map_err(lookup_error)?;` straight into `.../tag_stream.rs:231` `let wrote = crate::state::merge_tags(&mut stream.tags, input.tags);` and `.../tag_stream.rs:238` `store.remint_stream_version(&region, &stream_name);`
`services/service-com-amazonaws-kinesisvideo-kinesisvideo-20170930/src/ops/untag_stream.rs:193-206` and `:213` — same shape via `remove_tags`
`services/service-com-amazonaws-kinesisvideo-kinesisvideo-20170930/src/ops/tag_resource.rs:173-185`, `:211`, `:222`
`services/service-com-amazonaws-kinesisvideo-kinesisvideo-20170930/src/ops/untag_resource.rs:166-184`, `:192`
`services/service-com-amazonaws-kinesisvideo-kinesisvideo-20170930/src/ops/delete_edge_configuration.rs:174-177` (`resolve_mut`), `:211-216` (writes `sync_status`, `synced_at`, `deletes_at`, `last_updated_time_millis`), `:225` (`remint_stream_version`) — against its gated sibling `services/service-com-amazonaws-kinesisvideo-kinesisvideo-20170930/src/ops/start_edge_configuration_update.rs:225` `if !stream.is_active() {`

Test coverage: `tests/all/stream_configuration.rs:1865`, `:1950`, `:2028`, `:2087`, `:4020`, `:4047`, `:4257` apply `assert_refused_as_in_use` (`tests/all/stream_configuration.rs:3632-3636`, "the refusal every stream mutation of a non-`ACTIVE` stream gets") to the configuration writes, the edge submission and the storage-tier write only. `grep -n 'not active|CREATING|DELETING' tests/all/stream_tags.rs` returns no matches — no test exercises tagging or `DeleteEdgeConfiguration` against a non-`ACTIVE` stream.

## Steps to Reproduce

1. CreateStream with StreamName="gate-probe" and DataRetentionInHours=1; poll DescribeStream until Status is ACTIVE and note Version V.
2. DeleteStream with that stream's StreamARN — the record is marked DELETING and stays readable for state::STREAM_DELETION_SPAN (3 s).
3. Within that window call TagStream with the same StreamARN and Tags={"owner":"probe"}.
4. Observe HTTP 200 and that DescribeStream now reports a Version different from V — the write was accepted and the record re-identified although the record is not ACTIVE.
5. Wait out STREAM_DELETION_SPAN and call ListTagsForStream: the record (and the tags the 200 acknowledged) are gone.
6. Repeat steps 1-4 with DeleteEdgeConfiguration (after a StartEdgeConfigurationUpdate) instead of TagStream for the same outcome, and compare with UpdateStream/UpdateDataRetention/UpdateNotificationConfiguration, which answer 400 ResourceInUseException with "The requested stream is not active." in the same window.
