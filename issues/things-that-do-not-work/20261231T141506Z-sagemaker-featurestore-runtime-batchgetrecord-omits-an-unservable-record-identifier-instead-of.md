Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sagemaker-featurestore-runtime.batch-get-record-identifier-over-358400-chars-rejected
Issue-Shape-Id: com.amazonaws.sagemakerfeaturestoreruntime#AmazonSageMakerFeatureStoreRuntime
Issue-Key: sagemaker-featurestore-runtime.batch-get-record-identifier-over-358400-chars-rejected|run#23|AssertionError|assert errors == [(group, True)], (
Issue-Finder-Service: com.amazonaws.sagemakerfeaturestoreruntime#AmazonSageMakerFeatureStoreRuntime
Issue-Trace-Services: com.amazonaws.sagemakerfeaturestoreruntime#AmazonSageMakerFeatureStoreRuntime
Issue-Commit: 0c1e41647747648a0bf64d8c11951638451459d7

# BatchGetRecord omits an unservable record identifier instead of reporting it in Errors

> _Note: this issue was identified against the code base at commit `0c1e41647747648a0bf64d8c11951638451459d7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchGetRecord

## Description
One cause.

Cause 1 of 1: BatchGetRecord reports an empty `Errors` list for a record identifier the batch could not serve, instead of carrying one `Errors` row for that identifier beside the records it did serve. Failing check: sagemaker-featurestore-runtime.batch-get-record-identifier-over-358400-chars-rejected.

  AWS: an identifier of exactly the modelled maximum length is NOT a boundary refusal — Smithy: BatchGetRecordIdentifier$RecordIdentifiersValueAsString targets RecordIdentifiers (list, @length 1..100) whose member targets ValueAsString (@length min 0 max 358400, @pattern ".*"), so 358400 characters is inside the bound while 358401 is not (the 358401-char case is refused with ValidationError, httpError 400, and that part of the check passes). Having been accepted, the over-long-but-legal identifier is one the read cannot serve, and BatchGetRecord does not fail the whole batch for it: the recording shows the response carrying the OTHER identifier's stored record in `Records` and the 358400-char identifier reported in `Errors`, with `UnprocessedIdentifiers` empty. The Errors row is a BatchGetRecordError, whose members are all @required: FeatureGroupName ("The name of the feature group that the record belongs to"), RecordIdentifierValueAsString ("The value for the RecordIdentifier ... from a FeatureGroup that is causing an error when attempting to be retrieved"), ErrorCode and ErrorMessage. The recorded behavior that the check asserts is: exactly one Errors row, whose FeatureGroupName is the feature group name as the caller spelled it in the request and whose RecordIdentifierValueAsString is the submitted identifier echoed verbatim (all 358400 characters). The check does not assert ErrorCode/ErrorMessage, so the recording constrains only that both are present; Hypothesis (neither stated by the model nor asserted by the recording): the code is the same per-entry validation code this crate already uses for an unservable entry (crate::state::VALIDATION_ERROR_CODE) with a message naming the identifier that could not be retrieved.

  Emulator: the batch answers HTTP 200 with the stored record present in `Records` (that assertion passes) but `Errors` serialized as `[]` — the replay fails with "AssertionError: the 358400-char identifier was reported as '[]'". The handler treats every identifier the group does not hold as simply absent and drops it with no row at all: in services/service-com-amazonaws-sagemakerfeaturestoreruntime-amazonsagemakerfeaturestoreruntime/src/ops/batch_get_record.rs the per-identifier loop does `let Some(record) = group.live_record(identifier) else { continue; }`, so the only things that ever populate `Errors` are whole-entry refusals (unresolvable FeatureGroupName, no OnlineStore, projection naming an undeclared feature). An identifier that the online store cannot serve as an identifier — as opposed to one that is merely not stored — has no path into `Errors`.

  Why: a client that drives BatchGetRecord over a page of identifiers and inspects `Errors` to learn which ones failed is told nothing failed. It cannot distinguish "this identifier could not be retrieved" from "this identifier has no record", so it treats an unservable identifier as a legitimate cache miss, skips retry/alerting, and may write a backfill or a default value for a record that was never actually read. Errors is @required and documented as "A list of errors that have occurred when retrieving a batch of Records", so an empty list is an affirmative claim that the whole batch was served.

  Fix: the BatchGetRecord handler's per-identifier read path and the rule it shares with the rest of the data plane for classifying an identifier as unservable — i.e. the Errors-row construction that today only fires for whole-entry refusals must also fire for an identifier the online-store read cannot serve, emitting one row per such identifier (FeatureGroupName echoing the caller's spelling, RecordIdentifierValueAsString echoing the submitted identifier verbatim, plus ErrorCode and ErrorMessage) while the entry's other identifiers are still served in Records and UnprocessedIdentifiers stays empty.

  Traces: sagemaker-featurestore-runtime.batch-get-record-identifier-over-358400-chars-rejected.

Note: the open issues on this service (…-putrecord-maintainability.md, …-deleterecord-validation--r2.md, …-list-member-constraint-violations-are-reported-per-element.md, …-data-plane-diverges-on-validationerror.md) concern PutRecord offline replication, DeleteRecord EventTime typing, ValidationError message rendering for list members, and BatchWriteRecord/GetRecord/ListRecords message wording and read-back. None of them covers BatchGetRecord's Errors population.

## Evidence
Behavioral suite simparity-behavioral-aws-v1: 70/71 passed; the single mismatch is sagemaker-featurestore-runtime.batch-get-record-identifier-over-358400-chars-rejected.

Failure detail (verbatim):
  File "check_sagemaker_featurestore_runtime_batch_get_record_identifier_over_358400_chars_rejected.py", line 167, in run
    assert errors == [(group, True)], (
  AssertionError: the 358400-char identifier was reported as '[]'

The check asserts, in order:
  1. a 358401-char identifier -> ValidationException with the exact AWS constraint message — PASSES on the emulator;
  2. at 358400 chars, Records == [(group, "parcel-88", stored)] — PASSES;
  3. Errors == [(group, True)] where True means the row's RecordIdentifierValueAsString equals the 358400-char identifier — FAILS, the emulator answered Errors == [];
  4. UnprocessedIdentifiers == [] — not reached.

Expected (recording): BatchGetRecord 200 with Records carrying the stored record for "parcel-88" AND one Errors row for the 358400-char identifier, FeatureGroupName = the feature group as named in the request, RecordIdentifierValueAsString = the submitted 358400-char identifier.
Actual (emulator): BatchGetRecord 200 with the same Records, Errors = [], so the unservable identifier is reported nowhere.

Model grounding (smithy_query on services/service-com-amazonaws-sagemakerfeaturestoreruntime-amazonsagemakerfeaturestoreruntime/smithy-model/com-amazonaws-sagemakerfeaturestoreruntime-amazonsagemakerfeaturestoreruntime.json):
  BatchGetRecord: POST /BatchGetRecord, success 200; Identifiers (list @length 1..100, required); output Records / Errors / UnprocessedIdentifiers all required, @length min 0; errors AccessForbidden 403, InternalFailure 500, ServiceUnavailable 503, ValidationError 400.
  BatchGetRecordIdentifier$RecordIdentifiersValueAsString -> RecordIdentifiers (list @length 1..100), member -> ValueAsString @length 0..358400, @pattern ".*".
  BatchGetRecordError: FeatureGroupName, RecordIdentifierValueAsString, ErrorCode (all ValueAsString @length 0..358400) and ErrorMessage (Message @length 0..2048) — every member @required.

Source grounding: services/service-com-amazonaws-sagemakerfeaturestoreruntime-amazonsagemakerfeaturestoreruntime/src/ops/batch_get_record.rs lines 316-321 (`let Some(record) = group.live_record(identifier) else { continue; }`) drop any identifier the store does not serve; lines 287-300 are the only code that pushes into `errors`, and it is reached only for whole-entry refusals; line 342-348 returns the response with that possibly-empty `errors`.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral suite check sagemaker-featurestore-runtime.batch-get-record-identifier-over-358400-chars-rejected.
2. CreateFeatureGroup with RecordIdentifierFeatureName=parcel_id, EventTimeFeatureName=scanned_at, a String feature `depot`, and OnlineStoreConfig.EnableOnlineStore=true; wait for FeatureGroupStatus=Created.
3. PutRecord a record with parcel_id=parcel-88, and poll GetRecord until it serves that record back.
4. Call BatchGetRecord with a single Identifiers entry: FeatureGroupName=<group>, RecordIdentifiersValueAsString=["parcel-88", "p"*358401]. The call is refused with ValidationException and the AWS constraint message (this already matches).
5. Call BatchGetRecord with RecordIdentifiersValueAsString=["parcel-88", "p"*358400] (exactly the modelled maximum). The emulator answers 200 with Records = [the parcel-88 record] and Errors = [], where AWS answers with the same Records plus one Errors row whose FeatureGroupName is the group as named in the request and whose RecordIdentifierValueAsString is the 358400-char identifier; UnprocessedIdentifiers is [] on both sides.
