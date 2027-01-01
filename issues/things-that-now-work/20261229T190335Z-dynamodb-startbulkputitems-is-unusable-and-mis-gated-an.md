Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodb.cancel-bulk-put-items-keeps-rows-written-before-the-cancel dynamodb.start-bulk-put-items-while-a-load-runs-on-the-table-rejected dynamodb.bulk-put-items-without-table-bulk-put-grant-rejected dynamodb.bulk-put-items-under-table-policy-deny-rejected dynamodb.bulk-put-items-on-a-table-with-a-replica-rejected dynamodb.bulk-put-items-uncompressed-object-under-gzip-declaration-rejected dynamodb.bulk-put-items-while-index-backfills-rejected
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb|StartBulkPutItems|LimitExceededException
Issue-Key: dynamodb.bulk-put-items-without-table-bulk-put-grant-rejected|run#28|AssertionError|assert refused == denial, f"the ungranted bulk put was answered with {refused!r}"
Issue-Key: dynamodb.bulk-put-items-under-table-policy-deny-rejected|run#32|AssertionError|assert refused == explicit, f"the denied role's bulk put was answered with {refused!r}"
Issue-Key: dynamodb.bulk-put-items-on-a-table-with-a-replica-rejected|run#23|AssertionError|raise AssertionError(f"a bulk put on a table with a replica was accepted as {refused!r}")
Issue-Key: dynamodb.bulk-put-items-uncompressed-object-under-gzip-declaration-rejected|run#19|AssertionError|assert summary == ("FAILED", "ValidationException", 1), (
Issue-Key: dynamodb.bulk-put-items-while-index-backfills-rejected|_index_active#25|AssertionError|raise AssertionError(f"table {desc['TableStatus']!r}, indexes {states!r} at the deadline")
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: 8954aeabd1eae2542a3c842ca1aa668cfd422212

# dynamodb: StartBulkPutItems is unusable and mis-gated — an emulator-only source-size limit, the wrong IAM action name, no resource-policy deny, no replica/index-build refusal and a mis-graded decompression failure (6 causes)

> _Note: this issue was identified against the code base at commit `8954aeabd1eae2542a3c842ca1aa668cfd422212`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartBulkPutItems

## Description
StartBulkPutItems answers, but its admission checks, its authorization and its run grading all diverge from the service. This issue carries 6 distinct root causes; all six must be closed.

Cause 1 of 6: an emulator-only source-size limit refuses valid imports with LimitExceededException.
AWS: Smithy StartBulkPutItems models LimitExceededException, but no per-import item or byte ceiling of this kind exists; a bulk put over an S3 prefix is accepted and the operation ARN is returned in BulkOperationDescription.BulkOperationArn. The emulator's own message says so ("DynamoDB itself imposes no such limit").
Emulator: StartBulkPutItems answers LimitExceededException "This emulator cannot import from bucket <bucket>: one import reads at most 100000 items and 134217728 bytes of source data. DynamoDB itself imposes no such limit; import a smaller source." — and because LimitExceededException is retried by the SDK, the caller sees it only after "reached max retries: 3".
Why: a client cannot start the import at all; two checks that go on to exercise cancellation and concurrent-load refusal never reach their subject. An emulator-authored limitation surfaced as a modelled service error is indistinguishable, to a client, from a real account limit.
Fix: StartBulkPutItems' handler/state — the self-imposed source-size ceiling must be removed (or raised out of the way of normal fixtures) so the import is admitted.
Traces: dynamodb.cancel-bulk-put-items-keeps-rows-written-before-the-cancel, dynamodb.start-bulk-put-items-while-a-load-runs-on-the-table-rejected

Cause 2 of 6: the authorization denial names the wrong IAM action.
AWS: the action authorized for this operation is dynamodb:BulkPutItems. A caller without it is refused AccessDeniedException "User: <callerArn> is not authorized to perform: dynamodb:BulkPutItems on resource: <tableArn> because no identity-based policy allows the dynamodb:BulkPutItems action" — fixed text as quoted, with the caller's session ARN, the table ARN and the action name substituted.
Emulator: the same refusal names the API name instead: "... is not authorized to perform: dynamodb:StartBulkPutItems on resource: <tableArn> because no identity-based policy allows the dynamodb:StartBulkPutItems action".
Why: an operator reading the denial writes dynamodb:StartBulkPutItems into the policy, which AWS does not recognise, so the policy the emulator teaches them to write does not grant the operation in production.
Fix: the authorization mapping for StartBulkPutItems — the operation must authorize under the action name dynamodb:BulkPutItems in both the check and the rendered message.
Traces: dynamodb.bulk-put-items-without-table-bulk-put-grant-rejected, dynamodb.bulk-put-items-under-table-policy-deny-rejected

Cause 3 of 6: a table resource-policy Deny on the bulk-put action is not consulted.
AWS: when the table's resource-based policy carries an explicit Deny of the bulk-put action for the caller, the refusal reports that deny: AccessDeniedException "User: <callerArn> is not authorized to perform: dynamodb:BulkPutItems on resource: <tableArn> with an explicit deny in a resource-based policy" (fixed text; ARNs from the caller and the table).
Emulator: the caller is refused with the "because no identity-based policy allows the ... action" clause instead, i.e. the request falls through to the absent-grant path and the attached resource policy's Deny is never the reported reason.
Why: a client cannot distinguish a missing grant (fix: add it) from an explicit resource-policy deny (fix: change the table policy), and a table policy written to fence off bulk imports cannot be shown to be in force.
Fix: StartBulkPutItems' authorization — the table's resource-based policy must be evaluated for this action, with the explicit-deny reason clause rendered when it matches.
Traces: dynamodb.bulk-put-items-under-table-policy-deny-rejected

Cause 4 of 6: a bulk put on a table with a replica is accepted.
AWS: bulk operations are not supported on a global-table replica (https://docs.aws.amazon.com/amazondynamodb/latest/developerguide/BulkPutItems.Considerations.html). StartBulkPutItems on a table that has a replica in another Region is refused ValidationException "Bulk operations are not supported for global table replica: <tableName>" (fixed text, table name from the request) and nothing is written; the same request on the same table before the replica is added and after it is removed completes.
Emulator: the request is accepted and a bulk-operation ARN is returned (arn:<partition>:dynamodb:<region>:<account>:bulk-operation/<id>).
Why: a caller gets a running import against a replicated table that the service would have refused, so records land in a configuration AWS declines to import into and the client never learns the restriction.
Fix: StartBulkPutItems' admission check — a table with any entry in Replicas must be refused before an operation is created.
Traces: dynamodb.bulk-put-items-on-a-table-with-a-replica-rejected

Cause 5 of 6: an undecompressable source grades the run COMPLETED_WITH_ERRORS with no FailureCode.
AWS: under InputCompressionType GZIP an object that is not gzip fails the RUN: DescribeBulkOperation reports BulkOperationStatus FAILED, FailureCode "ValidationException" and FailedItemCount 1, none of the object's records is written, and the ERROR report holds exactly one row {"itemLocation": {"inputSourceArn": "arn:<partition>:s3:::<bucket>/<key>"}, "errorMessages": ["The S3 object could not be decompressed"]} — with no item index, because the failure is the object's, not a record's.
Emulator: the run settles BulkOperationStatus "COMPLETED_WITH_ERRORS" with FailureCode absent (None) and FailedItemCount 1.
Why: a caller that gates on FAILED/FailureCode treats a wholly unread source as a partially successful load and proceeds on data that was never imported.
Fix: the bulk-operation run state machine's grading — a source-level decompression failure must terminate the run FAILED and set FailureCode, not be folded into the per-item error count.
Traces: dynamodb.bulk-put-items-uncompressed-object-under-gzip-declaration-rejected

Cause 6 of 6: a bulk put during a GSI build is not refused, and the index never leaves CREATING.
AWS: StartBulkPutItems on a table whose new global secondary index is still being built is refused ResourceInUseException "Table has ongoing index operations, please wait and try again" (fixed text) and starts no operation — ListBulkOperations shows none for the table. Once the index reaches ACTIVE the same request is accepted and completes COMPLETED with every record processed and served through that index.
Emulator: the index created by UpdateTable never leaves CREATING — DescribeTable reports the table ACTIVE with indexes {'by-shelf': 'CREATING'} at the deadline — so the refusal can never be observed and the follow-up load never runs. (The open issue 20261228T222342Z-dynamodb-secondary-index-and-table-deletion-state-never.md describes non-converging index state for other checks; this check is not listed there and is filed here on its own replay key.)
Fix: the GSI create/backfill state machine in the table state, plus StartBulkPutItems' admission check for a table with an index operation in flight.
Traces: dynamodb.bulk-put-items-while-index-backfills-rejected

## Evidence
Expected vs actual, as replayed:

1) StartBulkPutItems over an S3 prefix
   Expected: accepted, BulkOperationDescription.BulkOperationArn returned.
   Actual: botocore.errorfactory.LimitExceededException ... "(reached max retries: 3): This emulator cannot import from bucket sim2real-bpbusy-83ebdf086c64: one import reads at most 100000 items and 134217728 bytes of source data. DynamoDB itself imposes no such limit; import a smaller source." (same on sim2real-bpkeep-242c0267cb8f).

2) Ungranted caller
   Expected: ('AccessDeniedException', "User: <session> is not authorized to perform: dynamodb:BulkPutItems on resource: <tableArn> because no identity-based policy allows the dynamodb:BulkPutItems action").
   Actual: ('AccessDeniedException', 'User: arn:aws:sts::000000000000:assumed-role/.../bulk-elsewhere is not authorized to perform: dynamodb:StartBulkPutItems on resource: arn:aws:dynamodb:us-west-2:000000000000:table/... because no identity-based policy allows the dynamodb:StartBulkPutItems action').

3) Caller denied by the table's resource policy
   Expected: ('AccessDeniedException', "User: <session> is not authorized to perform: dynamodb:BulkPutItems on resource: <tableArn> with an explicit deny in a resource-based policy").
   Actual: ('AccessDeniedException', 'User: arn:aws:sts::000000000000:assumed-role/.../bulk-fenced is not authorized to perform: dynamodb:StartBulkPutItems on resource: arn:aws:dynamodb:us-west-2:000000000000:table/... because no identity-based policy allows the dynamodb:StartBulkPutItems action').

4) Table carrying a replica
   Expected: ('ValidationException', 'Bulk operations are not supported for global table replica: <tableName>'), nothing written.
   Actual: accepted — "a bulk put on a table with a replica was accepted as 'arn:aws:dynamodb:us-west-2:000000000000:bulk-operation/01798569959842-09d19476'".

5) Uncompressed object under InputCompressionType GZIP
   Expected: (BulkOperationStatus, FailureCode, FailedItemCount) == ('FAILED', 'ValidationException', 1) and one ERROR row {'itemLocation': {'inputSourceArn': 'arn:aws:s3:::<bucket>/plain/records.json'}, 'errorMessages': ['The S3 object could not be decompressed']}.
   Actual: ('COMPLETED_WITH_ERRORS', None, 1).

6) Bulk put while a GSI builds
   Expected: ('ResourceInUseException', 'Table has ongoing index operations, please wait and try again'), no operation listed; then the index ACTIVE and the same request COMPLETED.
   Actual: "table 'ACTIVE', indexes {'by-shelf': 'CREATING'} at the deadline" — the index never settles.

Model references: Smithy StartBulkPutItems errors (IdempotentParameterMismatchException, InvalidEndpointException, LimitExceededException, ResourceInUseException, ResourceNotFoundException); InputS3Configuration/OutputS3Configuration required.

## Steps to Reproduce
1. Create an S3 bucket in the Region, put a DYNAMODB_JSON source object under a prefix, and CreateTable a PAY_PER_REQUEST table with pk(HASH).
2. StartBulkPutItems(ClientToken, TableName, InputS3Configuration={S3Bucket, S3KeyPrefix, InputFormat: DYNAMODB_JSON}, OutputS3Configuration={S3Bucket, S3KeyPrefix, OutputType:[ERROR]}) -> observe LimitExceededException naming the emulator's 100000-item / 134217728-byte ceiling.
3. Assume a role with no dynamodb:BulkPutItems grant on the table and call StartBulkPutItems -> read the action name in the AccessDeniedException message.
4. PutResourcePolicy on the table with an explicit Deny of the bulk-put action for that role, then call StartBulkPutItems as the role -> read the reason clause.
5. UpdateTable ReplicaUpdates=[{Create:{RegionName: <other region>}}], wait until the replica is ACTIVE, then StartBulkPutItems on the table -> observe it accepted.
6. Put a NON-gzip object under a prefix and StartBulkPutItems with InputCompressionType GZIP; poll DescribeBulkOperation to a terminal state -> read BulkOperationStatus/FailureCode/FailedItemCount and the ERROR report rows.
7. UpdateTable GlobalSecondaryIndexUpdates=[{Create:{IndexName, KeySchema, Projection}}], then immediately StartBulkPutItems -> observe no ResourceInUseException, and poll DescribeTable to see the index stay CREATING.
