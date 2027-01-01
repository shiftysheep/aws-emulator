Issue-Source: trace-sweep-divergence
Issue-Trace: cfn-stackset-execution-role-name-past-model-length-accepted
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cfn-stackset-execution-role-name-past-model-length-accepted create-stack-set-output-bucket-arn-or-path-rejected create-stack-set-output-bucket-name-rules-rejected self-managed-stack-set-execution-role-template-rejected stack-set-output-bucket-arn-outranks-self-managed-role-template stack-set-request-without-idempotency-token-rejected
Issue-Shape-Id: com.amazonaws.cloudformation#CloudFormation
Issue-Key: cloudformation|DescribeStackSet|2xx->4xx|$.DescribeStackSetResponse
Issue-Key: cloudformation|DescribeStackSet|2xx->4xx|status
Issue-Key: cloudformation|DescribeStackSet|4xx->2xx|$.ErrorResponse
Issue-Key: cloudformation|DescribeStackSet|4xx->2xx|status
Issue-Key: cloudformation|DeleteStackSet|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation
Issue-Commit: 055ef7dc9f10cd807f061ff9f38794883cd3e9af

# cloudformation: StackSet lifecycle state diverges — DescribeStackSet existence and DeleteStackSet refusal

> _Note: this issue was identified against the code base at commit `055ef7dc9f10cd807f061ff9f38794883cd3e9af`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeStackSet

## Description
Three net-new root causes in the CloudFormation StackSet lifecycle, all on the read/teardown side of the stack-set state: DescribeStackSet reports a stack set AWS holds as missing, reports a stack set AWS never created as present, and DeleteStackSet refuses a deletion AWS performs. A fixer must close all three before submitting.

Related but NOT covering these: the open issue 20261229T190933Z-cloudformation-3-causes-stackset-create-update-validation-of.md covers the CreateStackSet/UpdateStackSet *request validation* for StackSetOutputBucket, ExecutionRoleName length and the execution-role-template combination, and names only the CreateStackSet/UpdateStackSet follow-on clusters in its pointer. The three clusters below are separate clusters that issue does not carry a replay key for, so they are filed here. 20261211T220131Z-cloudformation-stackset-constraint-violation-messages-truncate-the-offending.md is likewise adjacent only (message truncation).

Cause 1 of 3: DescribeStackSet answers 404 for a stack set that AWS holds, when it was created with an ExecutionRoleName longer than the modelled maximum.
AWS: Smithy DescribeStackSet takes the required StackSetName and models exactly one error, StackSetNotFoundException (httpError 404, awsQueryError code StackSetNotFoundException) — so 404 is reserved for a stack set that does not exist. Recorded behavior only for the acceptance itself: CreateStackSet.ExecutionRoleName is modelled @length 1..64, but the recording shows AWS ACCEPTS a longer name (create answers 200 with a StackSetId) and DescribeStackSet then answers 200 with StackSet read back, carrying the long ExecutionRoleName verbatim, the StackSetId, a StackSetARN of the form arn:aws:cloudformation:<region>:<account>:stackset/<stackSetId>, Status ACTIVE, PermissionModel SELF_MANAGED, ManagedExecution.Active false, the TemplateBody as submitted, and a StackSetDriftDetectionDetails block with DriftStatus NOT_CHECKED and all instance counts zero.
Emulator: answers HTTP 404 with no DescribeStackSetResponse body at all ("status: expected 200, got 404", "$.DescribeStackSetResponse: missing"), because its CreateStackSet rejected the long ExecutionRoleName and nothing was written to state.
Why: a client whose execution role has a name longer than 64 characters — which real CloudFormation accepts — can never read its stack set back; every describe reports it missing, so polling, drift reads and teardown all break.
Fix: the CreateStackSet handler's ExecutionRoleName validation must not hard-fail on the modelled 64-character maximum, and the resulting stack set must be persisted so the DescribeStackSet handler's state lookup finds it and serializes the long name verbatim.
Traces: cfn-stackset-execution-role-name-past-model-length-accepted#task#2 (representative) and #task#5.

Cause 2 of 3: DescribeStackSet answers 200 for a stack set whose creation AWS refused, so a create that must not have landed is visible in state.
AWS: the preceding CreateStackSet carrying an invalid StackSetOutputBucket (an ARN or a path, or a value breaking the S3 bucket-name rules) or an unsupported self-managed execution-role-template combination is refused 400 ValidationError BEFORE any state write, so the stack-set name stays unused; DescribeStackSet on that name then answers 404 StackSetNotFoundException with Error.Type 'Sender', Error.Code 'StackSetNotFoundException' and a message whose fixed text is "StackSet " + <the StackSetName from the request> + " not found" — the only variable part is the stack-set name echoed from the request.
Emulator: answers HTTP 200 with a populated StackSet and no ErrorResponse at all ("status: expected 404, got 200", "$.ErrorResponse: missing"), because the refused create was committed to state anyway.
Why: a client that uses DescribeStackSet as its existence probe after a failed create sees a stack set that AWS does not have; it then skips the retry, or deletes/operates on a half-configured resource whose output location is unusable.
Fix: the CreateStackSet handler must run its StackSetOutputBucket and execution-role-template validation ahead of the state write (no partial commit on a refused request), and the DescribeStackSet handler must then raise StackSetNotFoundException with the message template above.
Traces: create-stack-set-output-bucket-arn-or-path-rejected#task#4 (representative); the cluster also covers create-stack-set-output-bucket-name-rules-rejected#task#5, self-managed-stack-set-execution-role-template-rejected#task#2, stack-set-output-bucket-arn-outranks-self-managed-role-template#task#3 and stack-set-request-without-idempotency-token-rejected#task#2.

Cause 3 of 3: DeleteStackSet answers 409 where AWS deletes the stack set and answers 200.
AWS: Smithy DeleteStackSet takes the required StackSetName plus CallAs, has an empty output, and models only two errors — OperationInProgressException and StackSetNotEmptyException, both httpError 409. 409 is therefore reserved for a stack set with an operation still running or with stack instances remaining. Recorded behavior: for a stack set with no stack instances and no in-flight operation the delete succeeds with HTTP 200 and an empty DeleteStackSetResult.
Emulator: answers HTTP 409 ("status: expected 200, got 409"), refusing the teardown delete.
Hypothesis: the emulator leaves a stack-set operation lock engaged after the preceding UpdateStackSet in each of these fixtures (the same lock that makes UpdateStackSet answer OperationInProgressException elsewhere), so the delete is classified as an in-progress conflict; the recording shows no concurrent operation.
Why: a client can never tear a stack set down after a completed update — the delete returns a retryable conflict forever, leaking the stack set and, with Cause 2, leaking names that then collide on the next create.
Fix: the DeleteStackSet handler and the stack-set operation state it consults — an operation must be cleared when it completes, and the 409 classes must be limited to a genuinely in-flight operation (OperationInProgressException) or remaining stack instances (StackSetNotEmptyException).
Traces: create-stack-set-output-bucket-arn-or-path-rejected#teardown#9 (representative), self-managed-stack-set-execution-role-template-rejected#teardown#8, stack-set-request-without-idempotency-token-rejected#teardown#7.

## Evidence
Cause 1 — DescribeStackSet after CreateStackSet with a long ExecutionRoleName: expected HTTP 200 with DescribeStackSetResult.StackSet (ExecutionRoleName read back verbatim, Status ACTIVE, PermissionModel SELF_MANAGED, ManagedExecution.Active false, StackSetDriftDetectionDetails.DriftStatus NOT_CHECKED with zero counts, StackSetARN arn:aws:cloudformation:<region>:<account>:stackset/<stackSetId>); got HTTP 404 with $.DescribeStackSetResponse missing. 2 steps (task#2, task#5).

Cause 2 — DescribeStackSet after a CreateStackSet that AWS refused 400 ValidationError: expected HTTP 404 with $.ErrorResponse.Error.Type 'Sender', Error.Code 'StackSetNotFoundException', Error.Message "StackSet <stackSetName> not found"; got HTTP 200 with a populated DescribeStackSetResponse and no ErrorResponse. 5 steps across 5 fixtures.

Cause 3 — DeleteStackSet on an empty stack set with no in-flight operation: expected HTTP 200 (empty DeleteStackSetResult); got HTTP 409. 3 steps across 3 fixtures. Smithy DeleteStackSet errors: OperationInProgressException (409), StackSetNotEmptyException (409) — neither applies to the recorded state.

## Steps to Reproduce
Replay the simparity-wire-aws-v1 wire corpus against the emulator and re-run the listed fixture steps.
1) Cause 1: CreateStackSet with an ExecutionRoleName longer than 64 characters, then DescribeStackSet on that stack-set name (cfn-stackset-execution-role-name-past-model-length-accepted#task#2, then #task#5) and compare the status and the StackSet body.
2) Cause 2: CreateStackSet with StackSetOutputBucket set to an S3 ARN or an s3:// path (or a value breaking the bucket-name rules, or the unsupported self-managed execution-role-template combination), then DescribeStackSet on that stack-set name (create-stack-set-output-bucket-arn-or-path-rejected#task#4) and compare the status, Error.Code and Error.Message.
3) Cause 3: after a completed UpdateStackSet on a stack set with no stack instances, call DeleteStackSet on it (create-stack-set-output-bucket-arn-or-path-rejected#teardown#9) and compare the status.
