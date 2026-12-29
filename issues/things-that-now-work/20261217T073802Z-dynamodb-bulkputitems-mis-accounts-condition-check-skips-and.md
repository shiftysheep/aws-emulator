Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodb.bulk-put-items-condition-check-failure-report-carries-both-images dynamodb.bulk-put-items-condition-failures-skip-records-outside-failed-item-count dynamodb.bulk-put-items-error-only-output-writes-no-condition-failure-report dynamodb.bulk-put-items-failed-count-leaves-out-unmet-conditions dynamodb.bulk-put-items-insert-only-record-over-existing-item-rejected dynamodb.bulk-put-items-per-record-conditions-skip-without-counting-a-failure dynamodb.bulk-put-items-unmet-record-condition-skips-the-write-rejected dynamodb.bulk-put-items-record-with-undefined-condition-value-rejected dynamodb.bulk-put-items-undefined-condition-token-record-rejected dynamodb.bulk-put-items-unknown-record-field-stops-its-object-rejected dynamodb.bulk-put-items-wrong-index-key-type-record-rejected dynamodb.bulk-put-items-ion-input-maps-ion-types-to-attribute-types dynamodb.bulk-put-items-ion-records-land-as-mapped-attribute-types dynamodb.bulk-put-items-ion-records-land-as-typed-attributes dynamodb.bulk-put-items-ion-text-input-maps-ion-types-to-attributes dynamodb.bulk-put-items-gzip-input-round-trips-every-attribute-type dynamodb.bulk-put-items-reaches-completed-and-completed-with-errors dynamodb.bulk-operation-usage-meters-table-and-index-bytes-not-consumed-capacity dynamodb.bulk-put-items-output-key-id-with-aes256-rejected dynamodb.bulk-put-items-unknown-output-type-rejected
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb.bulk-put-items-condition-check-failure-report-carries-both-images|run#23|AssertionError|assert outcome == ("COMPLETED", 0, len(_RECORDS)), (
Issue-Key: dynamodb.bulk-put-items-condition-failures-skip-records-outside-failed-item-count|run#26|AssertionError|assert done["BulkOperationStatus"] == "COMPLETED", (
Issue-Key: dynamodb.bulk-put-items-error-only-output-writes-no-condition-failure-report|run#23|AssertionError|assert summary == ("COMPLETED_WITH_ERRORS", 1, len(_LINES)), (
Issue-Key: dynamodb.bulk-put-items-failed-count-leaves-out-unmet-conditions|run#22|AssertionError|assert counted == {"processed": 5, "failed": 1}, (
Issue-Key: dynamodb.bulk-put-items-insert-only-record-over-existing-item-rejected|run#22|AssertionError|assert summary == ("COMPLETED", 3, 0), (
Issue-Key: dynamodb.bulk-put-items-per-record-conditions-skip-without-counting-a-failure|run#26|AssertionError|assert summary == ("COMPLETED", 0, len(lines)), (
Issue-Key: dynamodb.bulk-put-items-unmet-record-condition-skips-the-write-rejected|run#20|AssertionError|assert outcome == ("COMPLETED", 3, 0), (
Issue-Key: dynamodb.bulk-put-items-record-with-undefined-condition-value-rejected|run#20|AssertionError|assert outcome == ("COMPLETED_WITH_ERRORS", 2, 1), (
Issue-Key: dynamodb.bulk-put-items-undefined-condition-token-record-rejected|run#26|AssertionError|assert summary == ("COMPLETED_WITH_ERRORS", 1, 2), (
Issue-Key: dynamodb.bulk-put-items-unknown-record-field-stops-its-object-rejected|run#25|AssertionError|assert stored == ["before", "other-1", "other-2"], f"the table holds keys {stored!r}"
Issue-Key: dynamodb.bulk-put-items-wrong-index-key-type-record-rejected|run#19|AssertionError|assert outcome == ("COMPLETED_WITH_ERRORS", 3, 1), (
Issue-Key: dynamodb|StartBulkPutItems|NotImplemented
Issue-Key: dynamodb.bulk-put-items-gzip-input-round-trips-every-attribute-type|run#31|KeyError|seen = [(e["inputSourceArn"], e["fileProcessingStatus"], e["processedRanges"], e["etag"])
Issue-Key: dynamodb.bulk-put-items-reaches-completed-and-completed-with-errors|run#34|AssertionError|assert located == [{"inputSourceArn": f"arn:aws:s3:::{bucket}/in-mixed/part-0.json",
Issue-Key: dynamodb.bulk-operation-usage-meters-table-and-index-bytes-not-consumed-capacity|run#26|AssertionError|assert set(index_bytes) == {_INDEX}, (
Issue-Key: dynamodb.bulk-put-items-output-key-id-with-aes256-rejected|_refusal#15|AssertionError|raise AssertionError(f"the start naming a key for AES256 output was accepted: {answer!r}")
Issue-Key: dynamodb.bulk-put-items-unknown-output-type-rejected|run#20|AssertionError|assert got == want, f"an unknown OutputType was refused with {got!r}, expected {want!r}"
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: 9bf3dc849cc1c9b40d4a96992c2275b7f1561ed9

# dynamodb: BulkPutItems mis-accounts condition-check skips and skips input/output validation (10 causes)

> _Note: this issue was identified against the code base at commit `9bf3dc849cc1c9b40d4a96992c2275b7f1561ed9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartBulkPutItems

## Description
THIS BUNDLE CONTAINS 10 CAUSES. Each cause below must be closed before this issue is submitted; the failing check ids for each cause are named with it.

Cause 1 of 10: a record whose per-record ConditionExpression is not met is counted as a failed item and flips the whole operation to COMPLETED_WITH_ERRORS.
Failing check ids: dynamodb.bulk-put-items-condition-check-failure-report-carries-both-images, dynamodb.bulk-put-items-condition-failures-skip-records-outside-failed-item-count, dynamodb.bulk-put-items-error-only-output-writes-no-condition-failure-report, dynamodb.bulk-put-items-failed-count-leaves-out-unmet-conditions, dynamodb.bulk-put-items-insert-only-record-over-existing-item-rejected, dynamodb.bulk-put-items-per-record-conditions-skip-without-counting-a-failure, dynamodb.bulk-put-items-unmet-record-condition-skips-the-write-rejected.
AWS: Smithy BulkOperationDescription.BulkOperationStatus documents COMPLETED as "The bulk operation finished without parsing or validation errors. Condition-check failures do not cause the operation to complete with errors", and FailedItemCount as "The number of processed input items that failed because of parsing or validation errors. This count is included in ProcessedItemCount. Condition-check failures do not increase this count"; ProcessedItemCount "includes successful writes, parsing or validation failures, and condition-check failures". So a run whose only refusals are unmet conditions ends COMPLETED with FailedItemCount 0 and every record counted in ProcessedItemCount; a run that also holds one malformed record ends COMPLETED_WITH_ERRORS with FailedItemCount equal to the number of parsing/validation failures only.
Emulator: every skipped record raises FailedItemCount and the status becomes COMPLETED_WITH_ERRORS. Observed (status, FailedItemCount, ProcessedItemCount) tuples: ('COMPLETED_WITH_ERRORS', 3, 4) where AWS gives ('COMPLETED', 0, 4); ('COMPLETED_WITH_ERRORS', 3, 3) where AWS gives ('COMPLETED_WITH_ERRORS', 1, 3) because only the keyless record is a parsing failure; processed 5 / failed 4 where only one record is malformed; ('COMPLETED', 3, 0) expected and ('COMPLETED_WITH_ERRORS', 3, 2) observed for an insert-only guard. FailureCode stays null throughout, so a caller cannot tell the two classes apart.
Why: a client that treats COMPLETED_WITH_ERRORS or a non-zero FailedItemCount as "the load is broken" fails every ordinary optimistic-concurrency load, where unmet conditions are the expected steady state; and the one genuinely malformed record is hidden inside an inflated count.
Fix: the bulk-operation progress accounting in the StartBulkPutItems/DescribeBulkOperation state — the per-record outcome classification that decides whether a record increments FailedItemCount and whether the run's terminal status is COMPLETED or COMPLETED_WITH_ERRORS.
Traces: the seven check ids above.

Cause 2 of 10: one record whose condition expression names an undefined placeholder makes its sibling records fail too.
Failing check ids: dynamodb.bulk-put-items-record-with-undefined-condition-value-rejected, dynamodb.bulk-put-items-undefined-condition-token-record-rejected.
AWS: recorded behavior only for the per-record scope (the model carries no per-record error shape): a record whose ConditionExpression references a value placeholder it never defines is a per-record validation failure, reported as "An expression attribute value used in expression is not defined; attribute value: :<name>" for that record only; records elsewhere in the same object whose conditions are well formed and hold are written. For a two-record object with one such record, the run ends COMPLETED_WITH_ERRORS with ProcessedItemCount 2 and FailedItemCount 1.
Emulator: (status, ProcessedItemCount, FailedItemCount) is ('COMPLETED_WITH_ERRORS', 2, 2) in both checks — the well-formed sibling is counted as failed as well, and nothing distinguishes the one malformed record.
Why: a caller cannot locate which record of its input was bad, and a single typo in one line of a load file is reported as a whole-object failure.
Fix: per-record validation in the bulk put record reader — the failure must be scoped to the record whose expression is malformed.
Traces: the two check ids above.

Cause 3 of 10: a record carrying a top-level field outside the allowed set does not stop the read of its own object.
Failing check ids: dynamodb.bulk-put-items-unknown-record-field-stops-its-object-rejected.
AWS: recorded behavior only (BulkPutItems.Format): a bulk put record may carry only Item, ConditionExpression, ExpressionAttributeNames and ExpressionAttributeValues; an unknown top-level field ends the read of that object, so records before the offender are written and records after it are not. The error-report row for such a record carries no item index and the message "Unexpected top-level field. Expected one of [Item, ConditionExpression, ExpressionAttributeNames, ExpressionAttributeValues]. Remainder of the file will not be processed.", and the manifest marks that object PARTIALLY_PROCESSED while a clean object is FULLY_PROCESSED.
Emulator: the read continues past the offending record. For an object holding the records before / offender / after, the table afterwards holds the keys before, after and both clean-object keys, instead of only the record before the offender and the clean object's records.
Why: a user who relies on the documented stop-on-unknown-field contract to make a load file all-or-nothing after the offending line silently gets partially applied data past the defect.
Fix: the bulk put input record parser — an unrecognised top-level field must terminate processing of that S3 object.
Traces: the check id above.

Cause 4 of 10: a record whose item mistypes a secondary index key attribute is accepted instead of refused.
Failing check ids: dynamodb.bulk-put-items-wrong-index-key-type-record-rejected.
AWS: recorded behavior only: a bulk put record whose item carries an index key attribute with a type other than the one declared in AttributeDefinitions is a per-record validation failure with the message "One or more parameter values were invalid: Type mismatch for Index Key <attribute> Expected: <declared type> Actual: <supplied type> IndexName: <index>"; the item is not written and the run ends COMPLETED_WITH_ERRORS with that record counted in FailedItemCount. An item that simply omits the index key is written (it is sparse, not invalid).
Emulator: a three-record object holding one mistyped index key ends ('COMPLETED', ProcessedItemCount 3, FailedItemCount 0) — the mistyped record is accepted.
Why: index key type enforcement is the invariant that keeps a secondary index readable; a load that writes a number under a string-typed index key leaves the index inconsistent with its schema and the divergence is reported nowhere.
Fix: per-record item validation in the bulk put write path — index key attribute types must be checked against the table's AttributeDefinitions before the write.
Traces: the check id above.

Cause 5 of 10: InputFormat ION is not implemented.
Failing check ids: dynamodb.bulk-put-items-ion-input-maps-ion-types-to-attribute-types, dynamodb.bulk-put-items-ion-records-land-as-mapped-attribute-types, dynamodb.bulk-put-items-ion-records-land-as-typed-attributes, dynamodb.bulk-put-items-ion-text-input-maps-ion-types-to-attributes.
AWS: Smithy InputS3Configuration.InputFormat is a required enum documented as "DYNAMODB_JSON uses JSON Lines, with one JSON record per line. ION uses a sequence of Ion structs"; StartBulkPutItems models no error for an unsupported format, so an ION input is accepted and its Ion types are mapped onto DynamoDB attribute types.
Emulator: StartBulkPutItems with InputFormat ION answers the non-AWS error code NotImplemented with the message "operation StartBulkPutItems with InputFormat ION is scaffolded but not implemented in this emulator".
Why: NotImplemented is not in DynamoDB's error set, so an SDK surfaces it as an unmodelled client error; every ION-based load is unusable.
Fix: the StartBulkPutItems input reader — the ION branch of the record decoder.
Traces: the four check ids above.

Cause 6 of 10: the output manifest entries omit the input object's etag.
Failing check ids: dynamodb.bulk-put-items-gzip-input-round-trips-every-attribute-type.
AWS: recorded behavior only (BulkPutItems.Output): each manifest-files.json entry carries inputSourceArn, fileProcessingStatus, processedRanges and etag, the etag being the S3 ETag of the input object the entry describes.
Emulator: the manifest entry has no etag member at all; reading it raises KeyError: 'etag'.
Why: the etag is how a caller proves which version of an input object was loaded; without it a re-load cannot be reconciled against the report.
Fix: the bulk-operation manifest serializer.
Traces: the check id above.

Cause 7 of 10: a run with both a clean and a failed record writes no error-report rows.
Failing check ids: dynamodb.bulk-put-items-reaches-completed-and-completed-with-errors.
AWS: recorded behavior only (BulkPutItems.Output): with OutputType ERROR configured, a run that ends COMPLETED_WITH_ERRORS writes gzip-compressed error rows under the output prefix, each row locating the failure by inputSourceArn (and item index where the record was parseable) with its errorMessages.
Emulator: the mixed run's error report locates [] — no error rows are readable under the output prefix.
Why: the error report is the only place a bulk load reports which input records were refused; without it an operator cannot repair a partial load. (The open issue 20261209T085408Z-dynamodb-4-net-new-causes-bulk-operations-write.md reports that bulk operations write no S3 output objects at all and does not carry this check id.)
Fix: the bulk-operation output writer — the error-report objects and their prefix.
Traces: the check id above.

Cause 8 of 10: BulkOperationUsage reports no per-index bytes.
Failing check ids: dynamodb.bulk-operation-usage-meters-table-and-index-bytes-not-consumed-capacity.
AWS: Smithy BulkOperationUsage carries Table ("The number of bulk put bytes for the table, excluding its indexes") and GlobalSecondaryIndexes, "The bulk put bytes used on each global secondary index affected by the operation, keyed by index name". A finished run over a table with one GSI therefore reports one usage entry naming the table, with that GSI present in GlobalSecondaryIndexes and its BulkPutBytes above zero and below the table's (rows that omit the index key are not written to the index).
Emulator: GlobalSecondaryIndexes is absent/empty — usage lists global secondary indexes [] where only the table's one index is expected.
Why: BulkOperationUsage is the billing surface for a bulk load, and the index share of a load is often the larger half; a caller reading it under-counts. (Related open issue: 20261209T164212Z-dynamodb-describe-responses-omit-modeled-members-and-misreport.md, which does not carry this check id.)
Fix: the bulk-operation usage metering in DescribeBulkOperation's state — per-index byte accumulation.
Traces: the check id above.

Cause 9 of 10: an OutputS3Configuration naming both S3SseAlgorithm AES256 and an S3SseKmsKeyId is accepted.
Failing check ids: dynamodb.bulk-put-items-output-key-id-with-aes256-rejected.
AWS: Smithy OutputS3Configuration.S3SseKmsKeyId is documented "Specify this value when S3SseAlgorithm is KMS. Don't specify it when the algorithm is AES256" (S3SseAlgorithm enum values AES256, KMS). A start request naming a key id with AES256 is therefore refused with ValidationException and no operation is created.
Emulator: the start is accepted — StartBulkPutItems answers 200 with a BulkOperationDescription whose OutputS3Configuration carries S3SseAlgorithm AES256 and the supplied S3SseKmsKeyId together, and the operation runs.
Why: the caller believes its output is encrypted under the named customer key while the objects are written under SSE-S3; a contradictory request must be refused rather than silently resolved.
Fix: StartBulkPutItems request validation for OutputS3Configuration.
Traces: the check id above.

Cause 10 of 10: the refusal of an unknown OutputType member reports the member path and constraint of a scalar instead of a list.
Failing check ids: dynamodb.bulk-put-items-unknown-output-type-rejected.
AWS: Smithy OutputS3Configuration.OutputType targets OutputTypeList, a list of the OutputTypeEnum. AWS validates the list and reports the whole list value at the list's own path with the nested member constraint: ValidationException, "1 validation error detected: Value '[<supplied list>]' at 'outputS3Configuration.outputType' failed to satisfy constraint: Member must satisfy constraint: [Member must satisfy enum value set: [ERROR, CONDITION_CHECK_FAILURE]]" (the bracketed list and the enum set are fixed text; the list contents come from the request).
Emulator: it reports the single offending member instead: "1 validation error detected: Value 'SKIPPED_ITEMS' at 'outputS3Configuration.outputType.1.member' failed to satisfy constraint: Member must satisfy enum value set: [ERROR, CONDITION_CHECK_FAILURE]".
Why: a client that parses the member path to point its user at the offending field is sent to a path AWS never emits, and the nested-constraint wrapper that marks a list constraint is missing.
Fix: the request-validation message builder for list-of-enum members.
Traces: the check id above.

## Evidence
Behavioral suite replay, service dynamodb: 1737/1824 (95%), 87 failed. Per cause:

Cause 1 — expected ('COMPLETED', 0, 4), got ('COMPLETED_WITH_ERRORS', 3, 4); expected ('COMPLETED_WITH_ERRORS', 1, 3), got ('COMPLETED_WITH_ERRORS', 3, 3); expected processed 5 / failed 1, got processed 5 / failed 4; expected ('COMPLETED', 3, 0), got ('COMPLETED_WITH_ERRORS', 3, 2); expected 'COMPLETED', got 'COMPLETED_WITH_ERRORS' with FailureCode None.
Cause 2 — expected ('COMPLETED_WITH_ERRORS', processed 2, failed 1), got ('COMPLETED_WITH_ERRORS', 2, 2) in both checks.
Cause 3 — expected the table to hold ['before', 'other-1', 'other-2'], got ['after', 'before', 'other-1', 'other-2'].
Cause 4 — expected ('COMPLETED_WITH_ERRORS', 3, 1), got ('COMPLETED', 3, 0).
Cause 5 — botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the StartBulkPutItems operation: operation StartBulkPutItems with InputFormat ION is scaffolded but not implemented in this emulator (all four ION checks).
Cause 6 — KeyError: 'etag' while reading the manifest entries.
Cause 7 — AssertionError: the mixed run's error report locates [].
Cause 8 — AssertionError: usage lists global secondary indexes [], expected only 'by-colour'.
Cause 9 — AssertionError: the start naming a key for AES256 output was accepted: HTTP 200 with OutputS3Configuration {'S3SseAlgorithm': 'AES256', 'S3SseKmsKeyId': 'arn:aws:kms:...:key/...', 'OutputType': ['ERROR']} (the arn and operation id are per-run values).
Cause 10 — expected "1 validation error detected: Value '[SKIPPED_ITEMS]' at 'outputS3Configuration.outputType' failed to satisfy constraint: Member must satisfy constraint: [Member must satisfy enum value set: [ERROR, CONDITION_CHECK_FAILURE]]", got "1 validation error detected: Value 'SKIPPED_ITEMS' at 'outputS3Configuration.outputType.1.member' failed to satisfy constraint: Member must satisfy enum value set: [ERROR, CONDITION_CHECK_FAILURE]".

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Create a table and an S3 bucket, upload JSON-Lines bulk put records, and call StartBulkPutItems with OutputType ['ERROR'].
3. Cause 1: include records whose ConditionExpression does not hold; poll DescribeBulkOperation to a terminal status and read BulkOperationStatus / FailedItemCount / ProcessedItemCount.
4. Cause 2: include one record whose ConditionExpression names an undefined :placeholder beside a well-formed record whose condition holds.
5. Cause 3: include a record carrying a fifth top-level field and records after it; scan the table.
6. Cause 4: declare a GSI key as S and include a record supplying it as N.
7. Cause 5: call StartBulkPutItems with InputS3Configuration.InputFormat=ION.
8. Cause 6: use a gzip input and read the manifest-files.json entries.
9. Cause 7: run an input with one clean and one failed record and list the error objects under the output prefix.
10. Cause 8: target a table with a GSI and read BulkOperationUsage on the finished run.
11. Cause 9: call StartBulkPutItems with OutputS3Configuration S3SseAlgorithm=AES256 and S3SseKmsKeyId set.
12. Cause 10: call StartBulkPutItems with OutputType=['SKIPPED_ITEMS'].
13. Or replay the check ids in trace_ids.
