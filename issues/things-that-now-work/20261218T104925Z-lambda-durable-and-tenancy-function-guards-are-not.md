Issue-Source: trace-sweep-divergence
Issue-Trace: lambda-durable-config-added-to-an-existing-function-refused
Issue-Step: task#9
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lambda-durable-config-added-to-an-existing-function-refused lambda-event-invoke-destination-on-durable-function-refused invoke-tenant-id-on-function-without-tenancy-rejected
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda|UpdateFunctionConfiguration|4xx->2xx|$.Type
Issue-Key: lambda|UpdateFunctionConfiguration|4xx->2xx|$.message
Issue-Key: lambda|UpdateFunctionConfiguration|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: lambda|UpdateFunctionConfiguration|4xx->2xx|status
Issue-Key: lambda|GetFunctionConfiguration|2xx->2xx|$.DurableConfig
Issue-Key: lambda|GetFunctionConfiguration|2xx->2xx|$.LastUpdateStatus
Issue-Key: lambda|GetFunctionConfiguration|2xx->2xx|$.LastUpdateStatusReason
Issue-Key: lambda|GetFunctionConfiguration|2xx->2xx|$.LastUpdateStatusReasonCode
Issue-Key: lambda|GetFunctionConfiguration|2xx->2xx|$.RevisionId
Issue-Key: lambda|PutFunctionEventInvokeConfig|4xx->2xx|$.Type
Issue-Key: lambda|PutFunctionEventInvokeConfig|4xx->2xx|$.message
Issue-Key: lambda|PutFunctionEventInvokeConfig|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: lambda|PutFunctionEventInvokeConfig|4xx->2xx|status
Issue-Key: lambda|GetFunctionEventInvokeConfig|4xx->2xx|$.Message
Issue-Key: lambda|GetFunctionEventInvokeConfig|4xx->2xx|$.Type
Issue-Key: lambda|GetFunctionEventInvokeConfig|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: lambda|GetFunctionEventInvokeConfig|4xx->2xx|status
Issue-Key: lambda|Invoke|4xx->4xx|$.Type
Issue-Key: lambda|Invoke|2xx->4xx|$
Issue-Key: lambda|Invoke|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 25208730feb4a9edc212952d5e0098fe67f1a24d

# lambda durable and tenancy function guards are not enforced: UpdateFunctionConfiguration, PutFunctionEventInvokeConfig and Invoke

> _Note: this issue was identified against the code base at commit `25208730feb4a9edc212952d5e0098fe67f1a24d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateFunctionConfiguration

## Description
6 causes: three semantic guards AWS applies to durable/tenancy functions are missing or mis-applied, and two of them leave the emulator serving state AWS would never have stored.

Cause 1 of 6: a durable configuration can be added to a function that was created without one.
AWS: Smithy: UpdateFunctionConfiguration accepts a DurableConfig member and models InvalidParameterValueException (httpError 400). AWS refuses adding DurableConfig to a function originally created with no durable configuration: 400, body {"Type": "User", "message": "You cannot add a durable configuration to a function that was originally created with no durable configuration"}, with x-amzn-errortype set to the error class. The message is entirely fixed text.
Emulator: 200 — the update is applied.
Why: durability is a create-time property on AWS; a caller that converts a plain function to a durable one succeeds on the emulator and then behaves completely differently on AWS, and a test asserting the refusal passes wrongly.
Fix: UpdateFunctionConfiguration's validation — compare the request's DurableConfig against the function's create-time durable configuration before applying.
Traces: lambda-durable-config-added-to-an-existing-function-refused#task#9.

Cause 2 of 6: the follow-on GetFunctionConfiguration serves the durable config that should not exist, and reports a settled function as still updating.
AWS: 200 with NO DurableConfig member (the add was refused) and LastUpdateStatus 'Successful' with no LastUpdateStatusReason / LastUpdateStatusReasonCode.
Emulator: 200 carrying DurableConfig {RetentionPeriodInDays, ExecutionTimeout} as applied by cause 1, and LastUpdateStatus 'InProgress' with LastUpdateStatusReason 'The function is being created.' and LastUpdateStatusReasonCode 'Creating'.
Why: two separate wrong answers — the durable config is readable at all, and a function that has finished updating reports InProgress with a CREATION reason, so a client that waits for LastUpdateStatus=Successful before invoking never proceeds. (The RevisionId difference in this cluster is a per-run value and is not part of the requirement.)
Fix: cause 1 removes the stored DurableConfig; the LastUpdateStatus/Reason pair belongs in the function state's update-lifecycle transition and the GetFunctionConfiguration serializer.
Traces: lambda-durable-config-added-to-an-existing-function-refused#task#10.

Cause 3 of 6: an event-invoke destination configuration is accepted on a durable function.
AWS: PutFunctionEventInvokeConfig against a durable function is refused 400 InvalidParameterValueException, body {"Type": "User", "message": "You cannot add a destination configuration for a durable function."} — fixed text, no variable part.
Emulator: 200 and the configuration is stored.
Why: durable functions do not support async destinations on AWS; a caller that configures one here gets a silent no-op that would be an error in production.
Fix: PutFunctionEventInvokeConfig's handler — refuse when the named function carries a durable configuration.
Traces: lambda-event-invoke-destination-on-durable-function-refused#task#8.

Cause 4 of 6: GetFunctionEventInvokeConfig then serves the config instead of 404.
AWS: 404 ResourceNotFoundException, body {"Type": "User", "Message": "The function <qualified function ARN> doesn't have an EventInvokeConfig"}. Fixed text: "The function " ... " doesn't have an EventInvokeConfig"; the variable part is the qualified function ARN resolved from the request (function ARN plus its qualifier, e.g. :$LATEST).
Emulator: 200 with the event-invoke configuration cause 3 let through.
Why: the read confirms state AWS does not hold, so the divergence propagates to anything that reads back the destination config.
Fix: follows from cause 3; GetFunctionEventInvokeConfig's not-found path must also produce the message above.
Traces: lambda-event-invoke-destination-on-durable-function-refused#task#9.

Cause 5 of 6: the tenancy refusal body carries a Type member AWS does not send.
AWS: Invoke with X-Amz-Tenant-Id against a function with no TenancyConfig is refused 400 with the body {"__type": "InvalidParameterValueException", "message": "The invoked function is not enabled with tenancy configuration. Remove the tenant ID from your request and try again."} and NO 'Type' member.
Emulator: same status, code and message, but it adds "Type": "User" to the body.
Why: a client that enumerates or schema-checks the error body sees a member the API does not define for this error.
Fix: the Invoke error serializer — only emit Type where AWS does for that error class.
Traces: invoke-tenant-id-on-function-without-tenancy-rejected#task#5.

Cause 6 of 6: the tenancy guard is applied to an Invoke AWS accepts.
AWS: 204 with an empty body — the request is accepted and nothing is returned. (Hypothesis: this is the DryRun/validate-only leg of the same scenario, which AWS admits; the recording states only the 204 and empty body.)
Emulator: 400 with {"__type": "InvalidParameterValueException", "message": "The invoked function is not enabled with tenancy configuration. Remove the tenant ID from your request and try again.", "Type": "User"} — it refuses a request AWS accepts.
Why: a legal invocation is impossible; the over-applied guard turns a success into a client error, which is strictly worse than the missing guards above.
Fix: Invoke's handler — scope the tenancy check to the invocation types AWS applies it to.
Traces: invoke-tenant-id-on-function-without-tenancy-rejected#task#7.

## Evidence
Cause 1 — lambda-durable-config-added-to-an-existing-function-refused#task#9: expected 400 with {'Type': 'User', 'message': 'You cannot add a durable configuration to a function that was originally created with no durable configuration'} and x-amzn-errortype present; got 200 with none of them.
Cause 2 — #task#10 (200/200): $.DurableConfig expected absent, got {'RetentionPeriodInDays': 1, 'ExecutionTimeout': 300}; $.LastUpdateStatus expected 'Successful', got 'InProgress'; $.LastUpdateStatusReason expected absent, got 'The function is being created.'; $.LastUpdateStatusReasonCode expected absent, got 'Creating'.
Cause 3 — lambda-event-invoke-destination-on-durable-function-refused#task#8: expected 400 with {'Type': 'User', 'message': 'You cannot add a destination configuration for a durable function.'}; got 200.
Cause 4 — #task#9: expected 404 with {'Type': 'User', 'Message': "The function arn:aws:lambda:us-west-2:000000000000:function:<fn>:$LATEST doesn't have an EventInvokeConfig"}; got 200.
Cause 5 — invoke-tenant-id-on-function-without-tenancy-rejected#task#5 (400/400): $.Type expected absent, got 'User'.
Cause 6 — #task#7: expected 204 with body {}; got 400 with {'__type': 'InvalidParameterValueException', 'message': 'The invoked function is not enabled with tenancy configuration. Remove the tenant ID from your request and try again.', 'Type': 'User'}.

## Steps to Reproduce
1. Replay fixture lambda-durable-config-added-to-an-existing-function-refused: create a function with no DurableConfig, then PUT /2015-03-31/functions/{name}/configuration with a DurableConfig (task#9) — expect 400, observe 200; GET the configuration (task#10) and observe the stored DurableConfig plus LastUpdateStatus 'InProgress'/'Creating'.
2. Replay fixture lambda-event-invoke-destination-on-durable-function-refused: PUT /2015-03-31/functions/{durable-fn}/event-invoke-config with a DestinationConfig (task#8) — expect 400, observe 200; then GET the event-invoke config (task#9) — expect 404, observe 200.
3. Replay fixture invoke-tenant-id-on-function-without-tenancy-rejected: POST /2015-03-31/functions/{fn}/invocations with X-Amz-Tenant-Id on a function with no TenancyConfig (task#5) and inspect the error body for an extra Type member; then the task#7 invocation, which AWS answers 204 and the emulator refuses 400.
