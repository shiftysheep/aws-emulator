Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.register-image-sriov-net-support-other-than-simple-rejected ec2.register-image-virtualization-type-outside-hvm-and-paravirtual-rejected ec2.interface-vpc-endpoint-with-route-table-ids-rejected ec2.import-snapshot-qcow2-disk-format-rejected ec2.vpn-gateway-amazon-side-asn-outside-private-range-rejected ec2.vpn-connection-reserved-tunnel-inside-cidr-rejected ec2.security-group-name-over-255-characters-or-sg-prefix-rejected ec2.security-group-numbered-protocol-ignores-ports-so-a-second-range-is-rejected-as-duplicate ec2.network-acl-association-with-acl-of-another-vpc-rejected ec2.gateway-endpoint-naming-another-vpcs-route-table-rejected
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.interface-vpc-endpoint-with-route-table-ids-rejected|run#18|AssertionError|assert got == expected, f"interface endpoint with a route table: expected {expected!r}, got {got!r}"
Issue-Key: ec2.import-snapshot-qcow2-disk-format-rejected|run#14|AssertionError|assert (code, message) == (
Issue-Key: ec2.vpn-gateway-amazon-side-asn-outside-private-range-rejected|run#3|AssertionError|assert (code, message) == want, (
Issue-Key: ec2.vpn-connection-reserved-tunnel-inside-cidr-rejected|run#11|AssertionError|assert got == expected, f"a reserved inside CIDR answered {got!r}, expected {expected!r}"
Issue-Key: ec2.security-group-name-over-255-characters-or-sg-prefix-rejected|run#19|AssertionError|assert got == (
Issue-Key: ec2.security-group-numbered-protocol-ignores-ports-so-a-second-range-is-rejected-as-duplicate|run#19|AssertionError|assert got == want, f"a second GRE range from the same source must be refused {want!r}, got {got!r}"
Issue-Key: ec2.network-acl-association-with-acl-of-another-vpc-rejected|run#17|AssertionError|assert (code, message) == (
Issue-Key: ec2.gateway-endpoint-naming-another-vpcs-route-table-rejected|run#11|AssertionError|assert got == ("InvalidParameter", f"{tables['other']} is not in {vpcs['home']}"), (
Issue-Related: 20261218T114440Z-ec2-refusal-and-read-back-fidelity-across-ten.md
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: ff42e7579fdc8ba24403fdeefa377100f38698a1

# ec2 — 10 causes: refusal messages on RegisterImage, ImportSnapshot, CreateVpnGateway, CreateVpcEndpoint and six more operations do not match AWS's wording

> _Note: this issue was identified against the code base at commit `ff42e7579fdc8ba24403fdeefa377100f38698a1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RegisterImage

## Description
Ten net-new root causes, all of the same shape: the emulator refuses with the right HTTP status and (mostly) the right error code, but the message text is not the message AWS words for that error class. The message is a requirement: fixed text verbatim, variable parts (names, ids, values, limits, member names) taken from the request and state. Each cause below names the fixed text and the variable parts. Open issues 20261117T185234Z-ec2-10-net-new-refusal-message-causes-associatesubnetcidrblock.md and 20261218T114440Z-ec2-refusal-and-read-back-fidelity-across-ten.md cover other operations; none of them covers these ten.

Cause 1 of 10: RegisterImage SriovNetSupport.
AWS: Smithy — RegisterImage.SriovNetSupport is an untyped String, so the allowed-value rule is documented prose: the only accepted value is `simple`. AWS refuses any other with InvalidParameterValue and the message "Invalid value '<value>' for sriovNetSupport." — fixed text "Invalid value '" / "' for sriovNetSupport."; variable part is the rejected value from the request.
Emulator: InvalidParameterValue with "Value (enabled) for parameter sriovNetSupport is invalid. Valid value: simple".
Why: a client that matches on the documented message (or parses the quoted member name) does not recognise the refusal.
Fix: the RegisterImage handler's validation/refusal text.
Checks: ec2.register-image-sriov-net-support-other-than-simple-rejected.
Also in this cause: an HVM image registered WITHOUT SriovNetSupport reads back SriovNetSupport=None instead of the value AWS reports (ec2.register-image-sriov-net-support-simple-is-reported-by-describe-images is OWNED elsewhere and is not claimed here).

Cause 2 of 10: RegisterImage VirtualizationType.
AWS: recorded behavior only — AWS refuses a VirtualizationType outside {hvm, paravirtual}; the suite's recorded refusal is the requirement.
Emulator: InvalidParameterValue "Value (xen) for parameter virtualizationType is invalid. Valid values: hvm | paravirtual" — the emulator's own template, not AWS's.
Why: message-matching clients and docs-driven tooling mis-read the refusal.
Fix: RegisterImage validation/refusal text.
Checks: ec2.register-image-virtualization-type-outside-hvm-and-paravirtual-rejected.

Cause 3 of 10: CreateVpcEndpoint RouteTableIds on an Interface endpoint.
AWS: refuses with InvalidParameter and the message "Route table IDs are only supported for Gateway type VPC Endpoint." (fixed text; no variable parts).
Emulator: InvalidParameter "Route Table IDs are only supported for Gateway type VPC Endpoints." — capitalisation of "Route table" and a pluralised "Endpoints".
Why: a byte-for-byte message assertion fails; the text is part of the contract.
Fix: CreateVpcEndpoint validation message.
Checks: ec2.interface-vpc-endpoint-with-route-table-ids-rejected.

Cause 4 of 10: ImportSnapshot DiskContainer.Format.
AWS: recorded behavior only — AWS refuses an unsupported disk format with its own InvalidParameterValue wording naming the format and the supported set.
Emulator: InvalidParameterValue "Invalid value 'QCOW2' for format. Valid values: VHD | VMDK | RAW" — the emulator's template.
Why: clients keying on AWS's text cannot classify the refusal.
Fix: ImportSnapshot validation message.
Checks: ec2.import-snapshot-qcow2-disk-format-rejected.

Cause 5 of 10: CreateVpnGateway AmazonSideAsn.
AWS: Smithy — CreateVpnGateway.AmazonSideAsn is a Long with no range trait, so the private-ASN rule is enforced at runtime; AWS refuses with InvalidParameterValue and the message "Value (<asn>) for parameter amazonSideAsn is invalid." — fixed text "Value (" / ") for parameter amazonSideAsn is invalid.", variable part the ASN from the request. AWS does NOT append the allowed ranges.
Emulator: appends " The range is 64512 to 65534 for 16-bit ASNs and 4200000000 to 4294967294 for 32-bit ASNs."
Why: the extra sentence makes exact-message matching fail.
Fix: CreateVpnGateway validation message.
Checks: ec2.vpn-gateway-amazon-side-asn-outside-private-range-rejected.

Cause 6 of 10: CreateVpnConnection reserved TunnelInsideCidr.
AWS: InvalidParameterValue, message "Value (<cidr>) for parameter TunnelInsideCidr is invalid." — note AWS capitalises the member as TunnelInsideCidr and adds no explanation; variable part is the CIDR from the request.
Emulator: "Value (169.254.169.252/30) for parameter tunnelInsideCidr is invalid. Expected: a size /30 CIDR block from the 169.254.0.0/16 range that is not reserved." — lower-cased member name plus an invented explanatory clause.
Why: wrong member-name casing and extra text break clients that parse the member out of the message.
Fix: CreateVpnConnection tunnel-option validation message.
Checks: ec2.vpn-connection-reserved-tunnel-inside-cidr-rejected.

Cause 7 of 10: CreateSecurityGroup GroupName length.
AWS: refuses a GroupName over 255 characters with InvalidParameterValue and AWS's own length wording; the emulator's variant is not it.
Emulator: "Value (<name>) for parameter groupName is invalid. Group name accepts at most 255 characters" (and a parallel invented text for the sg- prefix rule).
Why: the refusal is unrecognisable to a client matching AWS's message.
Fix: CreateSecurityGroup validation messages (name length and sg- prefix).
Checks: ec2.security-group-name-over-255-characters-or-sg-prefix-rejected.

Cause 8 of 10: AuthorizeSecurityGroupIngress duplicate rule text for a numbered protocol.
AWS: InvalidPermission.Duplicate with the message 'the specified rule "peer: <cidr>, protocol: <n>, ALLOW" already exists' — the fixed text includes the literal "protocol: " label before the numeric protocol; variable parts are the peer CIDR and protocol number from the request.
Emulator: omits the label — 'the specified rule "peer: 198.51.100.0/24, 47, ALLOW" already exists'.
Why: a client reading the rule description out of the message loses the protocol label; the duplicate-detection semantics (ports ignored for numbered protocols) are also what this check pins.
Fix: the security-group rule serializer that renders a rule into the duplicate message.
Checks: ec2.security-group-numbered-protocol-ignores-ports-so-a-second-range-is-rejected-as-duplicate.

Cause 9 of 10: associating a network ACL of another VPC.
AWS: refuses the cross-VPC association with AWS's own code and message; recorded behavior only.
Emulator: InvalidParameterValue "network acl acl-... and subnet subnet-... belong to different networks" — the emulator's own phrasing (variable parts are the ACL id and subnet id from the request).
Why: wrong text for a cross-network refusal clients routinely match.
Fix: the ReplaceNetworkAclAssociation/AssociateNetworkAcl validation message.
Checks: ec2.network-acl-association-with-acl-of-another-vpc-rejected.

Cause 10 of 10: Gateway VPC endpoint naming another VPC's route table.
AWS: refuses with AWS's own cross-network message; recorded behavior only.
Emulator: InvalidParameterValue "route table rtb-... and VPC vpc-... belong to different networks".
Why: same as cause 9 — a client cannot distinguish this refusal from a generic parameter error.
Fix: CreateVpcEndpoint route-table validation message.
Checks: ec2.gateway-endpoint-naming-another-vpcs-route-table-rejected.

## Evidence
Replay excerpts (expected = AWS, got = emulator):
- register-image-sriov-net-support-other-than-simple-rejected: SriovNetSupport='enabled' refused with ('InvalidParameterValue', 'Value (enabled) for parameter sriovNetSupport is invalid. Valid value: simple'), expected ('InvalidParameterValue', "Invalid value 'enabled' for sriovNetSupport.")
- register-image-virtualization-type-outside-hvm-and-paravirtual-rejected: answered ('InvalidParameterValue', 'Value (xen) for parameter virtualizationType is invalid. Valid values: hvm | paravirtual')
- interface-vpc-endpoint-with-route-table-ids-rejected: expected ('InvalidParameter', 'Route table IDs are only supported for Gateway type VPC Endpoint.'), got ('InvalidParameter', 'Route Table IDs are only supported for Gateway type VPC Endpoints.')
- import-snapshot-qcow2-disk-format-rejected: answered 'InvalidParameterValue': "Invalid value 'QCOW2' for format. Valid values: VHD | VMDK | RAW"
- vpn-gateway-amazon-side-asn-outside-private-range-rejected: expected ('InvalidParameterValue', 'Value (65535) for parameter amazonSideAsn is invalid.'), got ('InvalidParameterValue', 'Value (65535) for parameter amazonSideAsn is invalid. The range is 64512 to 65534 for 16-bit ASNs and 4200000000 to 4294967294 for 32-bit ASNs.')
- vpn-connection-reserved-tunnel-inside-cidr-rejected: answered ('InvalidParameterValue', 'Value (169.254.169.252/30) for parameter tunnelInsideCidr is invalid. Expected: a size /30 CIDR block from the 169.254.0.0/16 range that is not reserved.'), expected ('InvalidParameterValue', 'Value (169.254.169.252/30) for parameter TunnelInsideCidr is invalid.')
- security-group-name-over-255-characters-or-sg-prefix-rejected: refused with ('InvalidParameterValue', 'Value (<256-char name>) for parameter groupName is invalid. Group name accepts at most 255 characters')
- security-group-numbered-protocol-...-duplicate: expected ('InvalidPermission.Duplicate', 'the specified rule "peer: 198.51.100.0/24, protocol: 47, ALLOW" already exists'), got ('InvalidPermission.Duplicate', 'the specified rule "peer: 198.51.100.0/24, 47, ALLOW" already exists')
- network-acl-association-with-acl-of-another-vpc-rejected: answered 'InvalidParameterValue' 'network acl acl-000000000000000a1 and subnet subnet-000000000000000a2 belong to different networks'
- gateway-endpoint-naming-another-vpcs-route-table-rejected: answered ('InvalidParameterValue', 'route table rtb-000000000000000b2 and VPC vpc-0000000000000008f belong to different networks')

## Steps to Reproduce
Boot the emulator and replay the behavioral suite; the ten checks listed in trace_ids each issue one EC2 request that AWS refuses and assert the refusal's code and message. Each fails on the message text while the status and (for causes 1-4, 7-10) the code already match.
