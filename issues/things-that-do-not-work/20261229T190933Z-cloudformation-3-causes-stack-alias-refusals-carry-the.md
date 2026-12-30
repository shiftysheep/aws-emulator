Issue-Source: trace-sweep-divergence
Issue-Trace: cfn-stack-alias-resolves-and-second-alias-rejected
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cfn-stack-alias-resolves-and-second-alias-rejected cfn-stack-alias-set-resolve-remove
Issue-Shape-Id: com.amazonaws.cloudformation#CloudFormation
Issue-Key: cloudformation|SetAlias|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: cloudformation|SetAlias|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: cloudformation|RemoveAlias|2xx->4xx|$.RemoveAliasResponse
Issue-Key: cloudformation|RemoveAlias|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation
Issue-Commit: e44cf815bbfe87374e9078f60f42665f8d71ef77

# cloudformation: 3 causes — stack-alias refusals carry the wrong message and class, and RemoveAlias fails on a live alias

> _Note: this issue was identified against the code base at commit `e44cf815bbfe87374e9078f60f42665f8d71ef77`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SetAlias

## Description
Three distinct net-new root causes in CloudFormation's stack-alias surface, found by replaying the wire corpus. A fixer must close all three before submitting.

Cause 1 of 3: the per-stack alias limit refusal is worded differently from AWS.
AWS: Smithy SetAlias input {StackName (required), AliasName (required, @length 1..128)}, errors [AlreadyExistsException (400), LimitExceededException (400)]. A second SetAlias on a stack that already has an active alias is refused with the recorded message whose fixed text reads "Only one active alias allowed per stack. Stack <stackName> already has an active alias <aliasName>." — <stackName> is the stack named in the request and <aliasName> is the alias already recorded for it in state; both are values, not constants of this recording.
Emulator: returns the right status (400) and the right Error.Code but the message "Limit for aliases exceeded: no more than 1 alias can be set on a stack", which names neither the stack nor the alias already held.
Why: a client that parses the refusal to discover which alias currently holds the stack (in order to remove it and retry) gets no such value, and a matcher keyed on AWS's text never fires.
Fix: the SetAlias handler's per-stack alias-limit check and the message it renders (it must substitute the stack name and the existing alias from state).
Related open issue: 20261229T151314Z-cloudformation-7-net-new-causes-no-managed-control.md (Cause 2) reports the same wording family from the behavioral suite; it does not carry these replay keys.
Traces: cfn-stack-alias-resolves-and-second-alias-rejected#task#5 (representative); same cluster also covers cfn-stack-alias-set-resolve-remove#task#7 and #task#9.

Cause 2 of 3: SetAlias naming a stack that does not exist is refused with the wrong error class and the wrong message.
AWS: setting an alias whose target stack does not exist is refused 400 with Error.Code 'ValidationError' and the message whose fixed text reads "Stack <stackName> does not exist. An alias can only reference an existing stack." — <stackName> is the StackName from the request.
Emulator: answers 400 with Error.Code 'AlreadyExistsException' and the message "Alias [<aliasName>] already exists" — it reports an alias collision for a request whose real fault is a missing target stack, and brackets the alias name.
Why: a client branching on the error code treats a nonexistent-stack mistake as a name collision and retries with a different alias forever instead of creating the stack; nothing in the response names the missing stack.
Fix: the SetAlias handler's target-stack existence pre-flight — it must run before the alias-uniqueness check and raise ValidationError with the stack name.
Traces: cfn-stack-alias-resolves-and-second-alias-rejected#task#6 (representative); same cluster also covers cfn-stack-alias-resolves-and-second-alias-rejected#task#9 and cfn-stack-alias-set-resolve-remove#task#8.

Cause 3 of 3: RemoveAlias of an alias the emulator itself set is refused instead of succeeding.
AWS: Smithy RemoveAlias input {AliasName (required, @length 1..128)}, models NO errors, output Unit — removing an existing alias answers 200 with an empty RemoveAliasResponse carrying only ResponseMetadata.RequestId.
Emulator: answers HTTP 400 and no RemoveAliasResponse at all ("status: expected 200, got 400", "$.RemoveAliasResponse: missing").
Why: an alias can be set but never removed, so the alias namespace is permanently occupied and any set → resolve → remove → re-set flow dead-ends.
Fix: the RemoveAlias handler and the alias state it looks the name up in (the lookup that is failing to find the alias the SetAlias path recorded).
Traces: cfn-stack-alias-set-resolve-remove#task#15

## Evidence
Cause 1 — expected Error.Message 'Only one active alias allowed per stack. Stack <stackName> already has an active alias <aliasName>.', got 'Limit for aliases exceeded: no more than 1 alias can be set on a stack' (status 400->400, key $.ErrorResponse.Error.Message).
Cause 2 — expected Error.Code 'ValidationError' / Message 'Stack <stackName> does not exist. An alias can only reference an existing stack.', got Error.Code 'AlreadyExistsException' / Message 'Alias [<aliasName>] already exists'.
Cause 3 — expected 200 with {'RemoveAliasResponse': {'ResponseMetadata': {'RequestId': ...}}}, got 400 with no RemoveAliasResponse.

## Steps to Reproduce
Replay the simparity-wire-aws-v1 corpus and re-run the listed fixture steps. 1) Create a stack, SetAlias on it, then SetAlias a second alias on the same stack and read Error.Message. 2) SetAlias whose StackName names a stack that does not exist and read Error.Code/Error.Message. 3) Create a stack, SetAlias, then RemoveAlias that same alias name — expect 200 with an empty RemoveAliasResponse, the emulator answers 400.
