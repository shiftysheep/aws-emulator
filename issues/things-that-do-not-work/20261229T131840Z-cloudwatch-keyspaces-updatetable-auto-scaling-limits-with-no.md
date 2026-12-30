Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__keyspaces.update-table-autoscaling-without-scaling-policy-rejected
Issue-Key: cloudwatch__keyspaces.update-table-autoscaling-without-scaling-policy-rejected|run#14|AssertionError|assert got == (
Issue-Finder-Service: com.amazonaws.keyspaces#KeyspacesService
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.keyspaces#KeyspacesService
Issue-Commit: 9482deede1daa983283bb5217171a12bcdc9a2cf

# cloudwatch__keyspaces: UpdateTable auto-scaling limits with no scaling policy are refused with a modelled-shape complaint instead of AWS's 'Need to first setup both scalable target and scaling policy' ValidationException

> _Note: this issue was identified against the code base at commit `9482deede1daa983283bb5217171a12bcdc9a2cf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateTable

## Description
Cause 1 of 1: the ValidationException message for an UpdateTable that supplies auto-scaling bounds for a dimension that has no scaling policy yet diverges from AWS's wording.
AWS: Smithy: UpdateTable.autoScalingSpecification is an AutoScalingSpecification with readCapacityAutoScaling/writeCapacityAutoScaling members, and UpdateTable models ValidationException (httpError 400). Recorded behavior: calling UpdateTable on a PROVISIONED table with autoScalingSpecification={readCapacityAutoScaling:{autoScalingDisabled:false, minimumUnits:1, maximumUnits:2}} — bounds but no scalingPolicy, on a dimension with no scalable target registered — is refused with HTTP 400, error code ValidationException and the message `Need to first setup both scalable target and scaling policy for auto scaling settings`. That message is entirely fixed text: it names no member, no value and no resource. The refusal leaves read auto scaling disabled (GetTableAutoScalingSettings -> readCapacityAutoScaling.autoScalingDisabled true).
Emulator: the call is refused as ValidationException but with the message `autoScalingSpecification.readCapacityAutoScaling with autoScalingDisabled false requires minimumUnits, maximumUnits and scalingPolicy.targetTrackingScalingPolicyConfiguration.targetValue` — a structural member-level complaint about the request shape rather than AWS's statement about the missing scalable target and scaling policy. (It also misreports the cause: minimumUnits and maximumUnits were both supplied.)
Why: a client that branches on the error message (or asserts it, as this check does) to distinguish 'auto scaling is not set up for this dimension yet' from a malformed request takes the wrong branch, and operator-facing surfaces print a message AWS never emits, pointing at fields that were in fact present.
Fix: the Keyspaces UpdateTable validation for autoScalingSpecification — when an enabled dimension has no registered scalable target/scaling policy, render ValidationException/400 with AWS's fixed text `Need to first setup both scalable target and scaling policy for auto scaling settings`, keeping the member-shape complaint only for genuinely malformed input.
Traces: cloudwatch__keyspaces.update-table-autoscaling-without-scaling-policy-rejected.

## Evidence
Expected: ('ValidationException', 'Need to first setup both scalable target and scaling policy for auto scaling settings').
Actual: ('ValidationException', 'autoScalingSpecification.readCapacityAutoScaling with autoScalingDisabled false requires minimumUnits, maximumUnits and scalingPolicy.targetTrackingScalingPolicyConfiguration.targetValue') — AssertionError: read limits with no scaling policy were answered (...). The error code and 400 status match; only the message text diverges, and the whole expected message is fixed text with no request- or state-derived parts.

## Steps to Reproduce
1. CreateKeyspace, wait until readable; CreateTable with schemaDefinition (text partition key) and capacitySpecification {throughputMode: PROVISIONED, readCapacityUnits: 1, writeCapacityUnits: 1}; wait for status ACTIVE.
2. Call UpdateTable(keyspaceName, tableName, autoScalingSpecification={readCapacityAutoScaling:{autoScalingDisabled:false, minimumUnits:1, maximumUnits:2}}) — no scalingPolicy, no scalable target registered.
3. Expect ValidationException with message 'Need to first setup both scalable target and scaling policy for auto scaling settings'; observe the member-shape message above.
