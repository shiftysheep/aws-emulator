Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.allocate-address-from-an-unknown-public-ipv4-pool-rejected ec2.allocate-address-recovering-an-address-still-held-rejected ec2.associate-default-security-group-with-second-vpc-rejected ec2.associate-route-table-gateway-edge-already-associated-rejected ec2.associate-route-table-subnet-already-explicitly-associated-rejected ec2.create-volume-key-with-encryption-off-rejected ec2.create-volume-naming-both-zone-and-zone-id-rejected ec2.create-key-pair-non-ascii-name-rejected ec2.copy-image-from-another-partition-rejected ec2.create-vpn-gateway-asn-above-the-16-bit-private-range-rejected
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.allocate-address-from-an-unknown-public-ipv4-pool-rejected|run#6|AssertionError|assert code_msg == want, f"expected {want!r}, got {code_msg!r}"
Issue-Key: ec2.allocate-address-recovering-an-address-still-held-rejected|run#10|AssertionError|assert got == want, f"recovering a held address: expected {want!r}, got {got!r}"
Issue-Key: ec2.associate-default-security-group-with-second-vpc-rejected|run#17|AssertionError|assert refused == expected, f"associating the default group gave {refused!r}, expected {expected!r}"
Issue-Key: ec2.associate-route-table-gateway-edge-already-associated-rejected|run#20|AssertionError|assert got == want, f"a second edge association answered {got!r}, expected {want!r}"
Issue-Key: ec2.associate-route-table-subnet-already-explicitly-associated-rejected|run#20|AssertionError|assert got == want, f"a second explicit association answered {got!r}, expected {want!r}"
Issue-Key: ec2.create-volume-key-with-encryption-off-rejected|run#18|AssertionError|assert got == _REFUSAL, f"CreateVolume with the key and Encrypted false answered {got!r}, expected {_REFUSAL!r}"
Issue-Key: ec2.create-volume-naming-both-zone-and-zone-id-rejected|run#14|AssertionError|assert got == _REFUSAL, f"CreateVolume naming both the zone and its id answered {got!r}, expected {_REFUSAL!r}"
Issue-Key: ec2.create-key-pair-non-ascii-name-rejected|run#13|AssertionError|assert got == want, f"a non-ASCII KeyName answered {got!r}, expected {want!r}"
Issue-Key: ec2.copy-image-from-another-partition-rejected|run#6|AssertionError|assert near == want_near, f"same-partition source: expected {want_near!r}, got {near!r}"
Issue-Key: ec2.create-vpn-gateway-asn-above-the-16-bit-private-range-rejected|run#8|AssertionError|assert got == want, f"AmazonSideAsn {bad}: expected {want!r}, got {got!r}"
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: b91142594913d8e04ce2e8be24933c2f36e81eaf

# EC2 refusals answer the wrong error code or message text on ten operations (10 causes)

> _Note: this issue was identified against the code base at commit `b91142594913d8e04ce2e8be24933c2f36e81eaf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AllocateAddress

## Description
Ten net-new root causes, all in the ec2 service: the operation is refused, but with an error code and/or message that is not the one AWS words for that refusal class. Each message below is given as its fixed text plus the variable parts taken from the request or emulator state (ids, addresses, names, values); no recorded id is part of the requirement. The EC2 Smithy model declares no operation errors (ec2Query refusal codes/messages are recorded behavior), so the authority for each is the replayed recording. The open issue 20261117T185234Z-ec2-10-net-new-refusal-message-causes-associatesubnetcidrblock.md bundles a different set of operations; none of the checks below is listed under it.

Cause 1 of 10: AllocateAddress from an unknown public IPv4 pool.
AWS: code InvalidPublicIpv4Pool.NotFound, message "The pool ID '<pool-id>' does not exist." (<pool-id> is the request's PublicIpv4Pool).
Emulator: code InvalidParameterValue, message "Invalid value '<pool-id>' for publicIpv4Pool. No address pool of this account has an address to allocate".
Why: a client that branches on InvalidPublicIpv4Pool.NotFound (to create/locate the pool) never takes that branch and treats the call as a bad-parameter bug.
Fix: AllocateAddress handler's pool lookup/refusal path.
Traces: ec2.allocate-address-from-an-unknown-public-ipv4-pool-rejected.

Cause 2 of 10: AllocateAddress recovering an address that is still held.
AWS: code InvalidAddress.NotFound, message "The Elastic IP address '<ip>' does not exist or is not available." (<ip> from the request's Address).
Emulator: code InvalidIPAddress.InUse, message 'Address <ip> is in use.'
Why: retry logic keyed on InvalidAddress.NotFound (address not recoverable) sees an unknown code and may retry forever on an in-use classification AWS does not emit here.
Fix: AllocateAddress handler's address-recovery branch.
Traces: ec2.allocate-address-recovering-an-address-still-held-rejected.

Cause 3 of 10: AssociateSecurityGroupVpc with a default security group.
AWS: code InvalidParameterValue, message 'Security Group VPC association functionality is not supported for a default or legacy security group.'
Emulator: code OperationNotPermitted, message "The security group '<sg-id>' is a default security group, which cannot be associated with another VPC".
Why: the client sees a permission-flavoured code for a parameter-validation refusal and cannot distinguish it from an authorization failure.
Fix: the security-group/VPC association handler's validation.
Traces: ec2.associate-default-security-group-with-second-vpc-rejected.

Cause 4 of 10: AssociateRouteTable on a gateway (edge) already associated.
AWS: code Resource.AlreadyAssociated, message 'the specified association for route table <route-table-id> conflicts with an existing association' (<route-table-id> from the request).
Emulator: code Resource.AlreadyAssociated, message 'resource <igw-id> is already associated with route table <rtb-id>'.
Why: callers that match on the message to tell a conflicting association from other AlreadyAssociated cases mis-route the error.
Fix: AssociateRouteTable handler's conflict refusal message.
Traces: ec2.associate-route-table-gateway-edge-already-associated-rejected.

Cause 5 of 10: AssociateRouteTable for a subnet already explicitly associated — same message template as cause 4, subnet variant.
AWS: code Resource.AlreadyAssociated, message 'the specified association for route table <route-table-id> conflicts with an existing association'.
Emulator: 'resource <subnet-id> is already associated with route table <rtb-id>'.
Why: as cause 4.
Fix: AssociateRouteTable handler's conflict refusal message (subnet path).
Traces: ec2.associate-route-table-subnet-already-explicitly-associated-rejected.

Cause 6 of 10: CreateVolume naming KmsKeyId with Encrypted unset.
AWS: code InvalidParameterDependency, message 'The parameter [KmsKeyId] requires the parameter Encrypted to be set.' — the member name is bracketed.
Emulator: 'The parameter KmsKeyId requires the parameter Encrypted to be set.' (no brackets).
Why: message-matching clients and fidelity tests keyed on AWS's bracketed form do not match.
Fix: CreateVolume validation's InvalidParameterDependency text.
Traces: ec2.create-volume-key-with-encryption-off-rejected.

Cause 7 of 10: CreateVolume naming both AvailabilityZone and AvailabilityZoneId.
AWS: code InvalidParameterCombination, message "AvailabilityZone and AvailabilityZoneId can't be used together. Specify only one of these parameters."
Emulator: 'Either availabilityZone or availabilityZoneId may be specified, not both'.
Why: as above; the wording is a requirement of the error class.
Fix: CreateVolume validation (Smithy: CreateVolumeRequest has both AvailabilityZone and AvailabilityZoneId members).
Traces: ec2.create-volume-naming-both-zone-and-zone-id-rejected.

Cause 8 of 10: CreateKeyPair with a non-ASCII KeyName.
AWS: code InvalidParameterValue, message 'Value for parameter KeyName is invalid. Character sets beyond ASCII are not supported.' — the value is NOT echoed and the member is spelled KeyName.
Emulator: 'Value (<key-name>) for parameter keyName is invalid. Character sets beyond ASCII are not supported.'
Why: the echoed value and the lower-cased member name make the message differ from AWS's fixed text for this class.
Fix: CreateKeyPair validation's message construction.
Traces: ec2.create-key-pair-non-ascii-name-rejected.

Cause 9 of 10: CopyImage from a source AMI in another partition/region.
AWS: code InvalidRequest, message 'Source AMI <ami-id> not found in region <region>' (<ami-id> from SourceImageId, <region> from SourceRegion).
Emulator: code InvalidAMIID.NotFound, message "The image id '[<ami-id>]' does not exist".
Why: a client distinguishing a cross-region source problem (InvalidRequest) from a missing local AMI (InvalidAMIID.NotFound) takes the wrong branch, and the bracketed id form is not AWS's.
Fix: CopyImage handler's source resolution/refusal path.
Traces: ec2.copy-image-from-another-partition-rejected.

Cause 10 of 10: CreateVpnGateway with an AmazonSideAsn outside the 16-bit private range.
AWS: code InvalidParameterValue, message 'Value (<asn>) for parameter amazonSideAsn is invalid.' — nothing follows.
Emulator: appends ' The range is 64512 to 65534 for 16-bit ASNs and 4200000000 to 4294967294 for 32-bit ASNs.'
Why: the extra sentence makes the message differ from AWS's text for this refusal.
Fix: CreateVpnGateway validation's message.
Traces: ec2.create-vpn-gateway-asn-above-the-16-bit-private-range-rejected.

## Evidence
Replayed assertions (expected = AWS recording, got = emulator):
- AllocateAddress: expected ('InvalidPublicIpv4Pool.NotFound', "The pool ID '<pool-id>' does not exist."), got ('InvalidParameterValue', "Invalid value '<pool-id>' for publicIpv4Pool. No address pool of this account has an address to allocate").
- AllocateAddress recovery: expected ('InvalidAddress.NotFound', "The Elastic IP address '<ip>' does not exist or is not available."), got ('InvalidIPAddress.InUse', 'Address <ip> is in use.').
- Default SG association: got ('OperationNotPermitted', "The security group '<sg-id>' is a default security group, which cannot be associated with another VPC"), expected ('InvalidParameterValue', 'Security Group VPC association functionality is not supported for a default or legacy security group.').
- AssociateRouteTable (edge and subnet): got 'resource <id> is already associated with route table <rtb-id>', expected 'the specified association for route table <route-table-id> conflicts with an existing association'.
- CreateVolume: got 'The parameter KmsKeyId requires the parameter Encrypted to be set.', expected 'The parameter [KmsKeyId] requires the parameter Encrypted to be set.'; got 'Either availabilityZone or availabilityZoneId may be specified, not both', expected "AvailabilityZone and AvailabilityZoneId can't be used together. Specify only one of these parameters.".
- CreateKeyPair: got 'Value (<name>) for parameter keyName is invalid. Character sets beyond ASCII are not supported.', expected 'Value for parameter KeyName is invalid. Character sets beyond ASCII are not supported.'.
- CopyImage: got ('InvalidAMIID.NotFound', "The image id '[<ami-id>]' does not exist"), expected ('InvalidRequest', 'Source AMI <ami-id> not found in region <region>').
- CreateVpnGateway: got 'Value (65535) for parameter amazonSideAsn is invalid. The range is 64512 to 65534 for 16-bit ASNs and 4200000000 to 4294967294 for 32-bit ASNs.', expected 'Value (65535) for parameter amazonSideAsn is invalid.'.

## Steps to Reproduce
For each cause, issue the named call against the emulator and compare (Error.Code, Error.Message) with the AWS text quoted above:
1. AllocateAddress(PublicIpv4Pool='ipv4pool-ec2-<unknown>'), and AllocateAddress(Address=<an address still allocated>).
2. AssociateSecurityGroupVpc with the VPC's default security group.
3. AssociateRouteTable twice for the same gateway, then twice for the same subnet.
4. CreateVolume(KmsKeyId=<key>, Encrypted omitted) and CreateVolume(AvailabilityZone='us-west-2a', AvailabilityZoneId='usw2-az1').
5. CreateKeyPair(KeyName='name-with-é').
6. CopyImage(SourceRegion='us-west-2', SourceImageId='ami-1a2b3c4d').
7. CreateVpnGateway(Type='ipsec.1', AmazonSideAsn=65535).
