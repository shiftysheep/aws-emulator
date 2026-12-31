Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rekognition.dataset-entry-same-source-ref-replaces-its-label rekognition.distribute-dataset-entries-moves-a-fifth-into-the-test-dataset rekognition.list-dataset-entries-filters-by-label-labeled-state-and-source-ref rekognition.update-dataset-entries-counts-labeled-entries-and-labels
Issue-Shape-Id: com.amazonaws.rekognition#RekognitionService
Issue-Key: rekognition|UpdateDatasetEntries|NotImplemented
Issue-Finder-Service: com.amazonaws.rekognition#RekognitionService
Issue-Trace-Services: com.amazonaws.rekognition#RekognitionService
Issue-Commit: 29528e51943b134459deac5d1be3c668a1139717

# Implement rekognition UpdateDatasetEntries: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `29528e51943b134459deac5d1be3c668a1139717`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateDatasetEntries

## Description
`UpdateDatasetEntries` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-rekognition-rekognitionservice/src/ops/update_dataset_entries.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

4 recorded unit(s) fail on their `UpdateDatasetEntries` call, so each one unblocks only when `UpdateDatasetEntries` works: `rekognition.dataset-entry-same-source-ref-replaces-its-label`, `rekognition.distribute-dataset-entries-moves-a-fifth-into-the-test-dataset`, `rekognition.list-dataset-entries-filters-by-label-labeled-state-and-source-ref`, `rekognition.update-dataset-entries-counts-labeled-entries-and-labels`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-rekognition-rekognitionservice/src/ops/update_dataset_entries.rs`. Replaying the corpus, the emulator refused the `UpdateDatasetEntries` call: File "context.py", line 123, in wrapper
    return func(*args, **kwargs)
           ^^^^^^^^^^^^^^^^^^^^^
  File "client.py", line 1100, in _make_api_call
    raise error_class(parsed_response, operation_name)
botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the UpdateDatasetEntries operation: operation UpdateDatasetEntries is scaffolded but not implemented in this emulator

## Steps to Reproduce
Boot the rekognition emulator
Call UpdateDatasetEntries and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
