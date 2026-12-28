Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.personalizeevents#AmazonPersonalizeEvents
Issue-Commit: 607a39c753a39c541e879ea80c105e63cb265e47

# The "a dataset's columns are its schema document parsed, none when it has no schema" rule is written twice in state.rs

_Filed: 2026-12-23T11:19:46Z_
_Operation: PutItems | Class: maintainability_

> _Note: this issue was identified against the code base at commit `607a39c753a39c541e879ea80c105e63cb265e47`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state` derives a dataset's schema columns — the list `schema::validate_properties` judges every `properties` map against — with the same three-call chain in two separate places, so the two copies can drift:

* `dataset_group_schema_columns` (reached from the two event-stream puts via `ingest_event_stream_records`, which is what `PutEvents` and `PutActionInteractions` call);
* `ingest_metadata_records` (reached from the three metadata puts via `put_metadata_records`, which is what `PutItems`, `PutUsers` and `PutActions` call).

Both spell out `dataset.schema.as_deref().map(schema::schema_columns).unwrap_or_default()`, and both carry the same prose rule above them ("registered without a schema" ⇒ no columns ⇒ nothing constrained). Nothing about that chain is specific to how the dataset was reached: the group-resolving copy only adds `dataset_group_dataset(..)` in front of it. The crate already states this convention for the neighbouring rule — `dataset_group_dataset` is documented as "The one resolution of 'the group's dataset of this type'" precisely so two callers cannot answer it differently — but the schema→columns step beside it is not single-homed in the same way, although `Dataset` already owns a pair of per-kind accessors (`Dataset::records` / `Dataset::records_mut`) where such an accessor would sit.

A change to how a dataset yields its columns (for example, how a dataset registered without a schema is treated) therefore has to be made in two files' worth of callers or the metadata puts and the event streams stop judging records by the same columns. Single-homing it (e.g. one `Dataset::columns()` accessor both call) changes no response and no test: the computed `Vec<SchemaColumn>` is identical on both paths today.

## Evidence

Copy 1 — services/service-com-amazonaws-personalizeevents-amazonpersonalizeevents/src/state.rs:596-605 (the event-stream path):
```
pub fn dataset_group_schema_columns(
    datasets: &BTreeMap<String, Dataset>,
    dataset_group_arn: Option<&str>,
    dataset_type: DatasetType,
) -> Vec<SchemaColumn> {
    dataset_group_dataset(datasets, dataset_group_arn, dataset_type)
        .and_then(|dataset| dataset.schema.as_deref())
        .map(schema::schema_columns)
        .unwrap_or_default()
}
```
with the rule stated above it at state.rs:592-595: "NO columns — so nothing is constrained — when the tracker records no dataset group, when the group holds no dataset of that type, and when the dataset it holds was registered without a schema".

Copy 2 — services/service-com-amazonaws-personalizeevents-amazonpersonalizeevents/src/state.rs:904-913 (the metadata-put path, inside `ingest_metadata_records`):
```
        // The dataset's own columns, as the control plane recorded them with the ARN, read
        // once for the batch. ... A dataset registered without a schema has no columns and constrains
        // nothing.
        let columns = dataset
            .schema
            .as_deref()
            .map(schema::schema_columns)
            .unwrap_or_default();
```

The convention the crate states for the step next to it — services/service-com-amazonaws-personalizeevents-amazonpersonalizeevents/src/state.rs:615-619:
```
/// The one resolution of "the group's dataset of this type", because every caller asking it
/// is asking about a dataset addressed through a tracking id rather than by its own ARN:
/// which dataset's schema an event-stream record is validated against
/// ([`dataset_group_schema_columns`]), and whether the dataset a stream belongs to stands
/// behind the tracker at all ([`EventTracker::ingests_action_interactions`]).
```
and the accessor pair on `Dataset` where a columns accessor would live — state.rs:757-775 (`pub fn records(&self, kind: MetadataKind)` / `pub fn records_mut(..)`).

Existing tests that pin both copies' behaviour (and must stay unchanged):
* metadata path — tests/all/ingestion.rs:3457 `a_metadata_record_is_validated_against_the_columns_of_its_datasets_schema` and tests/all/ingestion.rs:3549 `a_dataset_registered_without_a_schema_is_validated_against_no_columns`;
* event-stream path — src/state/event_stream/properties_follow_the_schema.rs (module RULE at lines 5-12: "The dataset an event-stream record is a record of is the interaction dataset of the tracker's dataset group"), plus tests/all/ingestion.rs:3879 `both_event_streams_ingest_a_batch_by_one_pass`.

## Steps to Reproduce

1. Open services/service-com-amazonaws-personalizeevents-amazonpersonalizeevents/src/state.rs and read lines 596-605: `dataset_group_schema_columns` ends in `.and_then(|dataset| dataset.schema.as_deref()).map(schema::schema_columns).unwrap_or_default()`.
2. Read lines 904-913 of the same file, inside `ingest_metadata_records`: `dataset.schema.as_deref().map(schema::schema_columns).unwrap_or_default()` — the same chain, with the same "a dataset registered without a schema has no columns" sentence restated as a comment.
3. Observe that `PutItems`/`PutUsers`/`PutActions` reach only copy 2 (through `put_metadata_records`) and `PutEvents`/`PutActionInteractions` reach only copy 1 (through `ingest_event_stream_records`), so a change made to one copy silently leaves the other three or two operations judging records against a different column list.
4. Confirm the crate single-homes the adjacent step instead (state.rs:615-619, `dataset_group_dataset` documented as "The one resolution of ..."), and that `Dataset` already carries per-kind accessors (state.rs:757-775) where a `columns()` accessor belongs.
5. Run `cargo test -p service-com-amazonaws-personalizeevents-amazonpersonalizeevents` before and after single-homing the chain: every response and every listed test is unchanged.
