Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.access-scope-delete-with-an-analysis-rejected ec2.adding-a-spaced-tag-key-to-an-instance-with-metadata-tags-enabled-rejected ec2.associate-address-by-instance-id-with-two-interfaces-rejected ec2.copy-image-token-reuse-with-a-changed-name-rejected ec2.create-launch-template-with-non-base64-user-data-rejected ec2.create-fleet-launch-template-without-version-rejected ec2.create-tags-omitted-value-rejected-while-an-empty-value-is-stored ec2.create-flow-logs-client-token-over-64-chars-rejected ec2.credit-specification-duplicate-instance-id-rejected ec2.diops-gp3-iops-to-size-ratio-above-the-limit-rejected-and-no-iops-reach-the-guest
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.access-scope-delete-with-an-analysis-rejected|_refusal#14|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: ec2.adding-a-spaced-tag-key-to-an-instance-with-metadata-tags-enabled-rejected|_refusal#8|AssertionError|raise AssertionError(f"expected the request to be refused, but it returned {result!r}")
Issue-Key: ec2.associate-address-by-instance-id-with-two-interfaces-rejected|_refusal#20|AssertionError|raise AssertionError(f"the call was expected to be refused but succeeded: {got!r}")
Issue-Key: ec2.copy-image-token-reuse-with-a-changed-name-rejected|_refusal#28|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: ec2.create-launch-template-with-non-base64-user-data-rejected|_refusal#4|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {answer!r}")
Issue-Key: ec2.create-fleet-launch-template-without-version-rejected|_refused_fleet#16|AssertionError|raise AssertionError(f"CreateFleet {what} was accepted: {made!r}")
Issue-Key: ec2.create-tags-omitted-value-rejected-while-an-empty-value-is-stored|_refusal#5|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: ec2.create-flow-logs-client-token-over-64-chars-rejected|run#25|AssertionError|raise AssertionError(f"a {_TOKEN_MAX + 1}-character token was accepted: {leaked!r}")
Issue-Key: ec2.credit-specification-duplicate-instance-id-rejected|_refusal#7|AssertionError|raise AssertionError(f"the request was expected to be refused, yet it returned {answer!r}")
Issue-Key: ec2.diops-gp3-iops-to-size-ratio-above-the-limit-rejected-and-no-iops-reach-the-guest|_error#28|AssertionError|raise AssertionError(
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: b91142594913d8e04ce2e8be24933c2f36e81eaf

# EC2 accepts ten requests AWS refuses (missing validation across CreateTags, CreateFleet, CreateLaunchTemplate, AssociateAddress, CopyImage, ModifyVolume and more)

> _Note: this issue was identified against the code base at commit `b91142594913d8e04ce2e8be24933c2f36e81eaf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateTags

## Description
Ten net-new over-permissive root causes in the ec2 service: each call returns HTTP 200 and mutates state where the recorded AWS answer is a client-error refusal that changes nothing. The EC2 Smithy model declares no operation errors, so each refusal is recorded behavior; the requirement is the refusal itself (4xx, no state change), and where the recording gives the code/message it is quoted. The open issue 20261117T185234Z-ec2-7-net-new-over-permissive-causes-describeaddressesattribute.md bundles a different set of operations; none of these checks is listed under it.

Cause 1 of 10: DeleteNetworkInsightsAccessScope succeeds while an analysis of that scope still exists. AWS: refused (the analysis must be deleted first); emulator: 200 {'NetworkInsightsAccessScopeId': 'nis-...'}. Fix: the DeleteNetworkInsightsAccessScope handler's dependency check. Traces: ec2.access-scope-delete-with-an-analysis-rejected.

Cause 2 of 10: CreateTags adds a tag key containing a space to an instance that has instance-metadata tags enabled. AWS: refused; emulator: 200. Fix: CreateTags validation (tag-key character set when metadata tags are on). Traces: ec2.adding-a-spaced-tag-key-to-an-instance-with-metadata-tags-enabled-rejected.

Cause 3 of 10: AssociateAddress by InstanceId when the instance has two network interfaces. AWS: refused (the interface must be named); emulator: 200 {'AssociationId': 'eipassoc-...'}. Fix: AssociateAddress handler's interface-resolution branch. Traces: ec2.associate-address-by-instance-id-with-two-interfaces-rejected.

Cause 4 of 10: CopyImage replaying a ClientToken with a changed Name. AWS: refused (IdempotentParameterMismatch class); emulator: 200 with a new ImageId. Fix: CopyImage idempotency comparison. Traces: ec2.copy-image-token-reuse-with-a-changed-name-rejected.

Cause 5 of 10: CreateLaunchTemplate with UserData that is not valid base64. AWS: refused; emulator: 200, the template is created. Fix: CreateLaunchTemplate validation of LaunchTemplateData.UserData. Traces: ec2.create-launch-template-with-non-base64-user-data-rejected.

Cause 6 of 10: CreateFleet whose LaunchTemplateSpecification omits Version. AWS: refused; emulator: 200, launches instances and reports a Version of '1'. Fix: CreateFleet validation of LaunchTemplateConfigs[].LaunchTemplateSpecification (Smithy: CreateFleetRequest.LaunchTemplateConfigs is required; the specification's Version is what AWS requires here). Traces: ec2.create-fleet-launch-template-without-version-rejected.

Cause 7 of 10: CreateTags with a tag whose Value member is omitted. AWS: code InvalidParameterValue, message 'Tag value cannot be null. Use empty string instead.'; emulator: 200 and the tag is stored. Fix: CreateTags validation (Smithy: CreateTagsRequest.Tags is required; a member with no Value is not an empty string). Traces: ec2.create-tags-omitted-value-rejected-while-an-empty-value-is-stored.

Cause 8 of 10: CreateFlowLogs with a ClientToken longer than 64 characters. AWS: refused; emulator: 200, a 65-character token is accepted and a flow log is created. Fix: CreateFlowLogs validation of ClientToken length. Traces: ec2.create-flow-logs-client-token-over-64-chars-rejected.

Cause 9 of 10: ModifyInstanceCreditSpecification listing the same InstanceId twice. AWS: refused, nothing applied; emulator: 200 with the instance under SuccessfulInstanceCreditSpecifications. Fix: ModifyInstanceCreditSpecification validation (duplicate instance ids in one batch). Traces: ec2.credit-specification-duplicate-instance-id-rejected.

Cause 10 of 10: ModifyVolume with an Iops:Size ratio above the gp3 limit (Iops=25001 on a 50 GiB gp3). AWS: refused; emulator: 200 with a VolumeModification in state 'modifying' and TargetIops=25001, and the guest never sees those IOPS. Fix: ModifyVolume validation of the gp3 IOPS-per-GiB ratio. Traces: ec2.diops-gp3-iops-to-size-ratio-above-the-limit-rejected-and-no-iops-reach-the-guest.

Why (all causes): a client written against AWS relies on these refusals to catch its own malformed or unsupported request. The emulator instead creates resources, mutates volumes, moves addresses and stores tags that cannot exist on AWS, so the error path is never exercised and subsequent reads disagree with real AWS.

## Evidence
Replayed assertions (each shows the emulator's 200 answer where a refusal was recorded):
- DeleteNetworkInsightsAccessScope: "expected a refusal, but the call succeeded: {'NetworkInsightsAccessScopeId': 'nis-...', 'ResponseMetadata': {'HTTPStatusCode': 200 ...}}".
- CreateTags (spaced key): 'expected the request to be refused, but it returned {... HTTPStatusCode: 200 ...}'.
- AssociateAddress: "the call was expected to be refused but succeeded: {'AssociationId': 'eipassoc-...'}".
- CopyImage token reuse: "expected the call to be refused, but it succeeded: {'ImageId': 'ami-...'}".
- CreateLaunchTemplate: 'the call was expected to be refused but returned {\'LaunchTemplate\': {...}}'.
- CreateFleet without Version: "CreateFleet with no launch template Version was accepted: {'FleetId': 'fleet-...', 'Instances': [...Version': '1'...]}".
- CreateTags omitted value: 'expected a refusal, but the call succeeded' (check asserts ('InvalidParameterValue', 'Tag value cannot be null. Use empty string instead.')).
- CreateFlowLogs: "a 65-character token was accepted: {'ClientToken': 'sim2real-fl64-...', 'FlowLogIds': ['fl-...']}".
- ModifyInstanceCreditSpecification: "the request was expected to be refused, yet it returned {'SuccessfulInstanceCreditSpecifications': [{'InstanceId': 'i-...'}], 'UnsuccessfulInstanceCreditSpecifications': []}".
- ModifyVolume: 'the call was expected to be refused by real AWS but it SUCCEEDED, returning {\'VolumeModification\': {... TargetIops: 25001, OriginalSize: 50, TargetVolumeType: gp3 ...}}'.

## Steps to Reproduce
1. CreateNetworkInsightsAccessScope + StartNetworkInsightsAccessScopeAnalysis, then DeleteNetworkInsightsAccessScope — succeeds.
2. RunInstances with InstanceMetadataTags enabled, then CreateTags with Key='has a space' — succeeds.
3. RunInstances with two ENIs, AllocateAddress, AssociateAddress(InstanceId=...) — succeeds.
4. CopyImage(ClientToken=t, Name='a'), then CopyImage(ClientToken=t, Name='b') — succeeds with a new ImageId.
5. CreateLaunchTemplate with LaunchTemplateData.UserData='not base64!' — succeeds.
6. CreateFleet with LaunchTemplateSpecification={'LaunchTemplateId': lt} and no Version — succeeds.
7. CreateTags with Tags=[{'Key':'k'}] (no Value) — succeeds.
8. CreateFlowLogs with a 65-character ClientToken — succeeds.
9. ModifyInstanceCreditSpecification with the same InstanceId twice — succeeds.
10. CreateVolume(Size=50, VolumeType='gp3') then ModifyVolume(Iops=25001) — succeeds.
