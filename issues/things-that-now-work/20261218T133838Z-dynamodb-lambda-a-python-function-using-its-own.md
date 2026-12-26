Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodb__lambda.lambda-vendored-boto3-conditional-put-on-an-existing-key-is-rejected
Issue-Key: dynamodb__lambda.lambda-vendored-boto3-conditional-put-on-an-existing-key-is-rejected|_invoke#12|Timeout|response = lam.invoke(FunctionName=name, Payload=json.dumps(event).encode())
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 45ac5e5342598784795728d1d9b3dc3cfe169110

# dynamodb__lambda: a Python function using its own packaged boto3 never completes a conditional PutItem — Invoke never returns and the check runs out its 60 s budget

> _Note: this issue was identified against the code base at commit `45ac5e5342598784795728d1d9b3dc3cfe169110`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Invoke

## Description
Cause 1 of 1: Lambda Invoke of a python3.13 function that bundles its own boto3/botocore in the deployment package and calls DynamoDB PutItem with a ConditionExpression never produces a response, so the conditional-refusal behaviour is unobservable.

AWS: DynamoDB PutItem is modelled with ConditionExpression and with ConditionalCheckFailedException among its errors (Smithy: PutItem.ConditionExpression -> ConditionExpression; error ConditionalCheckFailedException, errorKind client, httpError 400). A PutItem whose ConditionExpression `attribute_not_exists(pk)` is false for the key is refused with HTTP 400 and error code `ConditionalCheckFailedException`; the message AWS returns for that error class is the fixed text `The conditional request failed` (no variable parts). The write does not take effect, so the previously stored item is left unchanged. The function's own packaged boto3 reaches DynamoDB through default endpoint resolution exactly like the runtime-provided SDK, and `botocore.__file__` inside the sandbox is the packaged copy under the task root (`/var/task/botocore/__init__.py`). The first (unconditional-by-predicate) put succeeds with no error.

Emulator: the Invoke call made from the check never returns. The replay reports `Error: Check timed out after 60.0s` — the whole check is killed at its 60 s budget inside `_invoke`'s `lam.invoke(FunctionName=name, Payload=...)`. No status, no payload, no error code ever comes back; neither the successful first put nor the refused second put is observable, and the stored-item read-back is never reached. Hypothesis: the call path a function's own packaged boto3 takes out of the sandbox to the DynamoDB endpoint never completes, so the handler never returns and the invocation hangs rather than being refused.

Why: a client that packages its own boto3 (the standard way of pinning an SDK version in a Lambda deployment package) gets a hung invocation instead of a response. Error handling built on ConditionalCheckFailedException — optimistic-concurrency and idempotent-insert patterns, which depend on seeing HTTP 400 / `ConditionalCheckFailedException` / `The conditional request failed` — can never run, and callers block for the whole function timeout instead of receiving the modelled refusal.

Fix: the Lambda execution sandbox's outbound AWS endpoint path used by a function's OWN packaged boto3 (endpoint/credential plumbing presented to the sandbox and the egress route to the DynamoDB front door), plus Invoke's behaviour when the handler does not complete — an unreachable dependency must surface as a function error or timeout response, never as an Invoke that never answers.

Notes on related issues: open issue 20261217T065200Z-dynamodb-lambda-the-node-runtime-s-bundled-aws.md describes a similar vendored-boto3 hang as its Cause 2, but the replay did not mark this check as owned by it (its recorded replay key for this check no longer matches the observed failure frame), so that issue does not carry this failure. Fixed issue 20261215T164728Z-dynamodb-lambda-the-vendored-boto3-conditional-put-scenario.md claimed this scenario; the scenario still reaches no verdict, now hanging rather than being refused.

Traces: dynamodb__lambda.lambda-vendored-boto3-conditional-put-on-an-existing-key-is-rejected

## Evidence
Failing check: [mismatch] dynamodb__lambda.lambda-vendored-boto3-conditional-put-on-an-existing-key-is-rejected
Replay detail: `Error: Check timed out after 60.0s` (the budget is consumed inside `_invoke` at `response = lam.invoke(FunctionName=name, Payload=json.dumps(event).encode())`).

Expected (AWS):
- Invoke #1 (handler puts pk with ConditionExpression attribute_not_exists(pk) on an absent key) returns 200 with payload {"botocore_file": "/var/task/botocore/__init__.py", "code": null, "message": null}.
- Invoke #2 (same key now present) returns 200 with payload whose code/message are ("ConditionalCheckFailedException", "The conditional request failed") — the handler catching botocore ClientError for the 400 the DynamoDB front door returned. `ConditionalCheckFailedException` is the error code and `The conditional request failed` is the message's complete fixed text.
- GetItem(ConsistentRead=true) on the key still returns the item written by the first put, i.e. {"pk": {"S": <key>}, "v": {"S": "first"}} — the refused put changed nothing.

Actual (emulator):
- No response at all. Invoke does not answer within the 60 s check budget; no HTTP status, no payload and no error code is produced for either invocation, so neither the success leg, the ConditionalCheckFailedException leg, nor the unchanged-item read-back is reached.

## Steps to Reproduce
1. CreateTable with BillingMode=PAY_PER_REQUEST, one HASH key attribute `pk` (S); wait for table_exists.
2. CreateRole trusting lambda.amazonaws.com, with an inline policy allowing only `dynamodb:PutItem` on that table ARN.
3. Build a deployment zip containing index.py plus the caller's OWN boto3/botocore/s3transfer/jmespath/dateutil/urllib3/six (vendored at the package root). The handler creates boto3.client('dynamodb') and calls put_item(TableName=event['table'], Item={'pk': {'S': event['pk']}, 'v': {'S': event['value']}}, ConditionExpression='attribute_not_exists(pk)'), returning botocore.__file__ plus the ClientError's Error.Code and Error.Message when one is raised.
4. CreateFunction with Runtime=python3.13, Handler=index.handler, Code.ZipFile=<zip>, Timeout=30, MemorySize=512; wait until State=Active.
5. Invoke with {"table": <table>, "pk": <new key>, "value": "first"} — AWS: 200, payload code=null, message=null, botocore_file=/var/task/botocore/__init__.py.
6. Invoke again with {"table": <table>, "pk": <same key>, "value": "second"} — AWS: 200, payload code="ConditionalCheckFailedException", message="The conditional request failed".
7. GetItem(Key={pk}, ConsistentRead=true) — AWS: the item still holds v="first".
Observed: step 5/6's Invoke never returns; the check is killed at its 60 s budget.
