Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda.checkpoint-durable-execution-chained-invoke-tenant-id-pattern-rejected
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda.checkpoint-durable-execution-chained-invoke-tenant-id-pattern-rejected|run#19|AssertionError|assert done["Status"] == "SUCCEEDED", (
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: fe5a500cc3855836513f38ce4327f027b84593e9

# REOPENS lambda durable and tenancy function guards: a durable chained invoke carrying a valid TenantId is refused, and the CHAINED_INVOKE TenantId pattern is not validated

> _Note: this issue was identified against the code base at commit `fe5a500cc3855836513f38ce4327f027b84593e9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CheckpointDurableExecution

## Description
REOPENS 20261218T104925Z-lambda-durable-and-tenancy-function-guards-are-not.md: its fix left the call refused.

That issue added the tenancy guard to Invoke; the guard now also fires on the durable-execution chained-invoke path, which carries no TenantId, so a chained invoke AWS accepts is refused and the whole execution fails.

Cause 1 of 2: a durable chained invoke that supplies a valid TenantId is refused as if none were supplied.
AWS: Smithy: OperationUpdate.ChainedInvokeOptions carries the chained invocation's options, and CheckpointDurableExecution's modelled client errors are InvalidParameterValueException (400), TooManyRequestsException (429) and the KMS family. Recorded behavior: a durable handler that calls context.invoke(<target>, {}, config=InvokeConfig(tenant_id=<id>)) against a target function created with TenancyConfig.TenantIsolationMode=PER_TENANT runs that chained invocation successfully — the target's handler observes context.tenant_id equal to the supplied tenant id, exactly one ChainedInvokeStarted event is recorded, and the parent execution ends SUCCEEDED.
Emulator: the parent execution ends FAILED with Error {"ErrorType": "CallableRuntimeError", "ErrorMessage": "The invoked function is enabled with tenancy configuration. Add a valid tenant ID in your request and try again."} — the tenant id configured on the chained invoke never reaches the target Invoke, so the PER_TENANT guard refuses a call that was in fact tenanted.
Why: a client cannot chain-invoke any per-tenant function from a durable workflow at all; the documented InvokeConfig(tenant_id=...) is inert and the refusal blames the caller for omitting something it did supply.
Fix: the durable-execution runtime's CHAINED_INVOKE leg — ChainedInvokeOptions.TenantId must be propagated onto the Invoke it issues, so the tenancy guard sees the tenant the workflow named.

Cause 2 of 2: ChainedInvokeOptions.TenantId is not pattern-validated at checkpoint time.
AWS: recorded behavior only. CheckpointDurableExecution with Updates=[{Id, Type: 'CHAINED_INVOKE', Action: 'START', ChainedInvokeOptions: {FunctionName, TenantId: '<value with a character outside the tenant-id character class>'}}] is refused 400 ValidationException with "1 validation error detected: Value '<value>' at 'updates.1.member.chainedInvokeOptions.tenantId' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9\\._:\\/=+\\-@ ]+" — fixed text around the two variable parts (the rejected value and the 1-based index in the member path), and the trailing pattern is fixed text. The refused update leaves no history event for that operation id.
Emulator: unverified by this replay — the check never reached this assertion because Cause 1 failed the execution first. It is named here because it is the same request and the same handler, and the fixer must close both before the check passes.
Why: an out-of-pattern tenant id would otherwise be accepted into the execution state and only fail later, on the chained Invoke.
Fix: the CheckpointDurableExecution handler's validation of ChainedInvokeOptions.TenantId.

Traces: lambda.checkpoint-durable-execution-chained-invoke-tenant-id-pattern-rejected.

## Evidence
Expected: the durable execution ends SUCCEEDED with Result {"refusal": {"code": "ValidationException", "message": "1 validation error detected: Value '<bad tenant id>' at 'updates.1.member.chainedInvokeOptions.tenantId' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9\\._:\\/=+\\-@ ]+"}, "chained": {"tenant": "<valid tenant id>"}}, with no history event for the refused operation id and exactly one ChainedInvokeStartedDetails event.

Actual (replay): AssertionError: execution ended 'FAILED' with error {'ErrorMessage': 'The invoked function is enabled with tenancy configuration. Add a valid tenant ID in your request and try again.', 'ErrorType': 'CallableRuntimeError'} — asserted at the Status check, before the refusal text and the chained result could be read.

## Steps to Reproduce
1. Create a target function with Runtime python3.13 and TenancyConfig={'TenantIsolationMode': 'PER_TENANT'} whose handler returns {'tenant': context.tenant_id}.
2. Create a durable function (DurableConfig={'ExecutionTimeout': 120, 'RetentionPeriodInDays': 1}) whose handler first calls CheckpointDurableExecution with Updates=[{'Id': 'probe-op', 'Type': 'CHAINED_INVOKE', 'Action': 'START', 'ChainedInvokeOptions': {'FunctionName': <target>, 'TenantId': 'tenant#blue'}}] (an out-of-pattern tenant id) and records the refusal, then calls context.invoke(<target>, {}, config=InvokeConfig(tenant_id='tenant.blue')).
3. Invoke the durable function with InvocationType Event and a DurableExecutionName; poll GetDurableExecution until terminal.
4. Expect Status SUCCEEDED, the recorded refusal to be the ValidationException above, the chained result to be {'tenant': 'tenant.blue'}, no history event for 'probe-op', and exactly one ChainedInvokeStarted event.
