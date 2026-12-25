Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sagemaker-featurestore-runtime.batch-write-record-every-entry-refused-answers-errors-not-unprocessed sagemaker-featurestore-runtime.batch-write-record-every-entry-refused-still-answers sagemaker-featurestore-runtime.batch-write-record-refused-entries-each-carry-their-own-entry
Issue-Shape-Id: com.amazonaws.sagemakerfeaturestoreruntime#AmazonSageMakerFeatureStoreRuntime
Issue-Key: sagemaker-featurestore-runtime.batch-write-record-every-entry-refused-answers-errors-not-unprocessed|run#16|AssertionError|assert by_sku[sku] == [want], f"entry {sku!r} was reported as {by_sku[sku]!r}, expected [{want!r}]"
Issue-Key: sagemaker-featurestore-runtime.batch-write-record-every-entry-refused-still-answers|run#17|AssertionError|assert got == expected[order], f"entry {order!r} refused with {got[0]!r}: {shown!r}"
Issue-Key: sagemaker-featurestore-runtime.batch-write-record-refused-entries-each-carry-their-own-entry|run#22|AssertionError|assert got == ("ValidationError", want), f"undefined-feature entry refused with {got!r}"
Issue-Finder-Service: com.amazonaws.sagemakerfeaturestoreruntime#AmazonSageMakerFeatureStoreRuntime
Issue-Trace-Services: com.amazonaws.sagemakerfeaturestoreruntime#AmazonSageMakerFeatureStoreRuntime
Issue-Commit: f639c1c7e9cdee69828e396867706878a68cef13

# BatchWriteRecord: undefined-feature per-entry ValidationError message lists the stray feature names instead of AWS's fixed "contain invalid entries" wording

> _Note: this issue was identified against the code base at commit `f639c1c7e9cdee69828e396867706878a68cef13`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchWriteRecord

## Description
Cause 1 of 1: the per-entry `Errors[].ErrorMessage` BatchWriteRecord reports for an entry whose Record names a feature the target FeatureGroup does not declare is worded by enumerating the undeclared feature names, where AWS answers one fixed sentence that names no feature at all.

AWS: Smithy models BatchWriteRecord (POST /BatchWriteRecord, success 200) with required output members `Errors` (BatchWriteRecordErrors) and `UnprocessedEntries`, and models `ValidationError` (HTTP 400) among its errors; the model does not fix the text of a per-entry `ErrorMessage` (recorded behavior only). The recordings show that an entry naming an undeclared feature is reported, per entry, with ErrorCode `ValidationError` and the message:
    "Validation Error: Provided values for Feature(s) contain invalid entries which don't exist in FeatureGroup [<FeatureGroupName>]."
Fixed text: everything from "Validation Error: Provided values for Feature(s) contain invalid entries which don't exist in FeatureGroup [" through "]." — in particular the phrase "contain invalid entries", which is literal and does NOT vary with the request. The ONLY variable part is <FeatureGroupName>, taken from the entry's `FeatureGroupName` (the group the write targeted). AWS deliberately does not echo the offending feature names in this message.

Emulator: for the same entry it answers ErrorCode `ValidationError` with
    "Validation Error: Provided values for Feature(s) [<name>, <name>...] which don't exist in FeatureGroup [<FeatureGroupName>]."
i.e. it substitutes the undeclared feature names the record posted into the slot where AWS has the literal phrase "contain invalid entries", and drops that phrase. Observed in the replay as e.g. "Validation Error: Provided values for Feature(s) [colour] which don't exist in FeatureGroup [<group>]." and "... Feature(s) [gift] which don't exist in FeatureGroup [<group>]." (the bracketed names and group name are per-run values, not part of the requirement; the divergence is the phrase).

Everything else about these three checks matched: the HTTP status is 200, `UnprocessedEntries` is empty, each refused entry is echoed verbatim in `Errors[].Entry`, nothing refused is written, valid siblings land, and the sibling refusals (missing event-time feature, unknown feature group ARN) carry exactly AWS's wording. The single divergence is this one message template.

Why: a client that classifies or matches on Feature Store's per-entry validation messages — log/alert rules, retry logic that distinguishes an undefined-feature refusal from a missing-required-value one, or test assertions written against real AWS — sees a message AWS never emits. Worse, the emulator leaks the posted feature names into an error string AWS keeps name-free, so a client that parses the message gets a different shape (a bracketed name list where AWS has prose) and any equality/prefix match on the AWS text fails.

Fix: the wording belongs to the undefined-feature refusal in this service's record-schema validation, which every write of the data plane (BatchWriteRecord, PutRecord, UpdateRecord) shares — so correcting the one template fixes the single-record writers too, and the fix should be checked against those paths as well. The message must become the fixed AWS sentence with only the feature-group name interpolated, and must stop interpolating the posted names.

Traces: the three failing checks below; the refusal is produced by `undefined_features` in services/service-com-amazonaws-sagemakerfeaturestoreruntime-amazonsagemakerfeaturestoreruntime/src/state/record_schema.rs lines 59-65 (reached per entry from `prepare_record`/`whole_record_refusal` via src/ops/batch_write_record.rs lines 312-323).

## Evidence
Expected (AWS, per refused entry): ("ValidationError", "Validation Error: Provided values for Feature(s) contain invalid entries which don't exist in FeatureGroup [<group>].")
Actual (emulator): ("ValidationError", "Validation Error: Provided values for Feature(s) [colour] which don't exist in FeatureGroup [<group>].")

Assertions, verbatim from the replay:
- batch-write-record-every-entry-refused-answers-errors-not-unprocessed: AssertionError: entry 'sku-stray' was reported as [('ValidationError', "Validation Error: Provided values for Feature(s) [colour] which don't exist in FeatureGroup [sim2real-fsall-2ae9e23c4ca6].")], expected [('ValidationError', "Validation Error: Provided values for Feature(s) contain invalid entries which don't exist in FeatureGroup [sim2real-fsall-2ae9e23c4ca6].")]
- batch-write-record-every-entry-refused-still-answers: AssertionError: entry 'ord-extra' refused with 'ValidationError': "Validation Error: Provided values for Feature(s) [gift] which don't exist in FeatureGroup [sim2real-fsa-5e5db8921675]."
- batch-write-record-refused-entries-each-carry-their-own-entry: AssertionError: undefined-feature entry refused with ('ValidationError', "Validation Error: Provided values for Feature(s) [colour] which don't exist in FeatureGroup [sim2real-fsw-205ca255840a].")

(The group names, 'colour'/'gift' and the sku/order ids above are per-run values filling the template; the requirement is the fixed phrase "contain invalid entries" and the group name taken from the entry.)

## Steps to Reproduce
1. CreateFeatureGroup (sagemaker) with RecordIdentifierFeatureName="sku", EventTimeFeatureName="seen_at", FeatureDefinitions = sku:String, seen_at:Fractional, stock:Integral, OnlineStoreConfig.EnableOnlineStore=true; wait for FeatureGroupStatus == "Created".
2. Call sagemaker-featurestore-runtime BatchWriteRecord with one entry targeting that group whose Record carries sku/seen_at/stock plus one FeatureValue for a feature the group does NOT declare (e.g. FeatureName="colour", ValueAsString="teal").
3. Read the response: HTTP 200, UnprocessedEntries == [], and one element in Errors whose Entry is the entry sent.
4. Compare Errors[0].ErrorMessage. Expected: "Validation Error: Provided values for Feature(s) contain invalid entries which don't exist in FeatureGroup [<the group name>]." Actual: "Validation Error: Provided values for Feature(s) [colour] which don't exist in FeatureGroup [<the group name>]."
