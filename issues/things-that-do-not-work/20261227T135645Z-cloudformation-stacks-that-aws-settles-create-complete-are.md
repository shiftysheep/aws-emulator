Issue-Source: trace-sweep-divergence
Issue-Trace: cloudformation-cfns3cnt-reference-list-then-classify-variants
Issue-Step: setup#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudformation-cfns3cnt-reference-list-then-classify-variants cloudformation-cfns3cnt-template-summary-and-describe-route cloudformation-change-set-create-and-execute cloudformation-stack-lifecycle-basic-crud cloudformation-refarch-s3ev-stack-lookup-from-bucket cloudformation-cfns3cnt-create-failed-stack-keeps-live-bucket
Issue-Shape-Id: com.amazonaws.cloudformation#CloudFormation
Issue-Key: cloudformation|DescribeStacks|2xx->2xx|$.DescribeStacksResponse.DescribeStacksResult.Stacks.member.LastOperations.member
Issue-Key: cloudformation|ListStackResources|2xx->2xx|$.ListStackResourcesResponse.ListStackResourcesResult.StackResourceSummaries.member[LogicalResourceId="Reg"].ResourceStatus
Issue-Key: cloudformation|ListStackResources|2xx->2xx|$.ListStackResourcesResponse.ListStackResourcesResult.StackResourceSummaries.member[LogicalResourceId="Tab"].ResourceStatus
Issue-Key: cloudformation|ListStackResources|2xx->2xx|$.ListStackResourcesResponse.ListStackResourcesResult.StackResourceSummaries.member[LogicalResourceId="Vec"].ResourceStatus
Issue-Key: cloudformation|DescribeStackResources|2xx->2xx|$.DescribeStackResourcesResponse.DescribeStackResourcesResult.StackResources.member[*].ResourceStatus
Issue-Key: cloudformation|DescribeStackResource|2xx->2xx|$.DescribeStackResourceResponse.DescribeStackResourceResult.StackResourceDetail.ResourceStatus
Issue-Key: cloudformation|ListStackResources|2xx->2xx|$.ListStackResourcesResponse.ListStackResourcesResult.StackResourceSummaries.member[*].ResourceStatus
Issue-Key: cloudformation|DescribeStacks|2xx->2xx|$.DescribeStacksResponse.DescribeStacksResult.Stacks.member.StackStatusReason
Issue-Key: cloudformation|ListStackResources|2xx->2xx|$.ListStackResourcesResponse.ListStackResourcesResult.StackResourceSummaries.member[LogicalResourceId="Vec"]
Issue-Key: cloudformation|ListStackResources|2xx->2xx|$.ListStackResourcesResponse.ListStackResourcesResult.StackResourceSummaries.member[LogicalResourceId="Tab"]
Issue-Related: 20261029T171940Z-cloudformation-change-set-previews-operation-events-and-the.md
Issue-Related: 20261209T114523Z-cloudformation-timestamps-are-serialized-with-microsecond-precision-instead-of.md
Issue-Related: 20261209T145314Z-cloudformation-describestacks-never-reports-delete-complete-after-a.md
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation
Issue-Commit: e3d9ba165e983690bbb5ad1dea3690973f5802a9

# cloudformation: stacks that AWS settles CREATE_COMPLETE are rolled back, so resources read DELETE_COMPLETE

> _Note: this issue was identified against the code base at commit `e3d9ba165e983690bbb5ad1dea3690973f5802a9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeStacks

## Description
10 causes. Stacks that AWS settles at CREATE_COMPLETE instead enter ROLLBACK_IN_PROGRESS / ROLLBACK_COMPLETE in the emulator, which then propagates through every stack-scoped read: resource statuses come back DELETE_COMPLETE instead of CREATE_COMPLETE, LastOperations grows a spurious ROLLBACK entry, the event stream is a rollback stream, and the resource that is reported as the create failure is the wrong one. Several open issues describe the same rollback symptom for other service groups (e.g. 20261227T075453Z-cloudformation-s3-s3tables-s3vectors-every-stack-declaring-an.md, 20261227T121157Z-cloudformation-s3-every-s3-call-the-emulator-makes.md) but none carries these replay keys, so each cause below is filed here.

Cause 1 of 10: DescribeStacks reports ROLLBACK_IN_PROGRESS for a stack AWS settles CREATE_COMPLETE, and LastOperations carries an extra ROLLBACK entry.
AWS: Smithy: DescribeStacks returns Stacks.member.StackStatus (StackStatus enum) and LastOperations.member {OperationId, OperationType}. Recorded behavior: for a template whose resources all create successfully AWS reports StackStatus CREATE_COMPLETE and exactly ONE LastOperations member with OperationType CREATE_STACK.
Emulator: StackStatus 'ROLLBACK_IN_PROGRESS' and LastOperations.member is a two-element list [{OperationType ROLLBACK}, {OperationType CREATE_STACK}] — i.e. an unrequested rollback operation was recorded alongside the create. A poll waiting for CREATE_COMPLETE hits ROLLBACK_IN_PROGRESS, which is in its fail_on set, and aborts after one attempt.
Why: every client that waits for stack-create completion (CLI `wait stack-create-complete`, CDK, Terraform) treats this as a failed deployment and tears down.
Fix: the stack-create state machine — a resource create that the emulator itself cannot perform must not be converted into a stack rollback, and the rollback operation must not be appended to LastOperations for a successful create.
Traces: cloudformation-cfns3cnt-reference-list-then-classify-variants#setup#3; also cloudformation-cfns3cnt-reference-list-then-classify-variants#task#8, cloudformation-cfns3cnt-template-summary-and-describe-route#setup#2, cloudformation-change-set-create-and-execute#task#6, cloudformation-stack-lifecycle-basic-crud#task#3.

Cause 2 of 10: after an UpdateStack, DescribeStacks reports ROLLBACK_COMPLETE with the pre-update parameter values and a DeletionTime.
AWS: AWS reports StackStatus UPDATE_COMPLETE, Parameters.member carrying the UPDATED ParameterValue, a LastUpdatedTime later than CreationTime, and exactly one LastOperations member with OperationType UPDATE_STACK. A stack that was not deleted carries no DeletionTime.
Emulator: StackStatus 'ROLLBACK_COMPLETE', Parameters.member.ParameterValue still the pre-update value, LastOperations [{ROLLBACK},{CREATE_STACK}] with no UPDATE_STACK at all, and a DeletionTime set on a live stack. The poll for UPDATE_COMPLETE is capped at 180s.
Why: stack updates appear to fail and silently discard the new parameter values, and the spurious DeletionTime makes a live stack look deleted.
Fix: the UpdateStack path of the stack state machine; DeletionTime must only be set when the stack is actually deleted.
Traces: cloudformation-stack-lifecycle-basic-crud#task#13.

Cause 3 of 10: ListStackResources reports DELETE_COMPLETE for resources AWS reports CREATE_COMPLETE.
AWS: Smithy: ListStackResources returns StackResourceSummaries, each with LogicalResourceId, ResourceType, PhysicalResourceId, ResourceStatus and DriftInformation. For a created stack every summary carries ResourceStatus CREATE_COMPLETE.
Emulator: ResourceStatus 'DELETE_COMPLETE' for each of the stack's logical resources.
Why: a client inspecting a stack it believes is healthy sees all of its resources as deleted, so dependent provisioning never runs.
Fix: the stack-resource state store — the rollback must not be entered (Cause 1), and resource records must keep their CREATE_COMPLETE status.
Traces: cloudformation-cfns3cnt-reference-list-then-classify-variants#task#9.

Cause 4 of 10: DescribeStackResources reports DELETE_COMPLETE for resources AWS reports CREATE_COMPLETE.
AWS: each StackResources member carries ResourceStatus CREATE_COMPLETE for a created stack.
Emulator: ResourceStatus 'DELETE_COMPLETE' on every member.
Why: as Cause 3, on the Describe surface.
Fix: as Cause 3.
Traces: cloudformation-refarch-s3ev-stack-lookup-from-bucket#task#4.

Cause 5 of 10: DescribeStackResource reports DELETE_COMPLETE for a single resource AWS reports CREATE_COMPLETE.
AWS: StackResourceDetail.ResourceStatus is CREATE_COMPLETE.
Emulator: 'DELETE_COMPLETE'.
Why: as Cause 3, on the single-resource surface.
Fix: as Cause 3.
Traces: cloudformation-refarch-s3ev-stack-lookup-from-bucket#task#5.

Cause 6 of 10: ListStackResources reports DELETE_COMPLETE on the same estate reached from the bucket-side lookup.
AWS: ResourceStatus CREATE_COMPLETE for each summary.
Emulator: 'DELETE_COMPLETE'.
Why: as Cause 3.
Fix: as Cause 3.
Traces: cloudformation-refarch-s3ev-stack-lookup-from-bucket#task#8.

Cause 7 of 10: StackStatusReason names the wrong failed resource.
AWS: when exactly one resource genuinely fails, AWS words the reason 'The following resource(s) failed to create: [<LogicalResourceId>].' — fixed text 'The following resource(s) failed to create: [' ... '].', variable part the logical id(s) of the resource(s) that actually failed. In this scenario the resource that cannot be created is the vector bucket, so the reason names that logical id.
Emulator: the reason names the plain S3 bucket's logical id instead — the emulator fails a resource AWS creates successfully and does not fail the one AWS reports.
Why: an operator reading the reason is sent to debug a resource that is fine, and the genuinely failing one is hidden.
Fix: the stack-create state machine's failure bookkeeping — StackStatusReason must list the logical ids whose handlers actually failed.
Traces: cloudformation-cfns3cnt-create-failed-stack-keeps-live-bucket#task#4.

Cause 8 of 10: on a partially failed create, ListStackResources omits the failed resource entirely and returns no ResourceStatus for the successful one.
AWS: AWS returns a summary for EVERY logical resource in the template — the one that succeeded with ResourceStatus CREATE_COMPLETE, and the one that failed with ResourceStatus CREATE_FAILED plus a ResourceStatusReason and DriftInformation.StackResourceDriftStatus NOT_CHECKED.
Emulator: the failed resource's summary is absent altogether and the successful resource's ResourceStatus is null.
Why: a client cannot discover which resource failed, so failure triage on a partially created stack is impossible.
Fix: the stack-resource state store must create a summary row for every logical resource, including ones whose create failed.
Traces: cloudformation-cfns3cnt-create-failed-stack-keeps-live-bucket#task#5.

Cause 9 of 10: the same omission for the table-bucket variant of that template.
AWS: as Cause 8 — a CREATE_COMPLETE summary for the succeeding resource and a CREATE_FAILED summary with a ResourceStatusReason for the failing one.
Emulator: the failed resource's summary is absent and the successful resource's ResourceStatus is null.
Why: as Cause 8.
Fix: as Cause 8.
Traces: cloudformation-cfns3cnt-create-failed-stack-keeps-live-bucket#task#6.

Cause 10 of 10: DescribeEvents returns a rollback event stream instead of the create stream, with the wrong OperationStatus, EventType and per-resource rows.
AWS: for a completed create AWS reports the leading operation event with OperationStatus SUCCEEDED, EventType STACK_EVENT, OperationType CREATE_STACK and an EndTime, followed by resource rows whose ResourceStatus is CREATE_COMPLETE, in the documented order (the stack's own AWS::CloudFormation::Stack row ahead of the resource rows it contains, each row's LogicalResourceId/PhysicalResourceId/ResourceType matching the resource it describes).
Emulator: the leading event is OperationStatus IN_PROGRESS, EventType PROGRESS, OperationType ROLLBACK with no EndTime; resource rows carry ResourceStatus DELETE_COMPLETE and CREATE_IN_PROGRESS, LogicalResourceId/PhysicalResourceId/ResourceType are swapped between the stack row and the bucket row, and ResourceProperties is absent where AWS sends '{}'.
Why: event-driven deployment tooling that tails DescribeEvents sees a never-ending rollback instead of a completed create.
Fix: the DescribeEvents handler and the event recorder in the stack state machine.
Traces: cloudformation-change-set-create-and-execute#task#8.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator.

Cause 1 — DescribeStacks (5 steps in cluster): StackStatus expected 'CREATE_COMPLETE', got 'ROLLBACK_IN_PROGRESS' (poll: fail_on hit after 1 attempt); LastOperations.member expected a single {OperationId, OperationType 'CREATE_STACK'}, got [{'OperationType': 'ROLLBACK', ...}, {'OperationType': 'CREATE_STACK', ...}].

Cause 2 — DescribeStacks: poll capped at 180s; expected StackStatus 'UPDATE_COMPLETE' with Parameters.member.ParameterValue 'updated' and LastOperations {OperationType 'UPDATE_STACK'}, got StackStatus 'ROLLBACK_COMPLETE', ParameterValue 'initial', LastOperations [{ROLLBACK},{CREATE_STACK}], plus an unexpected DeletionTime.

Cause 3 — ListStackResources: ResourceStatus for logical ids Reg, Tab, Vec expected 'CREATE_COMPLETE', got 'DELETE_COMPLETE'.

Cause 4 — DescribeStackResources: members [0] and [1] ResourceStatus expected 'CREATE_COMPLETE', got 'DELETE_COMPLETE'.

Cause 5 — DescribeStackResource: StackResourceDetail.ResourceStatus expected 'CREATE_COMPLETE', got 'DELETE_COMPLETE'.

Cause 6 — ListStackResources: members [0] and [1] ResourceStatus expected 'CREATE_COMPLETE', got 'DELETE_COMPLETE'.

Cause 7 — DescribeStacks: StackStatusReason expected 'The following resource(s) failed to create: [Vec].', got 'The following resource(s) failed to create: [Reg].'

Cause 8 — ListStackResources: summary for LogicalResourceId 'Reg' ResourceStatus expected 'CREATE_COMPLETE', got None; summary for LogicalResourceId 'Vec' missing entirely (expected ResourceStatus 'CREATE_FAILED', ResourceStatusReason set, ResourceType 'AWS::S3Vectors::VectorBucket', DriftInformation.StackResourceDriftStatus 'NOT_CHECKED').

Cause 9 — ListStackResources: same, with LogicalResourceId 'Tab' / ResourceType 'AWS::S3Tables::TableBucket' missing.

Cause 10 — DescribeEvents: OperationEvents.member[0].OperationStatus expected 'SUCCEEDED' got 'IN_PROGRESS'; .EventType expected 'STACK_EVENT' got 'PROGRESS'; .OperationType expected 'CREATE_STACK' got 'ROLLBACK'; .EndTime missing; member[1]/[2] LogicalResourceId, PhysicalResourceId, ResourceType swapped between the stack row and the bucket row; member[1].ResourceStatus expected 'CREATE_COMPLETE' got 'DELETE_COMPLETE'; member[2].ResourceStatus expected 'CREATE_COMPLETE' got 'CREATE_IN_PROGRESS'; member[2].ResourceProperties expected '{}' got None.

## Steps to Reproduce
1. CreateStack with a template whose resources the emulator can all provision (e.g. an S3 bucket plus a table/vector bucket, or a bucket plus an SNS topic).
2. Poll DescribeStacks — observe StackStatus ROLLBACK_IN_PROGRESS / ROLLBACK_COMPLETE instead of CREATE_COMPLETE, and a LastOperations list containing an unrequested ROLLBACK entry.
3. Call ListStackResources / DescribeStackResources / DescribeStackResource — observe every ResourceStatus is DELETE_COMPLETE.
4. UpdateStack with a changed parameter and poll DescribeStacks — observe ROLLBACK_COMPLETE, the old ParameterValue, no UPDATE_STACK operation, and a DeletionTime on a live stack.
5. On a template with one genuinely unprovisionable resource, read StackStatusReason and ListStackResources — observe the wrong logical id in the reason and the failed resource's summary missing.
6. Call DescribeEvents after a change-set execute — observe a ROLLBACK/IN_PROGRESS event stream with swapped resource identifiers.
7. Replay fixture cloudformation-cfns3cnt-reference-list-then-classify-variants step setup#3 plus the fixture#step bindings in trace_ids.
