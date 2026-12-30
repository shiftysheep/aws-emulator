Issue-Source: trace-sweep-divergence
Issue-Trace: create-stack-set-output-bucket-arn-or-path-rejected
Issue-Step: task#8
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: create-stack-set-output-bucket-arn-or-path-rejected create-stack-set-output-bucket-name-rules-rejected self-managed-stack-set-execution-role-template-rejected stack-set-output-bucket-arn-outranks-self-managed-role-template stack-set-request-without-idempotency-token-rejected
Issue-Shape-Id: com.amazonaws.cloudformation#CloudFormation
Issue-Key: cloudformation|DescribeStackSet|2xx->2xx|$.DescribeStackSetResponse.DescribeStackSetResult.StackSet.StackSetARN
Issue-Key: cloudformation|DescribeStackSet|2xx->2xx|$.DescribeStackSetResponse.DescribeStackSetResult.StackSet.StackSetId
Issue-Key: cloudformation|DescribeStackSet|2xx->2xx|$.DescribeStackSetResponse.DescribeStackSetResult.StackSet.StackSetOutputBucketPath
Issue-Key: cloudformation|DescribeStackSet|2xx->2xx|$.DescribeStackSetResponse.DescribeStackSetResult.StackSet.Capabilities
Issue-Key: cloudformation|DescribeStackSet|2xx->2xx|$.DescribeStackSetResponse.DescribeStackSetResult.StackSet.ExecutionRoleName
Issue-Key: cloudformation|DescribeStackSet|2xx->2xx|$.DescribeStackSetResponse.DescribeStackSetResult.StackSet.Description
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation
Issue-Commit: e44cf815bbfe87374e9078f60f42665f8d71ef77

# cloudformation: 3 causes — DescribeStackSet omits StackSetOutputBucketPath and reads back updates AWS refuses

> _Note: this issue was identified against the code base at commit `e44cf815bbfe87374e9078f60f42665f8d71ef77`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeStackSet

## Description
Three distinct net-new root causes in what DescribeStackSet reads back, found by replaying the wire corpus. A fixer must close all three before submitting. Note on the StackSetId/StackSetARN entries in these clusters: the corpus asserts them against a {{stack_set_id}} binding captured from the earlier create, so their mismatch is a per-run id value and is NOT part of this issue.

Cause 1 of 3: DescribeStackSet never reports StackSetOutputBucketPath.
AWS: Smithy StackSet.StackSetOutputBucketPath — "The Amazon S3 bucket path where CloudFormation stores the execution role stack template body. CloudFormation uses this bucket only when you specify a custom execution role template." When a stack set was created with a StackSetOutputBucket and a custom execution-role template, DescribeStackSet returns that member, whose value is composed from state: s3://<StackSetOutputBucket>/aws-cloudformation-stacksets/<stackSetName>.<stackSetId suffix>/output.json — the bucket, the stack-set name and its id are values taken from the request and the stack set, the path segments and the file name are fixed.
Emulator: the member is absent from DescribeStackSetResult.StackSet entirely ("StackSetOutputBucketPath: missing ... got None").
Why: a client cannot discover where CloudFormation stored the execution-role template, so it cannot read or verify that object.
Fix: the DescribeStackSet serializer and the stack-set state that must record the output-bucket path when a custom execution-role template is used.
Traces: create-stack-set-output-bucket-arn-or-path-rejected#task#8 (representative); the same member is also missing in stack-set-output-bucket-arn-outranks-self-managed-role-template#task#5.

Cause 2 of 3: DescribeStackSet reads back a stack-set update that AWS refuses, so ExecutionRoleName and Capabilities hold values the stack set should never have taken.
AWS: an UpdateStackSet refused for an unsupported property combination (execution-role template properties on a SELF_MANAGED stack set) leaves the stack set untouched: DescribeStackSet still reports ExecutionRoleName 'AWSCloudFormationStackSetExecutionRole' (the value from the accepted create) and an empty Capabilities list.
Emulator: DescribeStackSet reports the rejected update's values instead — ExecutionRoleName 'stacksets-exec-custom-<stackSetName>' and Capabilities {'member': 'CAPABILITY_NAMED_IAM'} where AWS reports an empty list.
Why: a client reading the stack set back after a refused update sees the refused values as committed state, so it believes an update that AWS rejected took effect.
Fix: the UpdateStackSet handler must validate before mutating stack-set state (no partial write on a refused update); the DescribeStackSet serializer must render an empty Capabilities as an empty list, not as a populated member.
Traces: self-managed-stack-set-execution-role-template-rejected#task#7; stack-set-output-bucket-arn-outranks-self-managed-role-template#task#5

Cause 3 of 3: an UpdateStackSet sent with no idempotency token is applied instead of refused, and DescribeStackSet shows its Description.
AWS: Smithy UpdateStackSet.OperationId is an @idempotencyToken (@length 1..128, @pattern ^[a-zA-Z0-9][-a-zA-Z0-9]*$). Recorded behavior: the update issued without one does not take effect, so DescribeStackSet reports NO Description for the stack set.
Emulator: DescribeStackSet reports Description 'updated without an operation id' — the value submitted by the update that should not have been applied ("unexpected_present (expected None, got ...)").
Why: a client that relies on the idempotency token to gate a stack-set update observes an un-gated mutation, and a replayed/duplicated request mutates the stack set again.
Fix: the UpdateStackSet handler's operation-id handling and the stack-set state write it guards.
Traces: stack-set-request-without-idempotency-token-rejected#task#6

## Evidence
Cause 1 — DescribeStackSetResult.StackSet.StackSetOutputBucketPath: expected 's3://<bucket>/aws-cloudformation-stacksets/<stackSetName>.<id>/output.json', got None (absent).
Cause 2 — StackSet.ExecutionRoleName: expected 'AWSCloudFormationStackSetExecutionRole', got 'stacksets-exec-custom-<stackSetName>'; StackSet.Capabilities: expected '' (empty), got {'member': 'CAPABILITY_NAMED_IAM'}.
Cause 3 — StackSet.Description: expected None, got 'updated without an operation id'.
All three clusters answer HTTP 200 (status=200->200); the StackSetId/StackSetARN entries in the same clusters are the corpus's per-run {{stack_set_id}} binding and are not claimed here.

## Steps to Reproduce
Replay the simparity-wire-aws-v1 corpus and re-run the listed fixture steps. 1) Create a stack set with a valid StackSetOutputBucket plus a custom execution-role template and call DescribeStackSet — StackSetOutputBucketPath must be present. 2) On a SELF_MANAGED stack set, issue an UpdateStackSet carrying execution-role-template properties (which AWS refuses) and then DescribeStackSet — ExecutionRoleName and Capabilities must be unchanged from the create. 3) Issue an UpdateStackSet with a Description and no OperationId, then DescribeStackSet — no Description must be reported.
