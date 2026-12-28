Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.kinesisvideo#KinesisVideo_20170930
Issue-Commit: b0bd77254126c901139d5fcc82f2420997402a78

# UpdateDataRetention writes a stream's retention without reading the mapping and configurations its siblings interlock on, leaving the store in a state they refuse to create

_Filed: 2026-12-28T07:33:16Z_
_Operation: UpdateDataRetention | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `b0bd77254126c901139d5fcc82f2420997402a78`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`UpdateDataRetention` resolves the stream, gates on status and version, does the arithmetic and writes `data_retention_in_hours` — but it reads neither the channel↔stream media-storage mapping nor the configurations the record already carries. A `DECREASE_DATA_RETENTION` that lands on 0 is therefore accepted on a stream that a signaling channel's ENABLED media-storage configuration points at, and on a stream carrying an image-generation, notification or edge configuration.

The result is a store state this crate's own writers declare impossible:

* `UpdateMediaStorageConfiguration` refuses to pair a channel with a zero-retention stream (`NoDataRetentionException`), yet after this write `DescribeMediaStorageConfiguration` reports `Status: ENABLED` with a `StreamARN` whose `DescribeStream` reports `DataRetentionInHours: 0` — exactly the pair the enabling call would now reject.
* `UpdateImageGenerationConfiguration`, `UpdateNotificationConfiguration` and `StartEdgeConfigurationUpdate` all refuse to write on a zero-retention stream for the same reason, yet the configurations they already wrote stay stored and readable after the retention goes to 0.

The interlock is not a feature this crate never attempts: `DeleteStream` reads the very same mapping through `is_mapped_stream` before it touches the record, with the stated reason that removing the stream "would leave an ENABLED configuration naming a stream the store does not hold" — and `UpdateDataRetention` models the same `ResourceInUseException` `DeleteStream` refuses with. The helper (`Stream::has_data_retention`) and the mapping read (`RegionStore::is_mapped_stream`) both exist and are called by siblings; this writer of the field those checks are about calls neither.

## Evidence

The write, with no mapping or configuration read — src/ops/update_data_retention.rs:248-250 and 305-311:
        let updated = match input.operation.as_str() {
            crate::state::INCREASE_DATA_RETENTION => current.saturating_add(change),
            crate::state::DECREASE_DATA_RETENTION => current.saturating_sub(change),
    …
        let Some(stream) = store.region_mut(&region).streams.get_mut(&stream_name) else { … };
        stream.data_retention_in_hours = i32::try_from(updated).unwrap_or(i32::MAX);
(the only gates above it are `is_active()` at :222 and the `CurrentVersion` compare at :234)

The sibling that forbids the resulting pair — src/ops/update_media_storage_configuration.rs:253-268:
            // "In order for WebRTC Ingestion to work, the stream must have data
            // retention enabled" — a stream that persists nothing cannot store a
            // channel's media, which is the case `NoDataRetentionException` is modeled
            // for.
            if !stream.has_data_retention() {
                return Err( … NoDataRetentionException { message: Some(crate::state::ZERO_DATA_RETENTION_MESSAGE.to_string()) } … );

The sibling that reads the same mapping before writing the same record — src/ops/delete_stream.rs:251-265:
        // … The configuration is the ONE place the
        // mapping is held, so deleting the stream under it would leave an ENABLED
        // configuration naming a stream the store does not hold …
        if store.region(&region).is_mapped_stream(&stream_arn) {
            return Err(DeleteStreamErrorModeled::ResourceInUseException( … ));

The same gate on the other configuration writers: src/ops/update_notification_configuration.rs:205-214 (`if !stream.has_data_retention()`), src/ops/update_image_generation_configuration.rs:203-212, src/ops/start_edge_configuration_update.rs:242-251.

Test coverage: tests/all/stream_data_retention.rs:154 pins ("five down to zero", 5, "DECREASE_DATA_RETENTION", 5, 0) for a stream with no mapping and no configuration, and tests/all/kinesisvideo_unretained_stream_holds_no_archive.rs:259-289 moves retention to 0 on an unmapped stream; no test exercises a decrease to 0 on a MAPPED or configured stream, so nothing pins the behaviour reported here.

## Steps to Reproduce

1. POST /createStream {"StreamName":"mapped-stream","DataRetentionInHours":24}; poll /describeStream until Status is ACTIVE
2. POST /createSignalingChannel {"ChannelName":"mapper"}; poll /describeSignalingChannel until ChannelStatus is ACTIVE
3. POST /updateMediaStorageConfiguration {"ChannelARN":"<mapper ARN>","MediaStorageConfiguration":{"Status":"ENABLED","StreamARN":"<mapped-stream ARN>"}} -> 200
4. POST /updateDataRetention {"StreamName":"mapped-stream","CurrentVersion":"<Version from /describeStream>","Operation":"DECREASE_DATA_RETENTION","DataRetentionChangeInHours":24} -> 200, and /describeStream now reports DataRetentionInHours 0
5. POST /describeMediaStorageConfiguration {"ChannelARN":"<mapper ARN>"} -> still Status ENABLED with StreamARN "<mapped-stream ARN>": a channel mapped to a zero-retention stream, the pair step 3 refuses with NoDataRetentionException (disable and re-run step 3 to see that refusal)
6. Same with configurations: after /updateImageGenerationConfiguration succeeds on a retained stream, decrease its retention to 0 — /describeImageGenerationConfiguration keeps reporting the configuration that /updateImageGenerationConfiguration now answers NoDataRetentionException for
