Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodb__stepfunctions.sdk-batch-write-item-task-with-26-requests-rejected-while-25-are-written
Issue-Key: dynamodb__stepfunctions.sdk-batch-write-item-task-with-26-requests-rejected-while-25-are-written|run#27|AssertionError|assert got == expected, f"26 requests failed with {got!r}, expected {expected!r}"
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810 com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: 116423c73b70e2efa1dc6c093a962f128cca2d83

# dynamodb: the BatchWriteItem over-25-requests ValidationException message echoes the whole request value instead of AWS's 'Value at 'RequestItems.<table>.member'' element-path sentence

> _Note: this issue was identified against the code base at commit `116423c73b70e2efa1dc6c093a962f128cca2d83`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchWriteItem

## Description
THIS BUNDLE CONTAINS 1 CAUSE. It must be closed before submitting.

Cause 1 of 1: a BatchWriteItem whose per-table write list holds 26 entries is correctly REFUSED (the Step Functions aws-sdk:dynamodb:batchWriteItem task ends FAILED, error name 'DynamoDb.DynamoDbException', HTTP 400 underneath, and none of the 26 items is written), but the ValidationException message DynamoDB renders for that refusal is a different sentence from the one the recording shows. Failing check: dynamodb__stepfunctions.sdk-batch-write-item-task-with-26-requests-rejected-while-25-are-written. The check is not marked ALREADY FILED and not marked OWNED in the replay report.

AWS: Smithy (services/service-com-amazonaws-dynamodb-dynamodb-20120810/smithy-model/com-amazonaws-dynamodb-dynamodb-20120810.json): BatchWriteItem.RequestItems -> BatchWriteItemRequestMap, a map with @length min 1 max 25 whose key targets TableArn (@length 1..1024) and whose value targets WriteRequests, a list with @length min 1 max 25; so 26 write requests for one table breaks a 25-element bound and is refused 400 with a 'validation error detected' message. The recorded message for THIS path is the element-path form with NO value echo. Its fixed text is: "1 validation error detected: Value at 'RequestItems." ... ".member' failed to satisfy constraint: Member must have length less than or equal to 25", followed by the SDK-appended tail " (Service: DynamoDb, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)". Its variable parts are only: the table name interpolated into the member path (taken from the request's RequestItems key), the bound 25 (the model's @length max on the map value / WriteRequests), the request id and the SDK attempt count (per-run values, normalised by the check). The error name 'DynamoDb.DynamoDbException' and the FAILED task status are already correct.

Emulator: for the same 26-request batch it answers, verbatim from the replay output, error 'DynamoDb.DynamoDbException' with a message that instead opens with a value echo and dumps the entire parsed request: "1 validation error detected: Value '{<table>=[WriteRequest(putRequest=PutRequest(item={pk=AttributeValue(s=over-00, n=null, b=null, iNT=null, dECIMAL=null, dOUBLE=null, sS=null, nS=null, bS=null, iNTSET=null, dECIMALSET=null, dOUBLESET=null, m=null, l=null, nULL=null, bOOL=null)}, workloadProfileName=null), deleteRequest=null), WriteRequest(putRequest=PutRequest(item={pk=AttributeValue(s=over-01, ..." — one rendered WriteRequest/PutRequest/AttributeValue tuple per submitted entry, every unset AttributeValue field spelled out as '=null'. So the divergences in this rendering are: (a) a "Value '<whole request echoed>' at " frame where the recording has a bare "Value at "; (b) the member path is lost inside that echo instead of being the element path 'RequestItems.<table>.member'; (c) the message grows with the request (kilobytes for 26 trivial single-attribute items), which is not what the recording for this path shows.

NOTE for the fixer — a conflicting recorded form exists and must not be traded away: the open issue 20261225T144844Z-appsync-dynamodb-the-batchwriteitem-25-item-map-value.md asks for the value-echo form ("Value '{<table>=[" ... "' at 'requestItems' failed to satisfy constraint: Map value must satisfy constraint: [Member must have length less than or equal to 25, Member must have length greater than or equal to 1]") for the AppSync-mediated 26-entry batches, and those appsync__dynamodb checks pass today, i.e. the emulator currently emits the echo form globally. This check records the element-path, no-echo form for the same cap on the Step Functions AWS-SDK-integration path. Both are recorded AWS behaviour, so the renderer must reproduce each recorded form for its own path rather than being flipped wholesale from one to the other; re-replay both this check and the four appsync__dynamodb batch checks before closing. Hypothesis: the two forms come from two different validation sites (top-level map-value constraint vs per-element list-length constraint), so the renderer needs both clause shapes rather than one.

Why: the message is part of the refusal contract. A client that matches, logs or parses this refusal — here a Step Functions state machine whose task 'cause' is the DynamoDB message, and any Catch/Retry or downstream handler keyed on it — sees a foreign sentence for a request AWS refuses with a known one, and it never finds the "Value at 'RequestItems.<table>.member'" segment that names which table's list broke the cap. The unbounded echo also means the cause string scales with the rejected request, so a state machine's error output and execution history carry kilobytes of rendered request where AWS carries one sentence.

Fix: the DynamoDB request-constraint validation-message renderer in the dynamodb service crate — the clause builder used by BatchWriteItem input validation for the 25-entry cap on RequestItems/WriteRequests. It must emit the element-path, no-echo sentence for this violation site while keeping the map-value echo form the AppSync-recorded path needs. Regression guards (all currently passing and to stay passing): the 25-request arm must still SUCCEED with UnprocessedItems == {} and store all 25 keys; the refused 26-request batch must still write nothing and leave the 25 stored keys untouched; the error name must stay 'DynamoDb.DynamoDbException' with status 400.

Traces: dynamodb__stepfunctions.sdk-batch-write-item-task-with-26-requests-rejected-while-25-are-written. The table name, request id and SDK attempt count in the quoted texts are that run's values filling the template, not part of the requirement.

## Evidence
Behavioral suite replay against the emulator built from this checkout: 2848/2943 checks passed (96.8%), 78 mismatched, 17 errored, bootstrap_signal false — both dynamodb and stepfunctions answer, so this is a fidelity defect, not a service that is down.

[mismatch] dynamodb__stepfunctions.sdk-batch-write-item-task-with-26-requests-rejected-while-25-are-written, at check line 185:
  assert got == expected, f"26 requests failed with {got!r}, expected {expected!r}"
  AssertionError: 26 requests failed with ('DynamoDb.DynamoDbException', "1 validation error detected: Value '{sim2real-xsvc-bwi-d2e0400e2650=[WriteRequest(putRequest=PutRequest(item={pk=AttributeValue(s=over-00, n=null, b=null, iNT=null, dECIMAL=null, dOUBLE=null, sS=null, nS=null, bS=null, iNTSET=null, dECIMALSET=null, dOUBLESET=null, m=null, l=null, nULL=null, bOOL=null)}, workloadProfileName=null), deleteRequest=null), WriteRequest(putRequest=PutRequest(item={pk=AttributeValue(s=over-01, ... [one such tuple per submitted entry] ..."

Expected (the check's recorded tuple, request id and SDK attempt count scrubbed to <id>/<n> by the check itself):
  ("DynamoDb.DynamoDbException",
   "1 validation error detected: Value at 'RequestItems.<table>.member' failed to satisfy constraint: Member must have length less than or equal to 25 (Service: DynamoDb, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)")

Everything else in the check passed before this assertion: the 25-request arm SUCCEEDED, returned UnprocessedItems == {} and stored exactly the 25 'ok-NN' keys; the 26-request arm did end FAILED with the correct error name; and the post-refusal scan still shows only the 25 'ok-NN' keys, so the refused batch wrote nothing. Only the message text diverges.

Model used: BatchWriteItemRequestMap — type map, @length min 1 max 25, key -> TableArn (@length 1..1024), value -> WriteRequests (list, @length min 1 max 25). The 26-entry per-table list breaks that 25 bound, which is the constraint both message forms name.

Related but NOT covering this check: 20261225T144844Z-appsync-dynamodb-the-batchwriteitem-25-item-map-value.md (open) carries the appsync__dynamodb replay keys for the same cap and asks for the value-echo/'requestItems' map-value form; it does not carry this check's replay key, and those appsync checks pass in this run.

## Steps to Reproduce
0. Clone the repo, build and boot the emulator from this checkout, then replay the behavioural suite (simparity-behavioral-aws-v1).
1. CreateTable(TableName=<t>, BillingMode='PAY_PER_REQUEST', KeySchema=[{pk,HASH}], AttributeDefinitions=[{pk,S}]) and wait for table_exists.
2. Create an IAM role trusted by states.amazonaws.com with an inline policy allowing dynamodb:BatchWriteItem on the table ARN, and an EXPRESS state machine with one Task: Resource 'arn:aws:states:::aws-sdk:dynamodb:batchWriteItem', Parameters {"RequestItems.$": "$.items"}.
3. StartSyncExecution with input {"items": {<t>: [25 PutRequest entries]}} — must SUCCEED, output UnprocessedItems == {}, and all 25 keys readable by a consistent Scan (passes today).
4. StartSyncExecution with input {"items": {<t>: [26 PutRequest entries]}} — must end FAILED with error 'DynamoDb.DynamoDbException' (correct today) and cause exactly "1 validation error detected: Value at 'RequestItems.<t>.member' failed to satisfy constraint: Member must have length less than or equal to 25 (Service: DynamoDb, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)". The emulator instead returns a cause that opens "1 validation error detected: Value '{<t>=[WriteRequest(putRequest=PutRequest(item={pk=AttributeValue(s=..., n=null, ... )}), workloadProfileName=null), deleteRequest=null), ..." — the whole parsed request echoed, no 'Value at ' frame and no 'RequestItems.<t>.member' path.
5. Equivalently, call BatchWriteItem(RequestItems={<t>: [26 PutRequest entries]}) directly against the dynamodb endpoint and read Error.Message: same divergence, minus the SDK-appended ' (Service: ... ) (SDK Attempt Count: ...)' tail.
6. Regression guards: the refused 26-request batch must still write nothing (re-Scan must show only the 25 'ok-NN' keys); a 25-request batch must still be accepted in full; and the four appsync__dynamodb 26-entry batch checks (appsync-js-batch-delete-over-25-keys-rejected, appsync-js-batch-put-over-25-items-rejected-and-writes-nothing, event-api-onpublish-batch-put-over-25-items-rejected, vtl-batch-delete-item-of-26-keys-rejected-and-table-unchanged), which record the value-echo/'requestItems' map-value form and pass today, must keep passing.
7. Re-replay dynamodb__stepfunctions.sdk-batch-write-item-task-with-26-requests-rejected-while-25-are-written; it must pass before closing.
