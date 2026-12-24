Issue-Source: trace-sweep-divergence
Issue-Trace: iam-acquire-role-replacement-value-invalid-input
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iam-acquire-role-replacement-value-invalid-input
Issue-Shape-Id: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Key: iam|AcquireRole|4xx->2xx|$.ErrorResponse
Issue-Key: iam|AcquireRole|4xx->2xx|status
Issue-Key: iam|GetRole|4xx->2xx|$.ErrorResponse
Issue-Key: iam|GetRole|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: ee520718c99f4ec680a033190d5b37d0164e2794

# iam AcquireRole accepts an over-supplied template replacement value instead of refusing the render

> _Note: this issue was identified against the code base at commit `ee520718c99f4ec680a033190d5b37d0164e2794`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AcquireRole

## Description
2 causes. AcquireRole does not validate the cardinality of the replacement values handed to a role template, so a request AWS refuses with a render failure instead succeeds and mints a role; the follow-up read of that role name then answers 200 where AWS answers not-found. Both causes are one root cause observed on two operations and are filed together.

Cause 1 of 2 - AcquireRole does not refuse a template parameter that is supplied more than once.
AWS: Smithy AcquireRole takes TemplateArn (arnType, @length 20-2048) and ReplacementValues (map mapStringReplacementValueEntry, @length 0-30), and models InvalidInputException (errorKind client, httpError 400, awsQueryError code `InvalidInput`). A ReplacementValue entry that carries more than one value for a template parameter the template consumes as a single value is a render failure: HTTP 400, Error.Type `Sender`, Error.Code `InvalidInput`, Error.Message `Failed to render template: Parameter <parameterName> expects single value, got <count>`. The fixed text is `Failed to render template: Parameter `, ` expects single value, got `; the variable parts are the template parameter name taken from the request's ReplacementValues key and the number of values supplied for it (the recording happens to show `bucketName` and `2`). No role is created.
Emulator: answers HTTP 200 with a full AcquireRoleResponse and no ErrorResponse element at all - the extra value is silently accepted, the template is rendered anyway and the role is created.
Why: a client that over-supplies a replacement value (for example by repeating a `ReplacementValues.entry.N.value.member.M` key) is told its request succeeded. It then believes a correctly parameterised role exists, when on AWS the call is a hard 400 and nothing is created, so the client skips its own error handling and later operates on a role whose rendered policy body does not match what AWS would have produced.
Fix: the AcquireRole handler's replacement-value validation stage - after the role template resolves and before the render, each ReplacementValues entry must be checked against the arity the template declares for that parameter and an InvalidInput refusal raised when it does not match.
Traces: iam-acquire-role-replacement-value-invalid-input#task#5 (cluster also covers task#7 of the same fixture).

Cause 2 of 2 - GetRole answers 200 for a role name whose AcquireRole was supposed to fail.
AWS: Smithy GetRole takes RoleName (roleNameType, @length 1-64, pattern ^[\w+=,.@-]+$) and models NoSuchEntityException (errorKind client, httpError 404, awsQueryError code `NoSuchEntity`). Because the preceding AcquireRole was refused, the role was never created, so GetRole answers HTTP 404, Error.Type `Sender`, Error.Code `NoSuchEntity`, Error.Message `The role with name <roleName> cannot be found.` - fixed text `The role with name ` / ` cannot be found.` with the requested RoleName from the request as its only variable part.
Emulator: answers HTTP 200 with a GetRoleResponse and no ErrorResponse, because the role the refused AcquireRole should never have created is present in state.
Why: the not-found probe a client uses to confirm that a failed acquire left no residue reports the opposite. State the emulator must not hold is observable, so cleanup and retry logic that keys on NoSuchEntity never runs and a later AcquireRole for the same name can collide.
Fix: the same AcquireRole validation stage - once the render is refused no role may be written to the role store, which is what GetRole reads. No change belongs in the GetRole handler itself.
Traces: iam-acquire-role-replacement-value-invalid-input#task#6 (cluster also covers task#8 of the same fixture).

The open issue 20261211T194948Z-iam-acquirerole-refuses-template-render-failures-and-name-conflicts.md covers the missing-parameter render failure and the NameConflict refusal on this same fixture, and its Trace line names task#5 and task#7 as part of its cluster, but the replay reports these two clusters as unowned by it: neither of these two causes carries its replay key and neither is a 404-for-4xx substitution, they are a 400/404-for-200 acceptance. They must be re-replayed against the steps named above.

## Evidence
Replay output (verdict mismatch, service iam, trace set simparity-wire-aws-v1):
- iam-acquire-role-replacement-value-invalid-input#task#5, operation AcquireRole: status expected 400, got 200. $.ErrorResponse: missing (expected {'Error': {'Type': 'Sender', 'Code': 'InvalidInput', 'Message': 'Failed to render template: Parameter bucketName expects single value, got 2'}, 'RequestId': '<shaped-not-asserted>'}, got None). affected_count 2 (task#5, task#7). owned_by: none. stub_path: none.
- iam-acquire-role-replacement-value-invalid-input#task#6, operation GetRole: status expected 404, got 200. $.ErrorResponse: missing (expected {'Error': {'Type': 'Sender', 'Code': 'NoSuchEntity', 'Message': 'The role with name <roleName> cannot be found.'}, 'RequestId': '<shaped-not-asserted>'}, got None). affected_count 2 (task#6, task#8). owned_by: none. stub_path: none.
Smithy (services/service-com-amazonaws-iam-awsidentitymanagementv20100508): AcquireRole input TemplateArn arnType @length 20-2048 required, ReplacementValues mapStringReplacementValueEntry @length 0-30; errors include InvalidInputException (client, httpError 400, awsQueryError InvalidInput). GetRole input RoleName roleNameType @length 1-64 pattern ^[\w+=,.@-]+$; errors include NoSuchEntityException (client, httpError 404, awsQueryError NoSuchEntity).

## Steps to Reproduce
1. git_clone(), then replay_wire_corpus().
2. Fixture iam-acquire-role-replacement-value-invalid-input, step task#5: call AcquireRole on a published AWS role template supplying two values for a single-valued template parameter. Observe HTTP 200 with an AcquireRoleResponse instead of HTTP 400 InvalidInput 'Failed to render template: Parameter <parameterName> expects single value, got <count>'. Step task#7 repeats this.
3. Step task#6: call GetRole for the role name that acquire would have rendered. Observe HTTP 200 with a GetRoleResponse instead of HTTP 404 NoSuchEntity 'The role with name <roleName> cannot be found.'. Step task#8 repeats this.
