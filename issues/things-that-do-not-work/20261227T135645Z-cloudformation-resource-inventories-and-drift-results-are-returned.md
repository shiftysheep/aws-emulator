Issue-Source: trace-sweep-divergence
Issue-Trace: cloudformation-stack-drift-detection-workflow
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudformation-stack-drift-detection-workflow cloudformation-stack-resource-inspection cloudformation-cfns3cnt-template-summary-and-describe-route
Issue-Shape-Id: com.amazonaws.cloudformation#CloudFormation
Issue-Key: cloudformation|ListStackResources|2xx->2xx|$.ListStackResourcesResponse.ListStackResourcesResult.StackResourceSummaries
Issue-Key: cloudformation|DescribeStackResources|2xx->2xx|$.DescribeStackResourcesResponse.DescribeStackResourcesResult.StackResources
Issue-Key: cloudformation|DescribeStackResourceDrifts|2xx->2xx|$.DescribeStackResourceDriftsResponse.DescribeStackResourceDriftsResult.StackResourceDrifts
Issue-Key: cloudformation|DetectStackDrift|2xx->4xx|$.DetectStackDriftResponse
Issue-Key: cloudformation|DetectStackDrift|2xx->4xx|status
Issue-Key: cloudformation|DetectStackResourceDrift|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation
Issue-Commit: e3d9ba165e983690bbb5ad1dea3690973f5802a9

# cloudformation: resource inventories and drift results are returned empty and DetectStackDrift is refused

> _Note: this issue was identified against the code base at commit `e3d9ba165e983690bbb5ad1dea3690973f5802a9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListStackResources

## Description
5 causes. The stack resource-inventory and drift-detection surfaces return an empty element where AWS returns a populated list, and the drift operations either refuse outright or refuse with the wrong message. No open issue carries these replay keys.

Cause 1 of 5: ListStackResources returns an empty StackResourceSummaries element instead of one summary per resource.
AWS: Smithy: ListStackResources output StackResourceSummaries is a list; each member carries LogicalResourceId, ResourceType, PhysicalResourceId, ResourceStatus, LastUpdatedTimestamp and DriftInformation.StackResourceDriftStatus. For a stack with an AWS::S3::Bucket and an AWS::SNS::Topic, AWS returns two members, each CREATE_COMPLETE with DriftInformation.StackResourceDriftStatus NOT_CHECKED and a PhysicalResourceId (a bucket name / a topic ARN).
Emulator: StackResourceSummaries serialises as the empty string — no member element at all, so the Query-protocol list is absent rather than populated.
Why: a client enumerating a stack's resources gets zero rows for a stack that has resources, so nothing downstream of the enumeration (physical-id lookup, drift, teardown ordering) can proceed.
Fix: the ListStackResources handler and the stack-resource state store; the XML serializer must emit a <member> per resource rather than an empty element.
Traces: cloudformation-stack-drift-detection-workflow#task#4; also cloudformation-stack-resource-inspection#task#4.

Cause 2 of 5: DescribeStackResources returns an empty StackResources element instead of one member per resource.
AWS: each StackResources member carries PhysicalResourceId, LogicalResourceId, ResourceType, ResourceStatus, StackId, StackName, Timestamp and DriftInformation.StackResourceDriftStatus NOT_CHECKED; AWS returns one member per template resource (here the bucket, the table bucket and the vector bucket).
Emulator: StackResources serialises as the empty string.
Why: as Cause 1, on the Describe surface — StackId/StackName-qualified resource lookup returns nothing.
Fix: the DescribeStackResources handler and the same state store/serializer.
Traces: cloudformation-cfns3cnt-template-summary-and-describe-route#task#6; also cloudformation-stack-resource-inspection#task#5.

Cause 3 of 5: DescribeStackResourceDrifts returns an empty StackResourceDrifts element after a completed drift detection.
AWS: Smithy: DescribeStackResourceDrifts output StackResourceDrifts is @required; each member carries StackId, LogicalResourceId, PhysicalResourceId, ResourceType, StackResourceDriftStatus, ActualProperties, ExpectedProperties, PropertyDifferences and Timestamp. For an undrifted stack AWS returns one member per checked resource with StackResourceDriftStatus IN_SYNC.
Emulator: StackResourceDrifts serialises as the empty string, so a @required list comes back absent.
Why: drift reporting silently reports 'no resources checked' for a stack whose drift detection completed, which reads as compliance even when the stack has drifted.
Fix: the DescribeStackResourceDrifts handler plus the drift state it reads.
Traces: cloudformation-stack-drift-detection-workflow#task#6.

Cause 4 of 5: DetectStackDrift answers 400 instead of starting a detection.
AWS: Smithy: DetectStackDrift declares no errors and returns StackDriftDetectionId (@required, @length 1..36). AWS answers 200 with that id for any stack in a drift-detectable status.
Emulator: status 400, DetectStackDriftResponse absent.
Why: drift detection cannot be started at all, so every drift workflow stops at the first call.
Fix: the DetectStackDrift handler.
Traces: cloudformation-stack-drift-detection-workflow#task#3.

Cause 5 of 5: DetectStackResourceDrift on a nonexistent logical resource refuses with a stack-status message instead of the resource-not-found message.
AWS: AWS refuses an unknown LogicalResourceId with 400 ValidationError worded 'Resource <LogicalResourceId> does not exist in stack <stackId>' — fixed text 'Resource ' ... ' does not exist in stack ', variable parts the LogicalResourceId from the request and the stack's id/ARN from state.
Emulator: status 400 and Code ValidationError are right, but the message is 'Drift detection cannot be performed on stack [<stackId>] while it is in [ROLLBACK_IN_PROGRESS] state' — it refuses on the stack's (spurious) rollback status before ever checking whether the logical resource exists.
Why: a client validating logical ids cannot distinguish a bad resource name from a transient stack state, so it retries forever instead of correcting the name.
Fix: the DetectStackResourceDrift handler's validation order — the LogicalResourceId existence check must precede the stack-status gate, and the resource-not-found refusal must use AWS's wording.
Traces: cloudformation-stack-drift-detection-workflow#task#8.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator.

Cause 1 — ListStackResources (2 steps in cluster): $...StackResourceSummaries type_mismatch — expected {'member': [{LogicalResourceId 'ProbeBucket', ResourceType 'AWS::S3::Bucket', ResourceStatus 'CREATE_COMPLETE', DriftInformation {StackResourceDriftStatus 'NOT_CHECKED'}, PhysicalResourceId <bucket name>, LastUpdatedTimestamp ...}, {LogicalResourceId 'ProbeTopic', ResourceType 'AWS::SNS::Topic', ResourceStatus 'CREATE_COMPLETE', ...}]}, got ''.

Cause 2 — DescribeStackResources (2 steps in cluster): $...StackResources type_mismatch — expected {'member': [ ... 3 members for logical ids Reg / Tab / Vec, each ResourceStatus 'CREATE_COMPLETE' with StackId, StackName and DriftInformation ... ]}, got ''.

Cause 3 — DescribeStackResourceDrifts: $...StackResourceDrifts type_mismatch — expected {'member': [{LogicalResourceId 'ProbeBucket', StackResourceDriftStatus 'IN_SYNC', ActualProperties '{}', ExpectedProperties '{}', PropertyDifferences '', ...}, {LogicalResourceId 'ProbeTopic', StackResourceDriftStatus 'IN_SYNC', ...}]}, got ''.

Cause 4 — DetectStackDrift: status expected 200, got 400; $.DetectStackDriftResponse missing (expected DetectStackDriftResult.StackDriftDetectionId).

Cause 5 — DetectStackResourceDrift: status 400 both sides; $.ErrorResponse.Error.Message expected 'Resource NoSuchLogicalResource123 does not exist in stack arn:aws:cloudformation:<region>:<account>:stack/<name>/<uuid>', got 'Drift detection cannot be performed on stack [arn:aws:cloudformation:<region>:<account>:stack/<name>/<uuid>] while it is in [ROLLBACK_IN_PROGRESS] state'.

## Steps to Reproduce
1. CreateStack with a template containing an AWS::S3::Bucket and an AWS::SNS::Topic.
2. Call ListStackResources and DescribeStackResources — observe the StackResourceSummaries / StackResources element serialised empty instead of one member per resource.
3. Call DetectStackDrift on the stack — observe 400 instead of 200 with a StackDriftDetectionId.
4. Call DescribeStackResourceDrifts — observe an empty StackResourceDrifts element where AWS returns an IN_SYNC member per resource.
5. Call DetectStackResourceDrift with LogicalResourceId 'NoSuchLogicalResource123' — observe the stack-status refusal instead of 'Resource NoSuchLogicalResource123 does not exist in stack <stackId>'.
6. Replay fixture cloudformation-stack-drift-detection-workflow step task#4 plus the fixture#step bindings in trace_ids.
