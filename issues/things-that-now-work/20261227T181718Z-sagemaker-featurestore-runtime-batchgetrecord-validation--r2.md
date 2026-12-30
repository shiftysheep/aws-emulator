Issue-Severity: LOW
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.sagemakerfeaturestoreruntime#AmazonSageMakerFeatureStoreRuntime
Issue-Commit: 10a153fff673f5ef7f58fa460508d077160d4073

# BatchGetRecord skips the defensive empty-list guard its three sibling write paths apply, and answers an empty batch as a success

_Filed: 2026-12-27T18:17:18Z_
_Operation: BatchGetRecord | Class: validation_

> _Note: this issue was identified against the code base at commit `10a153fff673f5ef7f58fa460508d077160d4073`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Three places in this crate read a list member that the model bounds at `len 1..` *fallibly inside the handler*, each with the same explicitly stated rationale: the boundary validator refuses an empty list first, but the handler refuses it too so that a handler reached with an empty list answers a modelled error rather than reporting a batch/update that touched nothing as a success. `BatchWriteRecord` does this for `Entries`, `UpdateRecord` does it for `Features`, and `crate::state::prepare_record` — the one preparation `PutRecord` and every `BatchWriteRecord` entry go through — does it for `Record`.

`BatchGetRecord` is the one handler that explicitly declines to do it. Its comment states the opposite position for the very same class of member (`Identifiers`, modelled `len 1..100` and `@required`): "so no cardinality check is repeated here". Consequently, if `BatchGetRecord::handle` is ever reached with an empty `Identifiers` list, the handler falls straight through the fan-out loop and returns `Ok(BatchGetRecordOutput { records: vec![], errors: vec![], unprocessed_identifiers: vec![] })` — HTTP 200 claiming a batch read succeeded, which is exactly the failure mode ("reporting a batch that wrote nothing as a success") its sibling's comment names as the reason the guard exists.

The defect is the inconsistency: one rule, stated and applied three times in this crate, is declined in the fourth place that needs it, so the four copies have already drifted. There is no behavioural impact while the boundary validator holds — which is why this is LOW — but that is equally true of the three siblings that do apply the guard.

## Evidence

Side 1 — the rule applied, with its rationale, three times in this crate:

`services/.../src/ops/batch_write_record.rs:191-198`:
```
        // `Entries` is modelled `len 1..25` and refused at the boundary; read it
        // fallibly all the same, so a handler reached with an empty list answers the
        // modelled error rather than reporting a batch that wrote nothing as a success.
        if input.entries.is_empty() {
            return Err(validation(
                "Entries must carry at least one BatchWriteRecordEntry",
            ));
        }
```

`services/.../src/ops/update_record.rs:296-301`:
```
        // `Features` is modelled `len 1..` and refused at the boundary; read it
        // fallibly all the same, so a handler reached with an empty list answers the
        // modelled error instead of applying an update that changes nothing.
        if input.features.is_empty() {
            return Err(validation("Features must carry at least one FeatureValue"));
        }
```

`services/.../src/state.rs:710-715` (`prepare_record`, reached by `PutRecord` and by each `BatchWriteRecord` entry):
```
    // `Record` is modelled `len 1..` and refused at the boundary; read it fallibly all
    // the same, so a caller reached with an empty list refuses it instead of storing a
    // record with no feature values.
    if record.is_empty() {
        return Err("Record must carry at least one FeatureValue".to_owned());
    }
```

Side 2 — the same rule declined in `BatchGetRecord`, `services/.../src/ops/batch_get_record.rs:220-224`:
```
        let mut store = state.lock();
        // The fan-out is bounded by the request: `Identifiers` is modelled
        // `len 1..100` and each entry's `RecordIdentifiersValueAsString`
        // `len 1..100`, both refused at the boundary before this handler runs, so no
        // cardinality check is repeated here.
```
and the fall-through result at `services/.../src/ops/batch_get_record.rs:313-319`:
```
        Ok(BatchGetRecordOutput {
            records,
            errors,
            // Every identifier of the batch is read from the store before the response
            // is built, so none is ever left unprocessed.
            unprocessed_identifiers: Vec::new(),
        })
```

The member the guard is missing on is `@required` and bounded, so an empty list is invalid input: `smithy_query(query="operation", operation="BatchGetRecord")` reports `Identifiers` as `(list<BatchGetRecordIdentifier>, len 1..100, required)` (also denormalised in `OPERATIONS.md:29`).

Test coverage of the three sides that do apply the guard: `tests/all/batch_write_record_bulk_ingestion.rs`, `tests/all/batch_write_record_schema_validation.rs`, `tests/all/update_record_partial_update.rs`, `tests/all/size_bound_statements.rs:305-338` (which pins the boundary refusals for `Identifiers`). No test exercises `BatchGetRecord::handle` with an empty `Identifiers` list, because nothing in the crate refuses it there.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-sagemakerfeaturestoreruntime-amazonsagemakerfeaturestoreruntime/src/ops/batch_write_record.rs` and read lines 191-198: the handler re-checks `input.entries.is_empty()` even though the comment says the boundary already refuses it, so an empty batch is never reported as a success.
2. Read `src/ops/update_record.rs:296-301` and `src/state.rs:710-715`: the identical rule, with the identical rationale, applied to `Features` and to `Record`.
3. Open `src/ops/batch_get_record.rs` and read lines 220-224: the comment declines the same check for `Identifiers` ("so no cardinality check is repeated here"), and no `input.identifiers.is_empty()` guard exists anywhere in the handler.
4. Follow the handler body from line 183 to line 319 with `input.identifiers` empty: the duplicate-group scan iterates nothing, `resolve_groups` resolves nothing, the `for (wanted, resolved) in input.identifiers.iter().zip(&resolved)` loop body never runs, and the handler returns `Ok(BatchGetRecordOutput { records: vec![], errors: vec![], unprocessed_identifiers: vec![] })` — a 200 reporting a batch read of nothing as a success, which is the outcome the sibling's comment gives as the reason its guard exists.
