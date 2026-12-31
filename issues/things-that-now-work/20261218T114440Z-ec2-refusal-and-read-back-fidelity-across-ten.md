Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.copy-image-to-a-zone-outside-its-regions-local-zones-rejected ec2.copy-image-naming-both-destination-zone-and-zone-id-rejected ec2.associate-route-table-same-table-again-for-subnet-returns-existing-association ec2.assign-private-ip-addresses-without-addresses-or-count-rejected ec2.assign-ipv6-addresses-without-address-or-count-rejected ec2.assign-ipv6-addresses-with-both-explicit-address-and-count-rejected ec2.assign-private-ip-addresses-with-address-and-count-rejected-assigns-nothing ec2.attach-vpn-gateway-to-second-vpc-rejected-until-detached ec2.delete-key-pair-malformed-key-pair-id-rejected ec2.delete-key-pair-name-and-id-of-different-pairs ec2.delete-key-pair-without-name-or-id-rejected ec2.release-hosts-mixed-batch-releases-the-known-host-and-reports-the-unknown-one ec2.register-image-sriov-net-support-simple-is-reported-by-describe-images ec2.register-image-sriov-net-support-other-than-simple-rejected ec2.register-image-virtualization-type-outside-hvm-and-paravirtual-rejected ec2.register-image-nitrotpm-with-legacy-bios-boot-mode-rejected ec2.tpm-support-set-only-at-register-image-modify-rejected ec2.placement-group-tag-specification-for-another-resource-type-rejected ec2.network-acl-tag-specification-for-another-resource-type-rejected ec2.event-window-fifty-first-instance-tag-target-rejected ec2.event-window-tag-already-held-by-another-window-rejected ec2.event-window-targets-an-aws-prefixed-tag-key-it-cannot-create ec2.public-ipv4-pools-unissued-next-token-rejected ec2.cancel-spot-fleet-requests-over-100-ids-rejected-and-cancels-none
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.copy-image-to-a-zone-outside-its-regions-local-zones-rejected|_foreign_local_zone#6|AssertionError|raise AssertionError(f"none of the Regions {regions[:6]!r} lists a Local Zone")
Issue-Key: ec2.copy-image-naming-both-destination-zone-and-zone-id-rejected|run#13|AssertionError|assert by_name == ("InvalidRequest", _NOT_LOCAL.format(member="DestinationAvailabilityZone")), (
Issue-Key: ec2|AssociateRouteTable|Resource.AlreadyAssociated
Issue-Key: ec2.assign-private-ip-addresses-without-addresses-or-count-rejected|run#15|AssertionError|assert got == want, f"a request with no addresses and no count must be refused {want!r}; got {got!r}"
Issue-Key: ec2.assign-ipv6-addresses-without-address-or-count-rejected|run#17|AssertionError|assert (code, message) == ("InvalidParameterCombination", _EXACTLY_ONE), (
Issue-Key: ec2.assign-ipv6-addresses-with-both-explicit-address-and-count-rejected|run#17|AssertionError|assert got == ("InvalidParameterCombination", _ONE_FORM_ONLY), f"refusal was {got!r}"
Issue-Key: ec2.assign-private-ip-addresses-with-address-and-count-rejected-assigns-nothing|run#17|AssertionError|assert got == ("InvalidParameterCombination",
Issue-Key: ec2.attach-vpn-gateway-to-second-vpc-rejected-until-detached|run#13|AssertionError|assert (code, message) == (
Issue-Key: ec2.delete-key-pair-malformed-key-pair-id-rejected|run#8|AssertionError|assert got == ("InvalidParameterValue", _INVALID), (
Issue-Key: ec2|DeleteKeyPair|InvalidParameterCombination
Issue-Key: ec2.delete-key-pair-without-name-or-id-rejected|run#8|AssertionError|assert got == ("MissingParameter", _NO_IDENTIFIER_MESSAGE), (
Issue-Key: ec2.release-hosts-mixed-batch-releases-the-known-host-and-reports-the-unknown-one|run#12|AssertionError|assert failed == expected, f"Unsuccessful must name only the unknown id, got {failed!r}"
Issue-Key: ec2.register-image-sriov-net-support-simple-is-reported-by-describe-images|run#19|AssertionError|assert images[without].get("SriovNetSupport") == "simple", (
Issue-Key: ec2.register-image-sriov-net-support-other-than-simple-rejected|run#15|AssertionError|assert refusal == (_EXPECTED_CODE, _EXPECTED_MESSAGE), (
Issue-Key: ec2.register-image-virtualization-type-outside-hvm-and-paravirtual-rejected|run#21|AssertionError|assert got == ("InvalidParameterValue", "Invalid value 'xen' for virtualizationType."), (
Issue-Key: ec2.register-image-nitrotpm-with-legacy-bios-boot-mode-rejected|_refusal#15|AssertionError|raise AssertionError(f"RegisterImage was expected to be refused but returned {made!r}")
Issue-Key: ec2.tpm-support-set-only-at-register-image-modify-rejected|run#27|AssertionError|assert got == ("InvalidParameterCombination", "No attributes specified."), (
Issue-Key: ec2.placement-group-tag-specification-for-another-resource-type-rejected|run#7|AssertionError|assert (code, message) == (
Issue-Key: ec2.network-acl-tag-specification-for-another-resource-type-rejected|run#8|AssertionError|assert (code, message) == (
Issue-Key: ec2.event-window-fifty-first-instance-tag-target-rejected|_limit_named#9|AssertionError|assert match, f"expected the over-limit refusal naming its limit; got {got!r}"
Issue-Key: ec2.event-window-tag-already-held-by-another-window-rejected|_refused#10|AssertionError|raise AssertionError(f"expected a refusal, but the call was accepted: {accepted!r}")
Issue-Key: ec2.event-window-targets-an-aws-prefixed-tag-key-it-cannot-create|run#15|AssertionError|assert got == ("InvalidParameterValue",
Issue-Key: ec2.public-ipv4-pools-unissued-next-token-rejected|run#14|AssertionError|assert (code, message) == ("InvalidNextToken", f"Next token '{unissued}' is invalid"), (
Issue-Key: ec2.cancel-spot-fleet-requests-over-100-ids-rejected-and-cancels-none|run#14|AssertionError|assert (code, message) == (
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 5eb4691145a5b5c1041683c37df2dbe1c09d0fb6

# EC2 refusal and read-back fidelity across ten unrelated operations: wrong codes, reworded messages, no Local Zones, and lost members (10 causes)

> _Note: this issue was identified against the code base at commit `5eb4691145a5b5c1041683c37df2dbe1c09d0fb6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeAvailabilityZones

## Description
Ten net-new root causes in one service. They are separate operations that happen to share a shape of defect; each must be closed on its own.

Cause 1 of 10: DescribeAvailabilityZones advertises no Local Zone in any Region.
AWS: with AllAvailabilityZones/ZoneType, a Region that has Local Zones lists them (ZoneType 'local-zone', e.g. a us-west-2 lax zone), which is what makes CopyImage's DestinationAvailabilityZone and the local-zone refusals reachable.
Emulator: no Region lists one — 'none of the Regions [ap-northeast-1, ap-northeast-2, ap-northeast-3, ap-south-1, ap-southeast-1, ap-southeast-2] lists a Local Zone', and CopyImage then refuses a zone with "Invalid value 'us-west-2d' for destinationAvailabilityZone. The new AMI is placed in a Local Zone only, and this Region has no Local Zone".
Fix: the zone catalog behind DescribeAvailabilityZones.
Traces: ec2.copy-image-to-a-zone-outside-its-regions-local-zones-rejected, ec2.copy-image-naming-both-destination-zone-and-zone-id-rejected.

Cause 2 of 10: AssociateRouteTable is not idempotent for an unchanged subnet association.
AWS: associating the SAME route table with a subnet it is already associated with returns the existing AssociationId (200).
Emulator: ('Resource.AlreadyAssociated', 'resource subnet-... is already associated with route table rtb-...').
Fix: the AssociateRouteTable handler's existing-association branch.
Traces: ec2.associate-route-table-same-table-again-for-subnet-returns-existing-association.

Cause 3 of 10: Assign{Ipv6,PrivateIp}Addresses parameter-combination refusals are reworded.
AWS: a request with neither addresses nor a count is refused ('InvalidParameter', 'One of privateIpAddressSet or privateIpAddressCount or ipv4PrefixSet or ipv4PrefixCount must be specified.'); the both-given forms are refused with AWS's own InvalidParameterCombination text, not the emulator's.
Emulator: ('MissingParameter', "Either 'privateIpAddresses' or 'secondaryPrivateIpAddressCount' must be specified"), ('MissingParameter', "Either 'ipv6Addresses' or 'ipv6AddressCount' must be specified"), ('InvalidParameterCombination', 'You cannot specify both ipv6Addresses and ipv6AddressCount'), ('InvalidParameterCombination', 'The parameter privateIpAddress cannot be used with the parameter secondaryPrivateIpAddressCount').
Fix: the validation of AssignIpv6Addresses / AssignPrivateIpAddresses.
Traces: ec2.assign-private-ip-addresses-without-addresses-or-count-rejected, ec2.assign-ipv6-addresses-without-address-or-count-rejected, ec2.assign-ipv6-addresses-with-both-explicit-address-and-count-rejected, ec2.assign-private-ip-addresses-with-address-and-count-rejected-assigns-nothing.

Cause 4 of 10: AttachVpnGateway to a second VPC is refused as Resource.AlreadyAssociated.
AWS: a VPN gateway already attached to a VPC is refused with the attachment-limit/invalid-state refusal for that resource, not an association conflict.
Emulator: ('Resource.AlreadyAssociated', "The vpnGateway 'vgw-...' is already attached to the vpc 'vpc-...'").
Fix: the AttachVpnGateway validation.
Traces: ec2.attach-vpn-gateway-to-second-vpc-rejected-until-detached.

Cause 5 of 10: DeleteKeyPair identifier handling.
AWS: a malformed KeyPairId is refused as a malformed id; a request naming a KeyName and a KeyPairId of different pairs is refused as an invalid parameter combination; a request naming neither is refused as a missing parameter. The pair must survive every one of those refusals.
Emulator: those three forms diverge, per the checks below.
Fix: the DeleteKeyPair handler's identifier validation.
Traces: ec2.delete-key-pair-malformed-key-pair-id-rejected, ec2.delete-key-pair-name-and-id-of-different-pairs, ec2.delete-key-pair-without-name-or-id-rejected.

Cause 6 of 10: ReleaseHosts reports a malformed host id as a failure of the known host.
AWS: Unsuccessful names only the id it could not release, with that id's own error; a malformed id is reported once, against itself.
Emulator: Unsuccessful is [('h-1a2b3c4d', 'Client.InvalidHostID.Malformed', "The specified Dedicated host IDs ['h-1a2b3c4d'] are not valid.")] — the message carries the whole requested list instead of the one id.
Fix: the per-id error construction in ReleaseHosts.
Traces: ec2.release-hosts-mixed-batch-releases-the-known-host-and-reports-the-unknown-one.

Cause 7 of 10: RegisterImage attribute handling.
AWS: an HVM image registered with SriovNetSupport='simple' reports SriovNetSupport 'simple' from DescribeImages; a virtualization type outside hvm|paravirtual, a non-'simple' SriovNetSupport and NitroTpmSupport with legacy-BIOS boot are refused with AWS's wording, and TpmSupport is settable only at RegisterImage.
Emulator: the read-back reports None ('HVM image registered without SriovNetSupport reports None') and the refusals carry the emulator's own text, e.g. ('InvalidParameterValue', 'Value (xen) for parameter virtualizationType is invalid. Valid values: hvm | paravirtual').
Fix: the RegisterImage handler, its validation and the image state/serializer.
Traces: ec2.register-image-sriov-net-support-simple-is-reported-by-describe-images, ec2.register-image-sriov-net-support-other-than-simple-rejected, ec2.register-image-virtualization-type-outside-hvm-and-paravirtual-rejected, ec2.register-image-nitrotpm-with-legacy-bios-boot-mode-rejected, ec2.tpm-support-set-only-at-register-image-modify-rejected.

Cause 8 of 10: TagSpecification resource-type refusals are reworded.
AWS: a TagSpecification whose ResourceType is not the one the operation creates is refused with AWS's text for that operation; the emulator substitutes its own template "'<type>' is not a valid resource type for tagging on <Operation>".
Emulator: ('InvalidParameterValue', "'instance' is not a valid resource type for tagging on CreatePlacementGroup"), and the same template on CreateNetworkAcl.
Fix: the tag-specification validation shared by those create handlers.
Traces: ec2.placement-group-tag-specification-for-another-resource-type-rejected, ec2.network-acl-tag-specification-for-another-resource-type-rejected.

Cause 9 of 10: instance-event-window refusals.
AWS: a target tag set past the fifty-tag limit, a tag already held by another window, and an aws:-prefixed tag key are each refused with AWS's wording naming the limit/the owning window.
Emulator: ('InvalidParameterValue', 'InstanceTags carries 100 tags, above the maximum of 50'); the tag-already-held form is ACCEPTED (200, the window is created in state 'associating'); and the aws:-prefix refusal reads ("Tag key 'aws:cloudformation:stack-name' is invalid: the 'aws:' prefix is reserved").
Fix: the CreateInstanceEventWindow / AssociateInstanceEventWindow validation and state.
Traces: ec2.event-window-fifty-first-instance-tag-target-rejected, ec2.event-window-tag-already-held-by-another-window-rejected, ec2.event-window-targets-an-aws-prefixed-tag-key-it-cannot-create.

Cause 10 of 10: unissued pagination tokens and batch-size refusals.
AWS: DescribePublicIpv4Pools with a NextToken it never issued is refused with the InvalidPaginationToken message AWS words for it, and CancelSpotFleetRequests over the 100-id maximum is refused with AWS's message naming the limit.
Emulator: ('InvalidPaginationToken', 'The passed pagination token is invalid') and an InvalidParameterValue message of 61 characters ending 'SpotFleetRequestIds carries 101 ids, above the maximum of 100'.
Fix: the pagination-token validation and the batch-size validation of those handlers.
Traces: ec2.public-ipv4-pools-unissued-next-token-rejected, ec2.cancel-spot-fleet-requests-over-100-ids-rejected-and-cancels-none.

## Evidence
Expected (AWS) vs Actual (emulator), per cause:
1) a Region lists ZoneType 'local-zone' zones vs 'none of the Regions [...] lists a Local Zone'; CopyImage: "Invalid value 'us-west-2d' for destinationAvailabilityZone. The new AMI is placed in a Local Zone only, and this Region has no Local Zone".
2) existing AssociationId returned vs ('Resource.AlreadyAssociated', 'resource subnet-... is already associated with route table rtb-...').
3) ('InvalidParameter', 'One of privateIpAddressSet or privateIpAddressCount or ipv4PrefixSet or ipv4PrefixCount must be specified.') vs ('MissingParameter', "Either 'privateIpAddresses' or 'secondaryPrivateIpAddressCount' must be specified"); likewise the ipv6 and both-given forms.
4) ('Resource.AlreadyAssociated', "The vpnGateway 'vgw-...' is already attached to the vpc 'vpc-...'").
5) DeleteKeyPair malformed-id / name+id / neither forms diverge.
6) Unsuccessful [('h-1a2b3c4d', 'Client.InvalidHostID.Malformed', "The specified Dedicated host IDs ['h-1a2b3c4d'] are not valid.")].
7) 'HVM image registered without SriovNetSupport reports None'; ('InvalidParameterValue', 'Value (xen) for parameter virtualizationType is invalid. Valid values: hvm | paravirtual').
8) ('InvalidParameterValue', "'instance' is not a valid resource type for tagging on CreatePlacementGroup").
9) ('InvalidParameterValue', 'InstanceTags carries 100 tags, above the maximum of 50'); the duplicate-tag window is created (200, State 'associating'); ("Tag key 'aws:cloudformation:stack-name' is invalid: the 'aws:' prefix is reserved").
10) ('InvalidPaginationToken', 'The passed pagination token is invalid'); 101 ids answered InvalidParameterValue with a 61-character message ending 'SpotFleetRequestIds carries 101 ids, above the maximum of 100'.

## Steps to Reproduce
1) DescribeAvailabilityZones(AllAvailabilityZones=True) per Region and look for ZoneType 'local-zone'; then CopyImage with DestinationAvailabilityZone.
2) AssociateRouteTable(SubnetId=s, RouteTableId=rt) twice with the same pair.
3) AssignPrivateIpAddresses / AssignIpv6Addresses with neither addresses nor count, and with both.
4) AttachVpnGateway(vgw, vpcA) then AttachVpnGateway(vgw, vpcB).
5) DeleteKeyPair with a malformed KeyPairId; with a KeyName and a KeyPairId of different pairs; with neither.
6) ReleaseHosts(HostIds=[<known>, 'h-1a2b3c4d']).
7) RegisterImage(VirtualizationType='hvm', SriovNetSupport='simple') then DescribeImages; RegisterImage with VirtualizationType='xen'.
8) CreatePlacementGroup with TagSpecifications ResourceType 'instance'.
9) CreateInstanceEventWindow with 100 target InstanceTags; with a tag already targeted by another window; with an aws:-prefixed tag key.
10) DescribePublicIpv4Pools(NextToken='<never issued>'); CancelSpotFleetRequests with 101 ids.
