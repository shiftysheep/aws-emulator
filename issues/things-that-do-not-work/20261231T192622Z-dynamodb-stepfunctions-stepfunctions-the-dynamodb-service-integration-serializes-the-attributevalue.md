Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodb__stepfunctions.put-item-task-return-values-all-old-carries-replaced-item dynamodb__stepfunctions.read-then-put-workflow-overwrites-a-change-made-between-its-read-and-write
Issue-Key: dynamodb__stepfunctions.put-item-task-return-values-all-old-carries-replaced-item|run#26|AssertionError|assert old == seeded, f"ALL_OLD over an existing key returned {old!r}, expected {seeded!r}"
Issue-Key: dynamodb__stepfunctions.read-then-put-workflow-overwrites-a-change-made-between-its-read-and-write|run#32|AssertionError|assert desc["status"] == "SUCCEEDED", (
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810 com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: d216f9cac7da42e9671bf4746e2767b1e3dfd05f

# stepfunctions: the DynamoDB service integration serializes the AttributeValue boolean member as "Bool" instead of "BOOL", so task results carry an unreadable attribute-value key

> _Note: this issue was identified against the code base at commit `d216f9cac7da42e9671bf4746e2767b1e3dfd05f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExecution

## Description
Cause 1 of 1: a Step Functions Task using an `arn:aws:states:::dynamodb:*` service integration renders a DynamoDB AttributeValue of boolean type with the member name `Bool`, where the DynamoDB wire shape (and therefore every AWS-produced task result) uses `BOOL`. Failing checks: dynamodb__stepfunctions.put-item-task-return-values-all-old-carries-replaced-item, dynamodb__stepfunctions.read-then-put-workflow-overwrites-a-change-made-between-its-read-and-write.

AWS: Smithy (com.amazonaws.dynamodb): `AttributeValue` is a union whose boolean member is named `BOOL` (target BooleanAttributeValue, documented as `"BOOL": true`); the null member is `NULL`. The Step Functions optimized/SDK DynamoDB integrations put the service's own response JSON into the task result unchanged, so a getItem Task's `Item` and a putItem Task's `Attributes` carry boolean attributes as `{"BOOL": true|false}` — the exact same key the DynamoDB API returns and the same key a client wrote with. Consequently a `ResultPath`/`Parameters` JSONPath such as `$.Item.<attr>.BOOL` resolves, and an ALL_OLD `Attributes` map compares equal to the item that was written through the DynamoDB API.

Emulator: the same boolean attribute comes back under the key `Bool` (initial capital, remainder lower-case). In the ALL_OLD check the putItem Task's `Attributes` is `{'pk': {'S': 'old-<uuid>'}, 'rev': {'N': '1'}, 'note': {'S': 'original'}, 'meta': {'M': {'team': {'S': 'blue'}, 'live': {'Bool': True}}}}` where the item seeded through DynamoDB's own PutItem was `... 'live': {'BOOL': True}` — i.e. the nested boolean inside an `M` is renamed on the way out. In the read-then-put check the getItem Task result is `{"Item":{"open":{"Bool":false},"pk":{"S":"gate"}},"SdkHttpMetadata":{...}}`, so the downstream state's field `open.$` = `$.Item.open.BOOL` cannot be resolved and the execution ends FAILED with error `States.Runtime` and cause "An error occurred while executing the state 'CheckGate' (entered at the event id #7). The JSONPath '$.Item.open.BOOL' specified for the field 'open.$' could not be found in the input '<the task result above>'" — the fixed text of that States.Runtime cause is AWS's, but it only fires because the key is `Bool`. The plain DynamoDB data plane serializes `BOOL` correctly (the direct PutItem/GetItem round-trips in these same checks pass), so the renaming is introduced by the Step Functions integration's own rendering of the DynamoDB response, not by DynamoDB.

Why: every state machine that reads or writes a boolean attribute through a DynamoDB task is broken. A Choice/Pass/Task that references `$.Item.<attr>.BOOL` — the path AWS's own documentation and every generated workflow uses — fails the execution with States.Runtime, and a workflow that merely passes the result along silently emits a payload no DynamoDB-typed consumer (an SDK unmarshaller, a later putItem Task, a Lambda using the standard deserializer) can read: an unknown union member is rejected or dropped, turning a boolean into a missing attribute. The defect is invisible in the DynamoDB service itself, so it only shows up once an orchestration is wired together.

Fix: the Step Functions service integration that renders a DynamoDB response into a task result — the AttributeValue serialization used by the `arn:aws:states:::dynamodb:getItem`/`putItem`/`updateItem`/`deleteItem` resources (the result is being produced from the Rust union's variant identifier rather than the modeled wire member name, so `BOOL` becomes `Bool`; audit `NULL`/`NS`/`BS`/`SS` in the same mapping for the same fault) must emit the member names exactly as the DynamoDB Smithy model spells them.

Traces: dynamodb__stepfunctions.put-item-task-return-values-all-old-carries-replaced-item (putItem with ReturnValues ALL_OLD; `Attributes` carries `{'live': {'Bool': True}}` nested in an `M`), dynamodb__stepfunctions.read-then-put-workflow-overwrites-a-change-made-between-its-read-and-write (getItem Task result carries `{"open":{"Bool":false}}`, execution FAILED States.Runtime on `$.Item.open.BOOL`).

## Evidence
Behavioral replay, suite simparity-behavioral-aws-v1, service heading `### dynamodb__stepfunctions`:

1. [mismatch] dynamodb__stepfunctions.put-item-task-return-values-all-old-carries-replaced-item
   AssertionError: ALL_OLD over an existing key returned {'meta': {'M': {'team': {'S': 'blue'}, 'live': {'Bool': True}}}, 'pk': {'S': 'old-<uuid>'}, 'note': {'S': 'original'}, 'rev': {'N': '1'}}, expected {'pk': {'S': 'old-<uuid>'}, 'rev': {'N': '1'}, 'note': {'S': 'original'}, 'meta': {'M': {'team': {'S': 'blue'}, 'live': {'BOOL': True}}}}
   Expected vs actual: the only difference is the attribute-value member name of the boolean — expected `BOOL`, got `Bool`. The key value `old-<uuid>` is a per-run value and is not part of the requirement.

2. [mismatch] dynamodb__stepfunctions.read-then-put-workflow-overwrites-a-change-made-between-its-read-and-write
   AssertionError: execution ended 'FAILED': 'States.Runtime' "An error occurred while executing the state 'CheckGate' (entered at the event id #7). The JSONPath '$.Item.open.BOOL' specified for the field 'open.$' could not be found in the input '{\"Item\":{\"open\":{\"Bool\":false},\"pk\":{\"S\":\"gate\"}},\"SdkHttpMetadata\":{...},\"SdkResponseMetadata\":{...}}'"
   Expected: status SUCCEEDED, with the getItem Task result exposing `Item.open.BOOL`. Actual: the result exposes `Item.open.Bool`, so the JSONPath misses and the execution fails. (The request id and the HTTP metadata block in that cause are per-run values.)

Cross-check inside the same checks: the boolean item is written and read back through the DynamoDB API itself (`put_item`/`get_item` with `{"BOOL": true}`) without complaint, and the DynamoDB-only checks covering AttributeValue round-trips pass — only the Step Functions task result renames the member.

Smithy reference used: com.amazonaws.dynamodb#AttributeValue is a union with members S, N, B, SS, NS, BS, M, L, NULL, BOOL; the boolean member is `BOOL` (doc: `"BOOL": true`).

## Steps to Reproduce
1. Create an on-demand DynamoDB table with a single String hash key `pk`.
2. PutItem (DynamoDB API) an item carrying a boolean attribute, e.g. {"pk": {"S": "gate"}, "open": {"BOOL": false}} — optionally nested inside an M, e.g. {"meta": {"M": {"live": {"BOOL": true}}}}.
3. Create a role trusted by states.amazonaws.com with dynamodb:GetItem/PutItem on the table, and a state machine whose first state is a Task with Resource arn:aws:states:::dynamodb:getItem, Parameters {TableName, Key {pk {S: "gate"}}}, followed by a state that consumes the boolean via `"open.$": "$.Item.open.BOOL"`.
4. StartExecution and DescribeExecution. Observe the execution ends FAILED with States.Runtime because the task result holds `{"open":{"Bool":false}}`; AWS returns `{"open":{"BOOL":false}}` and the execution SUCCEEDs.
5. Equivalently, run a Task with Resource arn:aws:states:::dynamodb:putItem and ReturnValues ALL_OLD over the seeded key and inspect the result's `Attributes`: the boolean (including one nested in an `M`) comes back under `Bool` instead of `BOOL`.
6. Re-replay both listed checks after the fix: every attribute-value member name in a DynamoDB task result must match the DynamoDB wire spelling (`BOOL`, `NULL`, `SS`, `NS`, `BS`, ...).
