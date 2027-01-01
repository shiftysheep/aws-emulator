Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-allowed-images-dry-run-answers-before-scan-age-range
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-allowed-images-dry-run-answers-before-scan-age-range ec2-application-status-check-port-bounds ec2-capacity-manager-metric-period-granularity ec2-capacity-supportability-list-limits ec2-create-flex-cost-allocation-policy-two-reporting-granularities-rejected ec2-create-networking-fca-policy-reporting-granularity-count ec2-create-vpc-encryption-control-peering-exclusion-outside-enum-rejected ec2-create-vpn-concentrator-transit-gateway-checked-before-type
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|ReplaceImageCriteriaInAllowedImagesSettings|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|ReplaceImageCriteriaInAllowedImagesSettings|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|ReplaceImageCriteriaInAllowedImagesSettings|4xx->4xx|status
Issue-Key: ec2|CreateApplicationStatusCheck|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|CreateApplicationStatusCheck|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|CreateApplicationStatusCheck|4xx->4xx|status
Issue-Key: ec2|GetCapacityManagerMetricData|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|GetCapacityManagerMetricData|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|GetCapacityManagerMetricData|4xx->4xx|status
Issue-Key: ec2|GetCapacityManagerSupportabilityScores|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|GetCapacityManagerSupportabilityScores|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|GetCapacityManagerSupportabilityScores|4xx->4xx|status
Issue-Key: ec2|CreateNetworkingFlexCostAllocationPolicy|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|CreateNetworkingFlexCostAllocationPolicy|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|CreateNetworkingFlexCostAllocationPolicy|4xx->4xx|status
Issue-Key: ec2|CreateVpc|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|CreateVpc|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|CreateVpc|4xx->4xx|status
Issue-Key: ec2|CreateVpnConcentrator|4xx->4xx|status
Issue-Related: 20261217T064940Z-ec2-refuses-a-request-on-a-parameter-constraint.md
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: b86b83ec27debed2fb097e8c76de0ff620d743b5

# ec2 DryRun is answered after parameter validation on seven more operations

> _Note: this issue was identified against the code base at commit `b86b83ec27debed2fb097e8c76de0ff620d743b5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ReplaceImageCriteriaInAllowedImagesSettings

## Description
7 causes, one per operation. EC2 answers a DryRun request 412 with Error.Code 'DryRunOperation' and the fixed message 'Request would have succeeded, but DryRun flag is set.' before it validates the request's other parameters; the emulator validates first and answers 400 'ValidationError' with the Smithy constraint sentence, so the dry run never reports what it would have done. Status, code and message all diverge in every cause. Related open issue that does not carry these replay keys: 20261217T064940Z-ec2-dryrun-is-evaluated-after-input-validation-so.md.

Cause 1 of 7: ReplaceImageCriteriaInAllowedImagesSettings with DryRun and a negative maxDaysSinceLastFindingScan.
  AWS: 412 DryRunOperation, 'Request would have succeeded, but DryRun flag is set.'
  Emulator: 400 ValidationError, "1 validation error detected: Value '-1' at 'imageCriteria.1.member.scanResultCondition.maxDaysSinceLastFindingScan' failed to satisfy constraint: Member must have value greater than or equal to 0".
  Why: a client probing permission with DryRun reads a validation failure and concludes the call is not permitted.
  Fix: order DryRun ahead of input validation in that operation's handler.
  Traces: ec2-allowed-images-dry-run-answers-before-scan-age-range#task#3

Cause 2 of 7: CreateApplicationStatusCheck with DryRun and Port=0.
  AWS: 412 DryRunOperation with the fixed message.  Emulator: 400 ValidationError on 'port'.
  Fix: CreateApplicationStatusCheck handler ordering.
  Traces: ec2-application-status-check-port-bounds#task#1

Cause 3 of 7: GetCapacityManagerMetricData with DryRun and Period below its floor.
  AWS: 412 DryRunOperation.  Emulator: 400 ValidationError on 'period'.
  Fix: GetCapacityManagerMetricData handler ordering.
  Traces: ec2-capacity-manager-metric-period-granularity#task#3

Cause 4 of 7: GetCapacityManagerSupportabilityScores with DryRun and an over-long availability-zone list.
  AWS: 412 DryRunOperation.  Emulator: 400 ValidationError on 'capacityAvailabilityZoneIds'.
  Fix: that operation's handler ordering.
  Traces: ec2-capacity-supportability-list-limits#task#4

Cause 5 of 7: CreateNetworkingFlexCostAllocationPolicy with DryRun and two reportingGranularity entries.
  AWS: 412 DryRunOperation.  Emulator: 400 ValidationError on 'natFcaPolicyDocument.reportingGranularity'.
  Fix: that operation's handler ordering.
  Traces: ec2-create-flex-cost-allocation-policy-two-reporting-granularities-rejected#task#1

Cause 6 of 7: CreateVpc with DryRun and an out-of-enum vpcPeeringExclusion.
  AWS: 412 DryRunOperation.  Emulator: 400 ValidationError on 'vpcEncryptionControl.vpcPeeringExclusion'.
  Fix: CreateVpc handler ordering.
  Traces: ec2-create-vpc-encryption-control-peering-exclusion-outside-enum-rejected#task#1

Cause 7 of 7: CreateVpnConcentrator with DryRun and Type='ipsec.2'.
  AWS: 412 DryRunOperation.  Emulator: 400 ValidationError on 'type'.
  Fix: CreateVpnConcentrator handler ordering.
  Traces: ec2-create-vpn-concentrator-transit-gateway-checked-before-type#task#3

## Evidence
Replay of simparity-wire-aws-v1 (ec2, 7 mismatch clusters). Representative: fixture ec2-allowed-images-dry-run-answers-before-scan-age-range step task#3 — expected 412 / 'DryRunOperation' / 'Request would have succeeded, but DryRun flag is set.'; actual 400 / 'ValidationError' / "1 validation error detected: Value '-1' at 'imageCriteria.1.member.scanResultCondition.maxDaysSinceLastFindingScan' ...".

## Steps to Reproduce
1. Boot the emulator from this checkout. 2. Replay the wire corpus. 3. Send each named operation with DryRun=true together with the invalid parameter the cited step uses, and observe 400 ValidationError instead of 412 DryRunOperation.
