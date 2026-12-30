Issue-Source: trace-sweep-divergence
Issue-Trace: create-stack-set-output-bucket-arn-or-path-rejected
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: create-stack-set-output-bucket-arn-or-path-rejected create-stack-set-output-bucket-name-rules-rejected self-managed-stack-set-execution-role-template-rejected stack-set-output-bucket-arn-outranks-self-managed-role-template stack-set-request-without-idempotency-token-rejected cfn-stackset-execution-role-name-past-model-length-accepted
Issue-Shape-Id: com.amazonaws.cloudformation#CloudFormation
Issue-Key: cloudformation|CreateStackSet|4xx->2xx|$.ErrorResponse
Issue-Key: cloudformation|CreateStackSet|4xx->2xx|status
Issue-Key: cloudformation|UpdateStackSet|4xx->2xx|$.ErrorResponse
Issue-Key: cloudformation|UpdateStackSet|4xx->2xx|status
Issue-Key: cloudformation|CreateStackSet|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: cloudformation|CreateStackSet|4xx->4xx|status
Issue-Key: cloudformation|CreateStackSet|2xx->4xx|$.CreateStackSetResponse
Issue-Key: cloudformation|CreateStackSet|2xx->4xx|status
Issue-Key: cloudformation|UpdateStackSet|2xx->4xx|$.UpdateStackSetResponse
Issue-Key: cloudformation|UpdateStackSet|2xx->4xx|status
Issue-Key: cloudformation|UpdateStackSet|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: cloudformation|UpdateStackSet|4xx->4xx|status
Issue-Related: 20261211T220131Z-cloudformation-stackset-constraint-violation-messages-truncate-the-offending.md
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation
Issue-Commit: e44cf815bbfe87374e9078f60f42665f8d71ef77

# cloudformation: 3 causes — StackSet create/update validation of StackSetOutputBucket, ExecutionRoleName length and execution-role templates diverges

> _Note: this issue was identified against the code base at commit `e44cf815bbfe87374e9078f60f42665f8d71ef77`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStackSet

## Description
Three distinct net-new root causes in CloudFormation's StackSet create/update request validation, found by replaying the wire corpus. A fixer must close all three before submitting.

Cause 1 of 3: CreateStackSet and UpdateStackSet do not validate StackSetOutputBucket, so a value AWS refuses creates/updates a stack set.
AWS: Smithy CreateStackSet.StackSetOutputBucket / UpdateStackSet.StackSetOutputBucket target the StackSetOutputBucket string; a value that is an ARN or carries a path is refused 400 ValidationError (Error.Type 'Sender', Error.Code 'ValidationError') whose message is the fixed text "StackSetOutputBucket must be an S3 bucket name, not an ARN or a path". The same refusal covers the bucket-name rules (an S3 bucket name, not an ARN and not a path). The refusal is raised BEFORE the stack set is created, so the name stays free for the subsequent valid create.
Emulator: answers HTTP 200 and creates (or updates) the stack set ("status: expected 400, got 200", "$.ErrorResponse: missing") for CreateStackSet and for UpdateStackSet alike. Two downstream steps in the same fixtures diverge as a direct consequence of that accepted create: the retry with the same stack-set name is refused 409 NameAlreadyExistsException "StackSet already exists." where AWS refuses 400 ValidationError with the bucket message, and the FOLLOWING valid CreateStackSet (which AWS answers 200 with a StackSetId) is refused 409 because the name is now occupied. Both must re-pass once the validation is restored, so they are listed in trace_ids.
Why: a client that mistypes the output bucket as an s3:// path or an ARN silently gets a stack set whose execution-role template output location is unusable, and every later create under that name collides.
Fix: the StackSetOutputBucket validation in the CreateStackSet/UpdateStackSet handlers, ahead of the name-uniqueness check and ahead of any state write.
Traces: create-stack-set-output-bucket-arn-or-path-rejected#task#2 (CreateStackSet, representative); create-stack-set-output-bucket-arn-or-path-rejected#task#6 (UpdateStackSet); #task#3 and #task#5 (the two consequential clusters); the clusters also cover create-stack-set-output-bucket-name-rules-rejected, self-managed-stack-set-execution-role-template-rejected and stack-set-request-without-idempotency-token-rejected.

Cause 2 of 3: CreateStackSet refuses an ExecutionRoleName that AWS accepts, so the stack set is never created and every later call 404s.
AWS: Smithy CreateStackSet.ExecutionRoleName @length 1..64 @pattern ^[a-zA-Z_0-9+=,.@-]+$ — but the recorded behavior shows AWS ACCEPTS a name past that modelled maximum: the create answers 200 with a StackSetId, and DescribeStackSet reads the long name back verbatim as StackSet.ExecutionRoleName. Recorded behavior only (the model's length bound is not enforced on the wire for this member).
Emulator: answers HTTP 400 with no CreateStackSetResponse ("status: expected 200, got 400"), so the stack set does not exist; the subsequent UpdateStackSet on it then answers 404 instead of 200 with an OperationId (that follow-on cluster is listed in trace_ids and must re-pass with the fix).
Why: a caller using an execution role whose name is longer than 64 characters — which real CloudFormation accepts — cannot create a stack set at all, and every operation on it reports the stack set missing.
Fix: the CreateStackSet handler's ExecutionRoleName validation (it must not hard-fail on the modelled 64-char maximum).
Traces: cfn-stackset-execution-role-name-past-model-length-accepted#task#1; follow-on cfn-stackset-execution-role-name-past-model-length-accepted#task#3.

Cause 3 of 3: UpdateStackSet refuses the self-managed execution-role-template combination with the wrong class and message.
AWS: Smithy UpdateStackSet carries ExecutionRoleTemplateBody, ExecutionRoleTemplateUrl and UseAdminExecutionRole beside PermissionModel; for a SELF_MANAGED stack set those three are not supported, and the request is refused 400 ValidationError whose fixed text reads "ExecutionRoleTemplateBody, ExecutionRoleTemplateUrl, and UseAdminExecutionRole are only supported for service-managed stack sets".
Emulator: answers 409 with Error.Code 'OperationInProgressException' and "Another Operation on StackSet <stackSetArn> is in progress: <operationId>" — a concurrency refusal rather than a validation refusal, and the request is never validated.
Why: a client branching on the code backs off and retries a request that can never succeed, and never learns the property combination is unsupported for its permission model.
Fix: the UpdateStackSet handler must validate the execution-role-template properties against PermissionModel before taking the stack-set operation lock.
Traces: self-managed-stack-set-execution-role-template-rejected#task#5

## Evidence
Cause 1 — CreateStackSet: expected 400 {'Error': {'Type': 'Sender', 'Code': 'ValidationError', 'Message': 'StackSetOutputBucket must be an S3 bucket name, not an ARN or a path'}}, got 200 (5 steps); UpdateStackSet: same expectation, got 200 (3 steps); consequential: expected 400 ValidationError with that message, got 409 'NameAlreadyExistsException' 'StackSet already exists.'; and expected 200 with a StackSetId, got 409.
Cause 2 — CreateStackSet with ExecutionRoleName 'sim2real-stackset-exec-<44 r's>' (past the modelled 64 max): expected 200 with CreateStackSetResult.StackSetId, got 400 with no body; the following UpdateStackSet expected 200 with an OperationId, got 404.
Cause 3 — UpdateStackSet: expected 400 Error.Code 'ValidationError' / Message 'ExecutionRoleTemplateBody, ExecutionRoleTemplateUrl, and UseAdminExecutionRole are only supported for service-managed stack sets', got 409 Error.Code 'OperationInProgressException' / 'Another Operation on StackSet <arn> is in progress: <operationId>'.

## Steps to Reproduce
Replay the simparity-wire-aws-v1 corpus and re-run the listed fixture steps. 1) CreateStackSet with StackSetOutputBucket set to an S3 ARN or an s3:// path (and likewise one breaking the bucket-name rules), then repeat the call, then issue the same request with a valid bucket name, then UpdateStackSet with the ARN/path value. 2) CreateStackSet with an ExecutionRoleName longer than 64 characters, then DescribeStackSet/UpdateStackSet on it. 3) UpdateStackSet on a SELF_MANAGED stack set passing ExecutionRoleTemplateBody/ExecutionRoleTemplateUrl/UseAdminExecutionRole and read Error.Code/Error.Message.
