Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.accept-vpc-peering-connection-without-its-id-rejected-and-the-request-stays-pending ec2.customer-gateway-accepts-an-ipv6-outside-address ec2.delete-customer-gateway-in-use-by-vpn-connection-rejected ec2.vpn-connection-naming-both-gateway-kinds-rejected ec2.vpn-connection-tunnel-inside-cidr-and-preshared-key-round-trip ec2.vpn-gateway-create-members-read-back-through-describe-and-its-filters ec2.associate-application-status-check-unknown-and-deleted-ids-rejected ec2.create-application-status-check-reversed-status-code-range-rejected ec2.instant-fleet-min-target-capacity-without-a-single-type-or-zone-rejected ec2.instant-fleet-reports-an-unlaunchable-override-beside-the-instance-it-launched ec2.instant-fleet-unknown-override-instance-type-rejected-per-override ec2.tpm-endorsement-key-formats-describe-one-key-per-type ec2.tpm-endorsement-key-of-an-instance-without-nitrotpm-rejected ec2.tpm-endorsement-key-of-an-unsupported-key-type-rejected ec2.launch-template-data-wrapped-in-its-get-output-rejected ec2.launch-template-versions-number-beside-an-alias-without-a-template-rejected ec2.image-references-version-depth-above-ten-thousand-rejected ec2.run-from-template-keeps-template-metadata-options-beside-a-launch-override ec2.run-from-template-merges-tag-and-block-device-overrides-by-key ec2.op-contract-list-images-in-recycle-bin ec2.last-launched-time-of-an-unowned-ami-rejected ec2.report-instance-status-with-unlisted-status-rejected ec2.secondary-network-with-a-live-subnet-delete-rejected ec2.rdma-secondary-network-availability-zone-id-rejected
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.accept-vpc-peering-connection-without-its-id-rejected-and-the-request-stays-pending|run#14|AssertionError|assert got == ("MissingParameter",
Issue-Key: ec2.customer-gateway-accepts-an-ipv6-outside-address|_refusal#9|AssertionError|raise AssertionError(f"expected the request to be refused, but it succeeded: {result!r}")
Issue-Key: ec2.delete-customer-gateway-in-use-by-vpn-connection-rejected|run#14|AssertionError|assert got == (
Issue-Key: ec2.vpn-connection-naming-both-gateway-kinds-rejected|run#24|AssertionError|assert (code, message) == (
Issue-Key: ec2.vpn-connection-tunnel-inside-cidr-and-preshared-key-round-trip|run#21|AssertionError|assert generic, "no Generic vendor among the VPN connection device types"
Issue-Key: ec2.vpn-gateway-create-members-read-back-through-describe-and-its-filters|run#13|AssertionError|assert zones == (None, None), f"create and describe reported zones {zones!r} for a gateway sent {zone!r}"
Issue-Key: ec2|DescribeApplicationStatusChecks|InvalidApplicationStatusCheckId.NotFound
Issue-Key: ec2.create-application-status-check-reversed-status-code-range-rejected|run#12|AssertionError|assert refused == expected, (
Issue-Key: ec2.instant-fleet-min-target-capacity-without-a-single-type-or-zone-rejected|run#17|AssertionError|assert (code, message) == (
Issue-Key: ec2.instant-fleet-reports-an-unlaunchable-override-beside-the-instance-it-launched|run#27|AssertionError|assert got["InstanceType"] == _GOOD_TYPE, f"launched type {got['InstanceType']!r}"
Issue-Key: ec2.instant-fleet-unknown-override-instance-type-rejected-per-override|run#8|AssertionError|assert control == _DRY_RUN, (
Issue-Key: ec2|RunInstances|SsmInvalidParameter
Issue-Key: ec2.launch-template-data-wrapped-in-its-get-output-rejected|run#24|AssertionError|assert refused == ("UnknownParameter", "The parameter LaunchTemplateData is not recognized"), (
Issue-Key: ec2.launch-template-versions-number-beside-an-alias-without-a-template-rejected|run#11|AssertionError|assert (code, message) == ("InvalidParameterValue", _ALL_TEMPLATES_ONLY), (
Issue-Key: ec2.image-references-version-depth-above-ten-thousand-rejected|run#11|AssertionError|assert got == (
Issue-Key: ec2.run-from-template-keeps-template-metadata-options-beside-a-launch-override|run#16|AssertionError|assert seen == expected, (
Issue-Key: ec2.run-from-template-merges-tag-and-block-device-overrides-by-key|run#17|AssertionError|assert user_tags == expected_tags, (
Issue-Key: ec2|ListImagesInRecycleBin|InvalidAMIID.Malformed
Issue-Key: ec2.last-launched-time-of-an-unowned-ami-rejected|_refusal#24|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: ec2.report-instance-status-with-unlisted-status-rejected|run#19|AssertionError|assert got == want, f"a report with status {status!r} was refused with {got!r}, expected {want!r}"
Issue-Key: ec2.secondary-network-with-a-live-subnet-delete-rejected|run#7|AssertionError|assert _NETWORK_ID.fullmatch(network_id), f"CreateSecondaryNetwork returned id {network_id!r}"
Issue-Key: ec2.rdma-secondary-network-availability-zone-id-rejected|run#8|AssertionError|assert refused == (
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: ff42e7579fdc8ba24403fdeefa377100f38698a1

# ec2 — 10 causes: VPN/customer gateways, application status checks, instant fleets, NitroTPM and launch-template reads

> _Note: this issue was identified against the code base at commit `ff42e7579fdc8ba24403fdeefa377100f38698a1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCustomerGateway

## Description
Ten net-new root causes grouped by surface. Open issue 20261114T033033Z-ec2-vpn-and-client-vpn-refusal-paths-10.md covers other VPN refusal paths and does not carry the checks below.

Cause 1 of 10: AcceptVpcPeeringConnection with no VpcPeeringConnectionId.
AWS: refuses with MissingParameter and AWS's own text; the request stays pending.
Emulator: answers ('MissingParameter', 'The request must include the VpcPeeringConnectionId parameter. Add the required parameter and retry the request.') — the emulator's own template (the member name is the variable part).
Why: the refusal text is a requirement and does not match.
Fix: AcceptVpcPeeringConnection required-member refusal message.
Checks: ec2.accept-vpc-peering-connection-without-its-id-rejected-and-the-request-stays-pending.

Cause 2 of 10: customer gateways.
AWS: CreateCustomerGateway refuses an IpAddress that is an IPv6 outside address; DeleteCustomerGateway on a gateway a VPN connection uses is refused with AWS's own DependencyViolation text.
Emulator: accepts the IPv6 outside address, and refuses the delete with "The customerGateway 'cgw-…' is used by the VPN connection 'vpn-…', which must be deleted first" — its own template (variable parts are the two ids).
Why: an unusable gateway is created, and the dependency refusal text is unmatched.
Fix: CreateCustomerGateway validation and the DeleteCustomerGateway refusal message.
Checks: ec2.customer-gateway-accepts-an-ipv6-outside-address, ec2.delete-customer-gateway-in-use-by-vpn-connection-rejected.

Cause 3 of 10: VPN connection/gateway read-back and refusal text.
AWS: naming both VpnGatewayId and TransitGatewayId is refused with AWS's own InvalidParameterCombination text; GetVpnConnectionDeviceTypes lists a Generic vendor; CreateVpnGateway/DescribeVpnGateways report the AvailabilityZone the request named.
Emulator: refuses with 'You must specify either vpnGatewayId or transitGatewayId, but not both'; no Generic vendor is among the device types; the zone read-back does not match the request.
Why: unmatched refusal text and missing/incorrect read-back data.
Fix: CreateVpnConnection validation message, the VPN device-type catalog, and the VpnGateway state.
Checks: ec2.vpn-connection-naming-both-gateway-kinds-rejected, ec2.vpn-connection-tunnel-inside-cidr-and-preshared-key-round-trip, ec2.vpn-gateway-create-members-read-back-through-describe-and-its-filters.

Cause 4 of 10: application status checks.
AWS: associating an application status check with unknown or deleted ids is refused; creating one with a reversed status-code range is refused.
Emulator: both are mishandled (the associate errors out, the reversed range is accepted).
Why: invalid checks become live configuration.
Fix: the application-status-check handlers' id resolution and range validation.
Checks: ec2.associate-application-status-check-unknown-and-deleted-ids-rejected, ec2.create-application-status-check-reversed-status-code-range-rejected.

Cause 5 of 10: instant fleets.
AWS: OnDemandOptions.MinTargetCapacity alone is refused with AWS's own InvalidParameterCombination text; an instant fleet reports an unlaunchable override beside the instance it launched; an unknown override instance type is refused per override; and a `resolve:ssm:` AMI reference in a launch template resolves.
Emulator: the MinTargetCapacity refusal is the emulator's own ('onDemandOptions.minTargetCapacity requires onDemandOptions.singleAvailabilityZone or onDemandOptions.singleInstanceType'); the fleet launched 't4g.micro' instead of reporting the unlaunchable override; the per-override dry run answers ('InvalidAMIID.Malformed', 'Invalid id: "resolve:ssm:/aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-x86_64"') instead of DryRunOperation.
Why: fleet error reporting and SSM AMI references are unusable.
Fix: CreateFleet instant-type handling, its override reporting, and `resolve:ssm:` image-id resolution.
Checks: ec2.instant-fleet-min-target-capacity-without-a-single-type-or-zone-rejected, ec2.instant-fleet-reports-an-unlaunchable-override-beside-the-instance-it-launched, ec2.instant-fleet-unknown-override-instance-type-rejected-per-override.

Cause 6 of 10: NitroTPM endorsement keys.
AWS: GetInstanceTpmEkPub describes one key per type, refuses an instance without NitroTPM, and refuses an unsupported key type.
Emulator: all three paths fail (the key-type describe, the no-NitroTPM refusal and the unsupported-type refusal).
Why: NitroTPM attestation cannot be exercised.
Fix: the GetInstanceTpmEkPub handler and the instance's NitroTPM state.
Checks: ec2.tpm-endorsement-key-formats-describe-one-key-per-type, ec2.tpm-endorsement-key-of-an-instance-without-nitrotpm-rejected, ec2.tpm-endorsement-key-of-an-unsupported-key-type-rejected.

Cause 7 of 10: launch-template request and version-selector handling.
AWS: CreateLaunchTemplate with LaunchTemplateData nested a second level under LaunchTemplateData is refused with AWS's own text; DescribeLaunchTemplateVersions with a version number beside an alias and no template name is refused with AWS's own text; an image-reference version depth above 10000 is refused with AWS's own text.
Emulator: answers ('MissingParameter', 'The request must contain at least one parameter for LaunchTemplateData'), ('InvalidParameterCombination', "Invalid value '1' for version. Describing the versions of every launch template in the account admits only $Latest and $Default") and ('InvalidParameterValue', 'Value (10001) for parameter version-depth is invalid. It must be an integer between 1 and 10000') — all three are the emulator's own templates.
Why: unmatched refusal texts on three launch-template paths.
Fix: those three validation messages.
Checks: ec2.launch-template-data-wrapped-in-its-get-output-rejected, ec2.launch-template-versions-number-beside-an-alias-without-a-template-rejected, ec2.image-references-version-depth-above-ten-thousand-rejected.

Cause 8 of 10: RunInstances-from-template merge semantics.
AWS: a launch override does not erase the template's MetadataOptions, and tag specifications and block device mappings are merged by key/device name.
Emulator: the template values are dropped or the merge is by position.
Why: instances launched from templates carry the wrong configuration.
Fix: the launch-template merge in the RunInstances handler.
Checks: ec2.run-from-template-keeps-template-metadata-options-beside-a-launch-override, ec2.run-from-template-merges-tag-and-block-device-overrides-by-key.

Cause 9 of 10: image and instance-status read/refusal gaps.
AWS: ListImagesInRecycleBin answers for a recycled image; DescribeImageAttribute(lastLaunchedTime) on an AMI the caller does not own is refused; ReportInstanceStatus refuses a status outside the enum.
Emulator: ListImagesInRecycleBin errors out; the unowned lastLaunchedTime read succeeds ({'LastLaunchedTime': {}, 'ImageId': 'ami-…'}, HTTP 200); and ReportInstanceStatus accepts the unlisted status.
Why: a cross-account read AWS denies is served, and a recycle-bin workflow cannot run.
Fix: ListImagesInRecycleBin, the DescribeImageAttribute ownership check, and ReportInstanceStatus validation.
Checks: ec2.op-contract-list-images-in-recycle-bin, ec2.last-launched-time-of-an-unowned-ami-rejected, ec2.report-instance-status-with-unlisted-status-rejected.

Cause 10 of 10: secondary networks and RDMA.
AWS: deleting a subnet a live secondary network uses is refused; AvailabilityZoneId on an rdma secondary network is refused with AWS's own text.
Emulator: CreateSecondaryNetwork returns an id where the recording shows the delete refusal path, and the rdma refusal is the emulator's own ('InvalidParameterCombination', 'AvailabilityZone and AvailabilityZoneId is not supported for rdma secondary networks').
Why: a subnet in use can be deleted; the rdma refusal text is unmatched.
Fix: the secondary-network state's subnet dependency and its validation message.
Checks: ec2.secondary-network-with-a-live-subnet-delete-rejected, ec2.rdma-secondary-network-availability-zone-id-rejected.

## Evidence
Replay excerpts:
- accept-vpc-peering-connection-without-its-id-...: "an accept naming no peering answered ('MissingParameter', 'The request must include the VpcPeeringConnectionId parameter. Add the required parameter and retry the request.')"
- delete-customer-gateway-in-use-by-vpn-connection-rejected: gave ('DependencyViolation', "The customerGateway 'cgw-0000000000000008f' is used by the VPN connection 'vpn-00000000000000091', which must be deleted first")
- vpn-connection-naming-both-gateway-kinds-rejected: answered 'InvalidParameterCombination': 'You must specify either vpnGatewayId or transitGatewayId, but not both'
- vpn-connection-tunnel-inside-cidr-and-preshared-key-round-trip: "no Generic vendor among the VPN connection device types"
- vpn-gateway-create-members-read-back-...: "create and describe reported zones ('us-west-2a', 'us-west-2a') for a gateway sent 'us-west-2a'"
- instant-fleet-min-target-capacity-...: answered 'InvalidParameterCombination': 'onDemandOptions.minTargetCapacity requires onDemandOptions.singleAvailabilityZone or onDemandOptions.singleInstanceType'
- instant-fleet-reports-an-unlaunchable-override-...: "launched type 't4g.micro'"
- instant-fleet-unknown-override-instance-type-rejected-per-override: "DryRun with t3.micro answered ('InvalidAMIID.Malformed', 'Invalid id: \"resolve:ssm:/aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-x86_64\"'), expected ('DryRunOperation', 'Request would have succeeded, but DryRun flag is set.')"
- launch-template-data-wrapped-in-its-get-output-rejected: answered ('MissingParameter', 'The request must contain at least one parameter for LaunchTemplateData')
- launch-template-versions-number-beside-an-alias-without-a-template-rejected: refused as 'InvalidParameterCombination': "Invalid value '1' for version. Describing the versions of every launch template in the account admits only $Latest and $Default"
- image-references-version-depth-above-ten-thousand-rejected: answered ('InvalidParameterValue', 'Value (10001) for parameter version-depth is invalid. It must be an integer between 1 and 10000')
- last-launched-time-of-an-unowned-ami-rejected: "expected a refusal, but the call succeeded: {'LastLaunchedTime': {}, 'ImageId': 'ami-0000001000c178fd0', ... HTTPStatusCode 200}"
- secondary-network-with-a-live-subnet-delete-rejected: "CreateSecondaryNetwork returned id 'secnet-0000000000000008f'"
- rdma-secondary-network-availability-zone-id-rejected: answered ('InvalidParameterCombination', 'AvailabilityZone and AvailabilityZoneId is not supported for rdma secondary networks')

## Steps to Reproduce
Boot the emulator and replay the suite. Each listed check issues the named EC2 request and asserts either the refusal (code + message) or the read-back; the failures are as quoted above.
