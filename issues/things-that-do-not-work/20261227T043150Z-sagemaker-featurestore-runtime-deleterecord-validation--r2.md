Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.sagemakerfeaturestoreruntime#AmazonSageMakerFeatureStoreRuntime
Issue-Commit: 32ade1c6113f179dc47051cf783c38fe087c2e92

# DeleteRecord's EventTime is never held against the group's declared event-time FeatureType, yet it is written into that very feature (tombstone and offline delete marker)

_Filed: 2026-12-27T04:31:50Z_
_Operation: DeleteRecord | Class: validation_

> _Note: this issue was identified against the code base at commit `32ade1c6113f179dc47051cf783c38fe087c2e92`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every other write of this data plane holds the value destined for a feature group's own event-time feature to the spelling that group declared the feature's `FeatureType` with (`crate::state::EventTimeSpelling::of(definition)` + `parse_event_time_secs_as`). `DeleteRecord` instead reads its `EventTime` with the type-BLIND `crate::state::parse_event_time_secs` (i.e. `EventTimeSpelling::Either`), and then stores that same string as the value of the group's event-time FEATURE:

* `SoftDelete` writes it into the stored record: `soft_delete_record` sets `record.event_time` and rewrites the event-time feature's `value_as_string` to the raw request string (`src/state.rs:359`, `src/state.rs:371-377`). The model describes exactly that tombstone — "a record with the same RecordIdentifer as the original, but with is_deleted value set to True, EventTime set to the delete input EventTime" — so the delete input EventTime BECOMES an event-time feature value, which is the class of value the crate insists is held to the declared spelling.
* Every accepted deletion appends the delete marker to the OfflineStore with the same raw string in the group's event-time column (`src/ops/delete_record.rs:359-363` -> `OfflineRecord::delete_marker`, `src/state/offline_store.rs:160-165`).

So a feature group whose event-time feature is declared `Fractional` (epoch seconds) accepts a deletion carrying `EventTime=2026-06-01T00:00:00Z`, and that non-numeric string is then stored as the value of the `Fractional` column — the very thing `unparseable_value`/`EventTimeSpelling` refuse for `PutRecord`, `UpdateRecord` and each `BatchWriteRecord` entry, and the inverse case (`1780000000` for a `String`-declared event-time feature) is accepted too. The offline table then holds one column with two spellings: rows written by an ingestion are in the declared spelling, delete-marker rows need not be.

The handler's own comment draws the distinction it then breaks: it says the request member is read in either spelling "unlike the value a write states for the group's event-time FEATURE" — but this handler does state a value for that feature. And the helper it calls documents itself as being for values the plane has ALREADY accepted, directing a write to `parse_event_time_secs_as` instead.

## Evidence

The helper's own documented contract — `src/state.rs:886-894`:
```rust
/// An event time in epoch seconds, read in EITHER spelling an event time is written in.
///
/// The reading of a value this plane has already accepted — a stored record's event time,
/// and the row one is replicated as ([`offline_store`]) — which is in the spelling the group
/// that took it declared, so nothing is held against a type here. A WRITE reads the value it
/// is handed against the declared type instead ([`parse_event_time_secs_as`]).
pub fn parse_event_time_secs(event_time: &str) -> Option<f64> {
    parse_event_time_secs_as(EventTimeSpelling::Either, event_time)
}
```

DeleteRecord uses that "already accepted" reading on a value straight off the wire — `src/ops/delete_record.rs:262-267`:
```rust
        // ... `EventTime` is a modelled member of THIS
        // request, typed a string by the model and carrying no `FeatureType` of its own, so
        // it is read in either spelling an event time takes — unlike the value a write
        // states for the group's event-time FEATURE, which the group's declaration of that
        // feature holds to one of them ([`crate::state::EventTimeSpelling`]).
        let Some(requested_secs) = crate::state::parse_event_time_secs(&input.event_time) else {
```

...and then DOES state that value for the group's event-time feature — `src/state.rs:371-377` (reached from `src/ops/delete_record.rs:325-330`):
```rust
        if event_time_feature != identifier_feature {
            for feature in &mut record.features {
                if event_time_feature == feature.feature_name {
                    feature.value_as_string = Some(event_time.to_owned());
                    feature.value_as_string_list = None;
                }
            }
        }
```
and into the offline marker's event-time column — `src/state/offline_store.rs:160-165`:
```rust
        if definition.event_time_feature_name != definition.record_identifier_feature_name {
            features.push((
                definition.event_time_feature_name.clone(),
                event_time.to_owned(),
            ));
        }
```

The sibling writes, which do hold the same feature to the declared spelling — `src/ops/update_record.rs:419-429`:
```rust
        let spelling = crate::state::EventTimeSpelling::of(&definition);
        let posted_secs = match posted_event_time.as_deref() {
            None => None,
            Some(at) => match crate::state::parse_event_time_secs_as(spelling, at) {
                Some(secs) => Some(secs),
                None => {
                    return Err(validation(crate::state::event_time_not_timestamp(
```
and `src/state.rs:769-775` (`prepare_record`, reached by `PutRecord` at `src/ops/put_record.rs:261-267` and by each `BatchWriteRecord` entry at `src/ops/batch_write_record.rs:319-324`):
```rust
    let spelling = EventTimeSpelling::of(definition);
    let event_time_secs = match event_time.as_deref() {
        Some(at) => match parse_event_time_secs_as(spelling, at) {
```

The rule the crate states for that feature — `src/state/record_schema.rs:285-292`:
```
/// "An `EventTime` can be a `String` or `Fractional`. `Fractional`: `EventTime` feature
/// values must be a Unix timestamp in seconds. `String`: `EventTime` feature values must be
/// an ISO-8601 string ..." (`EventTimeFeatureName`): the
/// declared type does not merely describe the value, it picks exactly ONE of the two
/// spellings an event time is written in
```

Test coverage: the suite that pins this rule names only the three other writers — `tests/all/event_time_feature_type.rs:16-21`: "the write that posts it — the whole-record write, the partial update and one entry of the batched write" — and contains no `DeleteRecord` call at all (`grep -n 'DELETE\|DeleteRecord' tests/all/event_time_feature_type.rs` -> no matches). The suites that DO cross both spellings on a deletion register schemaless groups, where `EventTimeSpelling::Either` is correct and a type-aware check changes nothing: `tests/all/rejection_statements.rs:93` and `tests/all/deletion_mode_guard.rs:92` both use `feature_definitions: Vec::new()`, while the one typed-group deletion (`tests/all/feature_group_recreated_name.rs:228-231`) deletes a `String`-declared group with the ISO value `EVENT_TIME = "2024-06-01T00:00:00Z"` (`:54`), i.e. already the declared spelling.

## Steps to Reproduce

1. Register (as `CreateFeatureGroup` does) a feature group `sightings` whose `RecordIdentifierFeatureName` is `event_id` and whose `EventTimeFeatureName` is `seen_at`, with `FeatureDefinitions` declaring `seen_at` as `FeatureType: "Fractional"` — the pairing `tests/all/event_time_feature_type.rs:90-99` uses.
2. `PUT /FeatureGroup/sightings` with `Record = [{"FeatureName":"event_id","ValueAsString":"U1"},{"FeatureName":"seen_at","ValueAsString":"1780000000"}]` — accepted, the declared spelling.
3. Post the same record with `seen_at` as `"2026-06-01T00:00:00Z"` and observe the 400 `ValidationError` "EventTime: the event time feature 'seen_at' must carry a Unix timestamp in seconds, not '2026-06-01T00:00:00Z'" (`src/state.rs:769-775`), proving the write rule.
4. `DELETE /FeatureGroup/sightings?RecordIdentifierValueAsString=U1&EventTime=2026-06-01T00:00:00Z` (default `SoftDelete`) and observe HTTP 200: `parse_event_time_secs` accepted the ISO spelling the group's `Fractional` event-time feature cannot hold.
5. Inspect the stored tombstone (e.g. `POST /FeatureGroup/sightings/ListRecords` with `IncludeSoftDeletedRecords: true` shows the identifier is still held) — its `seen_at` feature now carries `"2026-06-01T00:00:00Z"`, a value the same group refuses from every other writer.
6. Give the group an `OfflineStoreConfig` and repeat: the delete marker object written to S3 carries `seen_at = "2026-06-01T00:00:00Z"` while the ingestion rows of the same column carry `"1780000000"`.
7. Mirror case: a group declaring `seen_at` as `String` accepts `EventTime=1780000000` on a deletion, the spelling the quoted rule reserves for a `Fractional` event-time feature.
