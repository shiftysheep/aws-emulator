Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.personalizeevents#AmazonPersonalizeEvents
Issue-Commit: 687c2a9689c73eec3bee954e84027f2e53de89c9

# The "parse a record's properties, then judge them against the dataset's columns" step is written twice — once in the metadata pass and once in the event-stream pass

_Filed: 2026-12-27T17:47:52Z_
_Operation: PutUsers | Class: maintainability_

> _Note: this issue was identified against the code base at commit `687c2a9689c73eec3bee954e84027f2e53de89c9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate states, as its own organising rule, that a rule the puts share is implemented once in `crate::state` rather than once per caller: state.rs:8-14 says the module "also holds the few rules the five handlers share — the registry lookups, the `properties` JSON rule, the server-generated event id and the whole ingestion pass of each kind of put ([`put_metadata_records`] for the three metadata puts, [`ingest_event_stream_records`] for the two event streams) — so the operation files agree on one implementation of each instead of carrying five copies that can drift apart."

The two passes it names each carry their own copy of the SAME per-record step: for every record of the batch, read the raw `properties` string, parse it into JSON when present and leave it absent when not, then judge the result against the dataset's columns with that record's exempt-column list, and only then push it onto the validated batch. The two copies differ only in their arguments (which member a refusal names, whether the reserved-keyword half of `parse_properties` applies, and which columns the record fills outside its properties) — the branch structure, the absent-stays-absent handling and the parse-before-judge ordering are identical, and they are what can drift: a change to any of them has to be made in both places, and nothing in the crate fails if only one is changed.

That is the same shape of duplication this crate has already factored out elsewhere for parameterised rules — `push_retaining_most_recent` (event_stream.rs:121-145, "the retention rule BOTH event streams are pushed under, stated once"), `Dataset::columns` (state.rs:788-793, "The ONE reading of 'this dataset's columns'") and `columns_filled_outside_properties` (state.rs:153-171) — so the remaining copy is an outlier against the crate's own standard. The fix is one shared parse-and-judge helper taking (member, reserved_keys_apply, columns, filled_outside_properties, raw); every response and every existing test stays byte-for-byte identical.

## Evidence

Copy 1 — the metadata pass behind `PutUsers`, `PutItems` and `PutActions`, services/service-com-amazonaws-personalizeevents-amazonpersonalizeevents/src/state.rs:921-939:

    let mut parsed = Vec::with_capacity(records.len());
    {
        // The dataset's own columns, as the control plane recorded them with the ARN, read
        // once for the batch ...
        let columns = dataset.columns();
        for (id, raw) in records {
            let properties = match raw {
                Some(raw) => Some(
                    parse_properties(member, raw, false).map_err(MetadataPutError::InvalidInput)?,
                ),
                None => None,
            };
            schema::validate_properties(&columns, &[kind.record_id_member()], properties.as_ref())
                .map_err(MetadataPutError::InvalidInput)?;
            parsed.push(((*id).to_string(), properties));
        }
    }

reached from PutUsers' handler, src/ops/put_users.rs:188-192 (`crate::state::put_metadata_records(&*self.engine, &input.dataset_arn, crate::state::MetadataKind::Users, &input.users, |user| (user.user_id.as_str(), user.properties.as_deref()))`).

Copy 2 — the event-stream pass behind `PutEvents` and `PutActionInteractions`, src/state/event_stream.rs:355-370:

    // Validate every record BEFORE storing any of it: the call has one status, so a
    // batch carrying one unusable record ingests none of the batch.
    let mut validated = Vec::with_capacity(submitted.len());
    for record in submitted {
        let members = shared_members(record);
        let properties = match members.properties {
            Some(raw) => Some(parse_properties(Stored::PROPERTIES_MEMBER, raw, true)?),
            None => None,
        };
        validate_properties(
            &columns,
            Stored::COLUMNS_FILLED_OUTSIDE_PROPERTIES,
            properties.as_ref(),
        )?;
        validated.push((record, members.event_id.map(str::to_string), properties));
    }

The crate's own standard that these two contradict — src/state.rs:8-14: "it also holds the few rules the five handlers share — the registry lookups, the `properties` JSON rule ... so the operation files agree on one implementation of each instead of carrying five copies that can drift apart" — and the precedent for extracting a parameterised rule, src/state/event_stream.rs:102-108: "Append `record` to one stream of a tracker, keeping the most recent `retained` records: the retention rule BOTH event streams are pushed under, stated once."

Test coverage that must stay unchanged by the merge: src/state/event_stream/properties_follow_the_schema.rs (drives copy 2 over the router for both streams — `a_value_written_for_a_column_the_record_states_in_its_members_is_still_type_checked` at line 820, `a_stream_whose_columns_are_unknown_judges_no_record` at line 907); src/state/dataset_columns_read_once.rs:330 ("RULE: a dataset's columns are its schema document parsed and none when it has no schema", asked through BOTH routes); src/state/metadata_put_failure_rendering.rs:5-11 and tests/all/ingestion.rs:2307, 2781, 3926 (copy 1 and the batch-whole rule over the wire).

## Steps to Reproduce

1. Open services/service-com-amazonaws-personalizeevents-amazonpersonalizeevents/src/state.rs:921-939 and read the per-record loop of `ingest_metadata_records`: parse `properties` when present, leave `None` when absent, call `validate_properties` with the record's exempt column, push onto the validated batch.
2. Open src/state/event_stream.rs:355-370 and read the per-record loop of `ingest_event_stream_records`: the same four steps in the same order, differing only in the member name passed to `parse_properties`, the `reserved_keys_apply` flag and the exempt-column list.
3. Note that no third place states the step, so a change to either copy (for example making an absent `properties` validate as an empty object, or judging the columns before parsing) silently applies to three operations and not to the other two.
4. Compare with the rules this crate DID extract for exactly this reason — `push_retaining_most_recent` (event_stream.rs:121-145), `Dataset::columns` (state.rs:788-793), `columns_filled_outside_properties` (state.rs:153-171) — and with state.rs:8-14, which states that shared rules live in one implementation "instead of carrying five copies that can drift apart".
