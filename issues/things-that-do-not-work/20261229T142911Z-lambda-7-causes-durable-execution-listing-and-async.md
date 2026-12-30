Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda.durable-async-only-version-refuses-sync-invoke-rejected lambda.durable-list-marker-replayed-under-the-other-order-rejected lambda.durable-list-window-not-after-its-start-rejected lambda.durable-list-qualifier-scopes-executions-to-their-version lambda.provisioned-concurrency-on-a-version-its-alias-already-provisions-rejected lambda.provisioned-concurrency-on-an-alias-to-an-already-provisioned-version-rejected lambda.provisioned-concurrency-on-a-weighted-alias-rejected lambda.sqs-mapping-onto-tenant-isolated-function-rejected lambda.retarget-sqs-mapping-onto-tenant-isolated-function-rejected
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda.durable-async-only-version-refuses-sync-invoke-rejected|_refusal#27|AssertionError|raise AssertionError(
Issue-Key: lambda.durable-list-marker-replayed-under-the-other-order-rejected|_refusal#20|AssertionError|raise AssertionError(f"expected the page request to be refused, but it answered {answered!r}")
Issue-Key: lambda.durable-list-window-not-after-its-start-rejected|_refusal#17|AssertionError|raise AssertionError(f"expected the listing to be refused, but it answered {answered!r}")
Issue-Key: lambda.durable-list-qualifier-scopes-executions-to-their-version|_start_and_finish#11|AssertionError|assert got["Status"] not in _ENDED, (
Issue-Key: lambda.provisioned-concurrency-on-a-version-its-alias-already-provisions-rejected|_refusal#13|AssertionError|raise AssertionError(f"the request was accepted where a refusal was expected: {out!r}")
Issue-Key: lambda.provisioned-concurrency-on-an-alias-to-an-already-provisioned-version-rejected|_refusal#13|AssertionError|raise AssertionError(f"the request was accepted where a refusal was expected: {out!r}")
Issue-Key: lambda.provisioned-concurrency-on-a-weighted-alias-rejected|_refusal#24|AssertionError|raise AssertionError(f"the request was accepted where a refusal was expected: {out!r}")
Issue-Key: lambda.sqs-mapping-onto-tenant-isolated-function-rejected|run#30|AssertionError|raise AssertionError(
Issue-Key: lambda.retarget-sqs-mapping-onto-tenant-isolated-function-rejected|run#20|AssertionError|raise AssertionError(f"retarget onto the PER_TENANT function accepted: {moved.get('State')!r}")
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 78259c51607ac82766bb27d9df56f1bd61b1566e

# lambda: 7 causes — durable-execution listing and async-only guards accept requests AWS refuses, the durable Python context lacks lambda_context, provisioned concurrency is never checked for overlap or weighted aliases, and SQS mappings onto PER_TENANT functions are accepted

> _Note: this issue was identified against the code base at commit `78259c51607ac82766bb27d9df56f1bd61b1566e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListDurableExecutionsByFunction

## Description
Seven net-new root causes under ### lambda, in the durable-execution, provisioned-concurrency and tenant-isolation guards. Each is numbered with its own failing check ids.

Cause 1 of 7: a synchronous Invoke of an async-only durable version is accepted.
AWS: Smithy: Invoke declares ModeNotSupportedException (client, HTTP 400); a function version whose DurableConfig admits only asynchronous execution refuses a RequestResponse Invoke with that modelled refusal naming the version. Only an Event/durable start is accepted.
Emulator: the synchronous Invoke answers StatusCode 200 with no FunctionError, running the handler.
Why: a client gets a synchronous result from a version AWS declares async-only, so code written against the refusal (and the long-running semantics behind it) behaves differently here.
Fix: the invocation-mode guard in the Lambda Invoke handler for durable versions.
Traces: lambda.durable-async-only-version-refuses-sync-invoke-rejected.

Cause 2 of 7: a pagination marker replayed under the other sort order is accepted.
AWS: Smithy: ListDurableExecutionsByFunction is @paginated (Marker/NextMarker) and takes ReverseOrder; it declares InvalidParameterValueException (client, HTTP 400). A Marker minted under one ReverseOrder value and replayed with the flipped value is REFUSED with that modelled error — the marker encodes the order it was issued for.
Emulator: the flipped-order page request answers HTTP 200 with 'DurableExecutions': [].
Why: a paginating client silently loses the tail of a listing instead of being told its marker does not belong to the request.
Fix: marker validation in the ListDurableExecutionsByFunction handler — bind the marker to the ReverseOrder (and filter set) it was issued under and refuse a mismatch.
Traces: lambda.durable-list-marker-replayed-under-the-other-order-rejected.

Cause 3 of 7: an inverted StartedAfter/StartedBefore window is accepted.
AWS: Smithy: the same operation takes StartedAfter and StartedBefore (ExecutionTimestamp) and declares InvalidParameterValueException (client, HTTP 400). A window whose StartedBefore is not after StartedAfter is refused with that error naming the two members.
Emulator: the listing answers HTTP 200 with 'DurableExecutions': [].
Why: a client that transposes its window gets a plausible empty page instead of a validation error and concludes no executions exist.
Fix: input validation of the time window in the ListDurableExecutionsByFunction handler.
Traces: lambda.durable-list-window-not-after-its-start-rejected.

Cause 4 of 7: the Python durable execution context does not expose lambda_context, so every durable handler step fails.
AWS: recorded behavior only. A durable function's handler receives a context object that carries the durable execution surface, including the lambda_context attribute the managed runtime wires in; reading it inside the handler works and the execution proceeds to SUCCEEDED.
Emulator: the execution ends FAILED with ErrorType AttributeError and ErrorMessage "'LambdaContext' object has no attribute 'lambda_context'", so no durable step completes.
Why: any durable handler written against the documented context crashes on its first access; the qualifier-scoping behaviour under test can never be reached.
Fix: the Lambda Python runtime's durable context object — it must expose lambda_context (and the rest of the durable context contract) to the handler.
Traces: lambda.durable-list-qualifier-scopes-executions-to-their-version.

Cause 5 of 7: PutProvisionedConcurrencyConfig accepts an allocation that overlaps one already in place through the other qualifier.
AWS: Smithy: PutProvisionedConcurrencyConfig declares ResourceConflictException (client, HTTP 409). Provisioned concurrency may not be configured twice for the same underlying version: a version whose alias already provisions it, and an alias pointing at a version that already provisions it, are both refused 409 with a message naming the conflicting qualifier.
Emulator: both calls answer HTTP 202 with Status IN_PROGRESS and RequestedProvisionedConcurrentExecutions echoed back, creating a second overlapping allocation.
Why: a client double-books (and is double-charged for) the same version's provisioned capacity, and a configuration AWS would never admit ends up in state.
Fix: the overlap check in the PutProvisionedConcurrencyConfig handler — resolve the qualifier to its version and refuse when that version is already provisioned through another qualifier.
Traces: lambda.provisioned-concurrency-on-a-version-its-alias-already-provisions-rejected, lambda.provisioned-concurrency-on-an-alias-to-an-already-provisioned-version-rejected.

Cause 6 of 7: PutProvisionedConcurrencyConfig accepts a weighted alias.
AWS: an alias with RoutingConfig (additional version weights) cannot carry provisioned concurrency; AWS refuses the call with the modelled InvalidParameterValueException (client, HTTP 400) naming the alias.
Emulator: the call answers HTTP 202 with Status IN_PROGRESS.
Why: capacity is reported as provisioned for an alias that routes across two versions, so neither version's allocation reflects reality.
Fix: the same handler — refuse a qualifier that resolves to an alias with a RoutingConfig.
Traces: lambda.provisioned-concurrency-on-a-weighted-alias-rejected.

Cause 7 of 7: an SQS event source mapping is created on, and retargeted onto, a tenant-isolated (PER_TENANT) function.
AWS: a function whose TenancyConfig selects PER_TENANT cannot be the target of an SQS event source mapping; both CreateEventSourceMapping naming it and UpdateEventSourceMapping retargeting an existing mapping onto it are REFUSED with a client error (InvalidParameterValueException, 400) naming the function and its tenancy mode. No mapping is created or moved.
Emulator: both calls succeed and the mapping is reported in State 'Disabled' against the PER_TENANT function.
Why: a client ends up with a mapping that can never deliver (and no error telling it why), and an existing working mapping can be silently moved onto an invalid target.
Fix: the target-function tenancy guard in the Create/UpdateEventSourceMapping handlers.
Traces: lambda.sqs-mapping-onto-tenant-isolated-function-rejected, lambda.retarget-sqs-mapping-onto-tenant-isolated-function-rejected.

## Evidence
Cause 1: AssertionError: expected a refusal, got StatusCode 200 FunctionError None.
Cause 2: AssertionError: expected the page request to be refused, but it answered HTTPStatusCode 200 {'DurableExecutions': []}.
Cause 3: AssertionError: expected the listing to be refused, but it answered HTTPStatusCode 200 {'DurableExecutions': []}.
Cause 4: AssertionError: execution 'pinned-run' ended 'FAILED': {'ErrorMessage': "'LambdaContext' object has no attribute 'lambda_context'", 'ErrorType': 'AttributeError'}.
Causes 5 and 6: AssertionError: the request was accepted where a refusal was expected: HTTPStatusCode 202, {'RequestedProvisionedConcurrentExecutions': 1, 'AllocatedProvisionedConcurrentExecutions': 0, 'AvailableProvisionedConcurrentExecutions': 0, 'Status': 'IN_PROGRESS', ...}.
Cause 7: AssertionError: a mapping onto the PER_TENANT function was created in state 'Disabled'; AssertionError: retarget onto the PER_TENANT function accepted: 'Disabled'.

## Steps to Reproduce
Cause 1: publish a durable, async-only version and Invoke it with InvocationType=RequestResponse.
Cause 2: list durable executions with ReverseOrder=false, take NextMarker, re-request with ReverseOrder=true and the same Marker.
Cause 3: call ListDurableExecutionsByFunction with StartedBefore <= StartedAfter.
Cause 4: start a durable execution on a pinned version with a Python handler that reads context.lambda_context.
Causes 5/6: PutProvisionedConcurrencyConfig on an alias, then on the version it points at (and vice versa); and on an alias carrying a RoutingConfig.
Cause 7: CreateEventSourceMapping from an SQS queue onto a function with TenancyConfig PER_TENANT, and UpdateEventSourceMapping moving an existing mapping onto it.
