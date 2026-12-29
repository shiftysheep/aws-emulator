Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-fleet-history-event-type-unknown-value-rejected
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-fleet-history-event-type-unknown-value-rejected ec2-image-watermark-name-length-bounds ec2-lock-snapshot-unknown-lock-mode-rejected ec2-modify-availability-zone-group-opt-in-status-outside-allowed-values ec2-modify-snapshot-attribute-volume-permission-group-enum ec2-snapshot-remove-volume-permission-group-enum ec2-modify-transit-gateway-encryption-support-enum ec2-replace-image-instance-type-spec-entry-length ec2-snapshot-attribute-name-outside-allowed-values-rejected ec2-network-interface-attribute-name-outside-enum-refused ec2-network-performance-data-query-enum-values
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|DescribeFleetHistory|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|DescribeFleetHistory|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|AttachImageWatermark|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|AttachImageWatermark|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|LockSnapshot|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|LockSnapshot|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|ModifyAvailabilityZoneGroup|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|ModifyAvailabilityZoneGroup|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|ModifySnapshotAttribute|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|ModifySnapshotAttribute|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|ModifyTransitGateway|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|ReplaceImageInstanceTypeSpecification|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|ReplaceImageInstanceTypeSpecification|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|DescribeSnapshotAttribute|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|DescribeSnapshotAttribute|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|DescribeNetworkInterfaceAttribute|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|DescribeNetworkInterfaceAttribute|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|GetAwsNetworkPerformanceData|4xx->4xx|$.Response.Errors.Error.Message
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: b86b83ec27debed2fb097e8c76de0ff620d743b5

# ec2 attribute, enum and limit refusals carry the wrong error code on ten more operations

> _Note: this issue was identified against the code base at commit `b86b83ec27debed2fb097e8c76de0ff620d743b5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeFleetHistory

## Description
10 causes. Each of these refusals carries a 400 but an error code that is not the one EC2 uses for that refusal class, and in nine of the ten the message text differs too. These are distinct codes per operation, not one shared code, so each must be set in its own handler.

Cause 1 of 10: DescribeFleetHistory EventType.
  AWS: 400 InvalidParameter, 'The EventType <value> is invalid.'
  Emulator: 400 ValidationError with the Smithy enum sentence.
  Why: InvalidParameter and ValidationError are handled differently by SDK retry/classification.
  Fix: DescribeFleetHistory validation.
  Traces: ec2-fleet-history-event-type-unknown-value-rejected#task#1

Cause 2 of 10: AttachImageWatermark WatermarkName.
  AWS: 400 InvalidParameter, "The watermark name isn't valid. The name must be 3-128 characters and can contain only letters (A-Z, a-z), numbers (0-9), spaces, and the following characters: () [] . / - ' @ _."
  Emulator: 400 ValidationError with the length constraint sentence.
  Fix: AttachImageWatermark validation.
  Traces: ec2-image-watermark-name-length-bounds#task#8

Cause 3 of 10: LockSnapshot LockMode.
  AWS: 400 InvalidRequest, "1 validation error detected: Value '<value>' at 'lockMode' failed to satisfy constraint: Member must satisfy enum value set: [governance, compliance]" — AWS lists the members in model order.  Smithy: LockSnapshot.LockMode is a required enum (LockMode).
  Emulator: 400 ValidationError and the set reordered to '[compliance, governance]'.
  Why: both the code and the member order in the fixed text differ.
  Fix: LockSnapshot validation and the enum-set rendering order.
  Traces: ec2-lock-snapshot-unknown-lock-mode-rejected#task#5

Cause 4 of 10: ModifyAvailabilityZoneGroup OptInStatus.
  AWS: 400 InvalidOptInStatus, 'Invalid opt-in status provided, valid options are opted-in/not-opted-in.'
  Emulator: 400 ValidationError with the Smithy enum sentence.
  Fix: ModifyAvailabilityZoneGroup validation.
  Traces: ec2-modify-availability-zone-group-opt-in-status-outside-allowed-values#task#1

Cause 5 of 10: ModifySnapshotAttribute CreateVolumePermission group.
  AWS: 400 InvalidAMIAttributeItemValue, 'UserGroup <value>'.
  Emulator: 400 ValidationError on 'createVolumePermission.add.1.member.group'.
  Fix: ModifySnapshotAttribute validation.
  Traces: ec2-modify-snapshot-attribute-volume-permission-group-enum#task#5

Cause 6 of 10: ModifyTransitGateway encryption-support value.
  AWS: 400 InvalidParameterValue.  Emulator: 400 ValidationError.
  Fix: ModifyTransitGateway validation.
  Traces: ec2-modify-transit-gateway-encryption-support-enum#task#1

Cause 7 of 10: ReplaceImageInstanceTypeSpecification instance-type entry length.
  AWS: 400 InvalidParameter, 'Invalid instance type name length. Ensure each instance type name is between 1 and 24 characters.'
  Emulator: 400 ValidationError on 'instanceTypeSpecification.unsupportedInstanceTypes.1.member'.
  Fix: that operation's validation (the operation itself is also a scaffold stub — that part is already filed).
  Traces: ec2-replace-image-instance-type-spec-entry-length#task#7

Cause 8 of 10: DescribeSnapshotAttribute Attribute.
  AWS: 400 InvalidRequest, 'The request received was invalid.'
  Emulator: 400 InvalidParameterValue, 'Value (kernel) for parameter attribute is invalid. Unknown attribute.'
  Why: the emulator both renames the code and discloses a reason AWS withholds.
  Fix: DescribeSnapshotAttribute validation.
  Traces: ec2-snapshot-attribute-name-outside-allowed-values-rejected#task#5

Cause 9 of 10: DescribeNetworkInterfaceAttribute with no Attribute.
  AWS: 400 InvalidParameterCombination, 'No attributes specified.'
  Emulator: 400 MissingParameter, 'The request must contain the parameter attribute'.
  Fix: DescribeNetworkInterfaceAttribute validation.
  Traces: ec2-network-interface-attribute-name-outside-enum-refused#task#7

Cause 10 of 10: GetAwsNetworkPerformanceData metric.
  AWS: 400 with message 'Found invalid value for metric: <value>. Valid values are: [aggregate-latency]'.
  Emulator: 'Invalid value for Metric: aggregate-throughput Valid values are: [aggregate-latency]'.
  Why: the fixed text differs ('Found invalid value for metric:' and the sentence-ending period).
  Fix: GetAwsNetworkPerformanceData validation.
  Traces: ec2-network-performance-data-query-enum-values#task#2

## Evidence
Replay of simparity-wire-aws-v1 (ec2, 10 mismatch clusters). Representative: fixture ec2-fleet-history-event-type-unknown-value-rejected step task#1 — expected Code 'InvalidParameter' Message 'The EventType fleet-changes is invalid.'; actual Code 'ValidationError' Message "1 validation error detected: Value 'fleet-changes' at 'eventType' failed to satisfy constraint: Member must satisfy enum value set: [instance-change, fleet-change, service-error]". Expected-vs-actual for the other nine is quoted per cause.

## Steps to Reproduce
1. Boot the emulator from this checkout. 2. Replay the wire corpus. 3. Issue each named operation with the invalid value from the cited step and compare the error code and message with the recorded response.
