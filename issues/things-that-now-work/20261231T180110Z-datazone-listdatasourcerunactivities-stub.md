Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: datazone.data-source-rerun-after-table-drop-keeps-its-inventory-asset datazone.data-source-rerun-imports-only-new-table-and-keeps-existing-asset datazone.data-source-run-on-deleted-glue-database-fails-with-error-type
Issue-Shape-Id: com.amazonaws.datazone#DataZone
Issue-Key: datazone|ListDataSourceRunActivities|NotImplemented
Issue-Finder-Service: com.amazonaws.datazone#DataZone
Issue-Trace-Services: com.amazonaws.datazone#DataZone
Issue-Commit: 4fbc3341999b2cecf670dfe57046143be6651135

# Implement datazone ListDataSourceRunActivities: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `4fbc3341999b2cecf670dfe57046143be6651135`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListDataSourceRunActivities

## Description
`ListDataSourceRunActivities` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-datazone-datazone/src/ops/list_data_source_run_activities.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

3 recorded unit(s) fail on their `ListDataSourceRunActivities` call, so each one unblocks only when `ListDataSourceRunActivities` works: `datazone.data-source-rerun-after-table-drop-keeps-its-inventory-asset`, `datazone.data-source-rerun-imports-only-new-table-and-keeps-existing-asset`, `datazone.data-source-run-on-deleted-glue-database-fails-with-error-type`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-datazone-datazone/src/ops/list_data_source_run_activities.rs`. Replaying the corpus, the emulator refused the `ListDataSourceRunActivities` call: File "context.py", line 123, in wrapper
    return func(*args, **kwargs)
           ^^^^^^^^^^^^^^^^^^^^^
  File "client.py", line 1100, in _make_api_call
    raise error_class(parsed_response, operation_name)
botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the ListDataSourceRunActivities operation: operation ListDataSourceRunActivities is scaffolded but not implemented in this emulator

## Steps to Reproduce
Boot the datazone emulator
Call ListDataSourceRunActivities and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
