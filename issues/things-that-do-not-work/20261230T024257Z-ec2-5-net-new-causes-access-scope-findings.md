Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.access-scope-analysis-finds-only-paths-security-groups-admit ec2.ena-express-modify-without-a-supporting-attachment-rejected ec2.export-image-disk-format-outside-vhd-vmdk-raw-rejected ec2.network-interface-connection-tracking-timeout-out-of-range-rejected ec2.nfwr-workload-instance-default-route-resolves-dmz-attachment ec2.run-instances-enclave-options-rejected-on-unsupported-type ec2.tgwc-attachment-second-route-table-association-rejected ec2.tgwc-attachments-associate-propagate-and-route-both-vpcs ec2.tgwc-unpropagated-route-table-blocked-from-return-route ec2.transit-gateway-connect-fifth-peer-rejected
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.access-scope-analysis-finds-only-paths-security-groups-admit|run#23|AssertionError|assert paths == want, (
Issue-Key: ec2.ena-express-modify-without-a-supporting-attachment-rejected|_refusal#30|AssertionError|raise AssertionError(f"the modify was expected to be refused, but AWS answered {answer!r}")
Issue-Key: ec2.export-image-disk-format-outside-vhd-vmdk-raw-rejected|run#10|AssertionError|assert got == format_refusal, f"DiskImageFormat {fmt!r} answered {got!r}, expected the format refusal"
Issue-Key: ec2.network-interface-connection-tracking-timeout-out-of-range-rejected|run#15|AssertionError|assert got == (
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 0da5ee3097a0158f8b7f642fe10b10cacb311e5a

# ec2: 5 net-new causes — access-scope findings carry no admitted port ranges, ENA Express modify accepted on an unsupporting attachment, and two refusal messages are the emulator's own wording

> _Note: this issue was identified against the code base at commit `0da5ee3097a0158f8b7f642fe10b10cacb311e5a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetNetworkInsightsAccessScopeAnalysisFindings

## Description
Five net-new root causes found replaying the behavioral suite against the ec2 emulator. Each is independent; all five must be closed before this issue is submitted.

Cause 1 of 5: an access-scope analysis finding carries no admitted destination port ranges (and does not demonstrably restrict the path set to what security groups admit).
AWS: Smithy: GetNetworkInsightsAccessScopeAnalysisFindings returns AnalysisFindings of AccessScopeAnalysisFinding, whose FindingComponents (PathComponentList) describe each hop; a hop's InboundHeader carries DestinationPortRanges. For a scope whose source is an interface in group A and whose destinations are one interface in a group that admits A on TCP 443 and one interface in a group with no inbound rule, AWS reports exactly ONE finding — source = the client interface, last component = the admitted interface — and that last component's InboundHeader.DestinationPortRanges names the admitting rule's range (From/To = the rule's FromPort/ToPort, i.e. 443/443 for this scope). The interface whose group admits nothing yields no finding at all. After an identical rule is authorized on the second group, a re-run reports both paths, each with the same port range. Values (interface ids, the port number) come from the request and state; the rule is: one finding per path a security group actually admits, each last component carrying that rule's destination port ranges.
Emulator: the first analysis returns one finding whose last component carries NO InboundHeader.DestinationPortRanges at all — the replay read paths (source, destination, ports) as [('eni-0000002cf3247a248', 'eni-0000002cf325e63a0', [])] where the expected tuple is (client-eni, admitted-eni, [(443, 443)]). Since the emulator's destination id cannot be matched back to a role from the report alone, either the port ranges are missing from an otherwise correct path, or the reported path is the interface whose group admits nothing; in both readings the finding does not express the security-group rule that produced it.
Why: a client using Network Access Analyzer to prove which ports a scope exposes reads an empty DestinationPortRanges and concludes the path is open on no port (or is exposed on a path AWS would never report), inverting the audit result the tool exists to produce.
Fix: the analysis/findings path of the NetworkInsightsAccessScope handlers — the finding builder must derive each path from the security-group rules that admit the source and populate each PathComponent's InboundHeader.DestinationPortRanges from the admitting rule.
Traces: check ec2.access-scope-analysis-finds-only-paths-security-groups-admit.

Cause 2 of 5: ModifyNetworkInterfaceAttribute accepts EnaSrdSpecification on an attachment whose instance type does not offer ENA Express.
AWS: Smithy: ModifyNetworkInterfaceAttribute.EnaSrdSpecification (structure EnaSrdSpecification{EnaSrdEnabled, EnaSrdUdpSpecification}) applies to the interface's ATTACHMENT. On an interface attached to an instance type that does not support ENA Express (here a burstable t3.micro, network card 0), AWS refuses with HTTP 400 and error code InvalidParameterValue, message "The attached instance type does not support ENA-SRD on network card <card>" — fixed text with the attachment's NetworkCardIndex substituted; the same request on a detached interface is refused OperationNotPermitted / "Interface is not attached" (that refusal the emulator already gets right). Recorded behavior confirms the refusal, and nothing is enabled.
Emulator: the call returns HTTP 200 with an empty body (ResponseMetadata HTTPStatusCode 200, content-length 211) — the modify is accepted on a t3.micro attachment at network card 0, so ENA Express is silently configured where AWS forbids it.
Why: a client that enables ENA Express on an unsupported type gets a success it would never get on AWS, then builds on a capability the instance cannot have; the refusal that tells it to pick an ENA-Express-capable type never arrives.
Fix: the ModifyNetworkInterfaceAttribute handler's validation — reject EnaSrdSpecification when the attached instance type does not offer ENA SRD on the attachment's network card, before any state is written.
Traces: check ec2.ena-express-modify-without-a-supporting-attachment-rejected.

Cause 3 of 5: ExportImage's refusal of an unsupported DiskImageFormat uses the emulator's own message text.
AWS: Smithy: ExportImage.DiskImageFormat targets enum DiskImageFormat with exactly the values VMDK, RAW, VHD. A value outside that enum is refused, before the service role is checked, with HTTP 400, code InvalidParameter and the message "The disk image format provided is invalid. Valid values are [vmdk, vhd, raw]." — that text is entirely fixed, it names no value from the request. (Each of the three supported formats instead reaches the role check and is refused InvalidParameter / "The service role <RoleName> provided does not exist or does not have sufficient permissions.", which the emulator already produces.)
Emulator: answers code InvalidParameter with the message "Parameter disk-image-format (QCOW2) has an invalid format." — a different sentence that interpolates the rejected value where AWS's message has none.
Why: a client or SDK that matches the documented sentence (or shows it to an operator) does not recognize the refusal, and never learns which three formats are valid, because the emulator's wording omits the valid-value list.
Fix: ExportImage's input validation/serializer in its handler — emit AWS's fixed InvalidParameter message for a DiskImageFormat outside the enum.
Traces: check ec2.export-image-disk-format-outside-vhd-vmdk-raw-rejected.

Cause 4 of 5: the connection-tracking timeout bound refusal on CreateNetworkInterface uses the emulator's own message text.
AWS: Smithy: CreateNetworkInterface.ConnectionTrackingSpecification targets ConnectionTrackingSpecificationRequest, whose UdpTimeout member documents "Min: 30 seconds. Max: 60 seconds" and whose TcpEstablishedTimeout documents "Min: 60 seconds. Max: 432000 seconds". A UdpTimeout above the maximum is refused with HTTP 400, code InvalidParameterValue and the message "Value <value> for udp-timeout must be between 30 and 60" — fixed text around the wire parameter name udp-timeout, the rejected value taken from the request and the two bounds from the documented range (the sibling refusal on ModifyNetworkInterfaceAttribute reads "Value <value> for tcp-established must be between 60 and 432000"). No interface is created.
Emulator: refuses with the right code, InvalidParameterValue, but the message "Value (61) for parameter udpTimeout is invalid. It must be between 30 and 60 seconds" — it parenthesizes the value, names the member as "parameter udpTimeout" instead of the wire name udp-timeout, and appends a different trailing clause.
Why: a client matching AWS's refusal text to distinguish a bound violation from any other InvalidParameterValue fails to match, and tooling that parses the parameter name out of the message reads a name that does not exist on the wire.
Fix: the ConnectionTrackingSpecification bound validation shared by the CreateNetworkInterface and ModifyNetworkInterfaceAttribute handlers — emit AWS's message template for each timeout member.
Traces: check ec2.network-interface-connection-tracking-timeout-out-of-range-rejected.

Cause 5 of 5: the transit-gateway egress-derivation chain never completes inside the check's budget.
AWS: recorded behavior only. The flow creates two VPCs/subnets, a transit gateway with DefaultRouteTableAssociation/Propagation disabled, a TGW route table, two VPC attachments, associates both, writes three TGW routes and a 0.0.0.0/0 VPC route, launches one t3.micro, and then derives each hop: DescribeInstances placement, DescribeRouteTables by association.subnet-id, DescribeTransitGatewayAttachments filtered by transit-gateway-id + resource-id until Association.State == "associated", and SearchTransitGatewayRoutes route-search.exact-match for 0.0.0.0/0 until that route is State "active" with the DMZ attachment. On AWS every one of those states settles and the derivation returns.
Emulator: the check's process outlived its 60 s budget and was killed, so no hop assertion was reached. The only calls it blocks on are polls for those settlements. Hypothesis: one of the transit-gateway states this chain waits on (attachment available/associated, or the exact-match default route becoming active with its attachment) never settles, so the poll runs to the budget; the same ec2 TGW attachment/route-table state machines are already the subject of other open issues.
Why: a client that builds a transit-gateway egress path and waits for the attachment association or the default route to go active waits forever, and no derivation over SearchTransitGatewayRoutes ever resolves to the DMZ attachment.
Fix: the transit-gateway attachment, route-table association and route state in the ec2 handlers/state — each must reach its terminal state (available / associated / active) so the polls return.
Traces: check ec2.nfwr-workload-instance-default-route-resolves-dmz-attachment.

## Evidence
Cause 1 — ec2.access-scope-analysis-finds-only-paths-security-groups-admit [mismatch]:
  AssertionError: first analysis paths (source, destination, ports) were [('eni-0000002cf3247a248', 'eni-0000002cf325e63a0', [])]; expected only the admitted interface on port 443, never the one whose group admits nothing
  Expected: exactly one finding, (client eni, admitted eni, [(443, 443)]) — the last FindingComponent's InboundHeader.DestinationPortRanges from the admitting rule.
  Actual: one finding whose last component carries no DestinationPortRanges.

Cause 2 — ec2.ena-express-modify-without-a-supporting-attachment-rejected [mismatch]:
  AssertionError: the modify was expected to be refused, but AWS answered {'ResponseMetadata': {'RequestId': '...', 'HTTPStatusCode': 200, ...}}
  Expected: HTTP 400, ('InvalidParameterValue', 'The attached instance type does not support ENA-SRD on network card 0').
  Actual: HTTP 200, empty ModifyNetworkInterfaceAttribute response.

Cause 3 — ec2.export-image-disk-format-outside-vhd-vmdk-raw-rejected [mismatch]:
  AssertionError: DiskImageFormat 'QCOW2' answered ('InvalidParameter', 'Parameter disk-image-format (QCOW2) has an invalid format.'), expected the format refusal
  Expected: ('InvalidParameter', 'The disk image format provided is invalid. Valid values are [vmdk, vhd, raw].')

Cause 4 — ec2.network-interface-connection-tracking-timeout-out-of-range-rejected [mismatch]:
  AssertionError: CreateNetworkInterface with UdpTimeout 61 answered ('InvalidParameterValue', 'Value (61) for parameter udpTimeout is invalid. It must be between 30 and 60 seconds')
  Expected: ('InvalidParameterValue', 'Value 61 for udp-timeout must be between 30 and 60')

Cause 5 — ec2.nfwr-workload-instance-default-route-resolves-dmz-attachment [mismatch]:
  Error: the check timed out: its process outlived its 60s budget and was killed
  Expected: the four derivation hops complete; the TGW attachment reads Association.State 'associated' and SearchTransitGatewayRoutes exact-match 0.0.0.0/0 reads State 'active' with the DMZ attachment.

## Steps to Reproduce
Replay these behavioral checks against the emulator:
1. ec2.access-scope-analysis-finds-only-paths-security-groups-admit — create a VPC/subnet and three security groups (client, admitted, shut), authorize TCP 443 from the client group on 'admitted' only, create one interface per group, create a network-insights access scope whose source is the client interface and whose destinations are the other two, StartNetworkInsightsAccessScopeAnalysis, then GetNetworkInsightsAccessScopeAnalysisFindings and read each finding's last FindingComponent InboundHeader.DestinationPortRanges.
2. ec2.ena-express-modify-without-a-supporting-attachment-rejected — create an interface, attach it to a running t3.micro at DeviceIndex 1 (network card 0), then ModifyNetworkInterfaceAttribute with EnaSrdSpecification={'EnaSrdEnabled': True}.
3. ec2.export-image-disk-format-outside-vhd-vmdk-raw-rejected — ExportImage with DiskImageFormat='QCOW2' (and 'VHDX'), any ImageId/RoleName/S3ExportLocation.
4. ec2.network-interface-connection-tracking-timeout-out-of-range-rejected — CreateNetworkInterface with ConnectionTrackingSpecification={'UdpTimeout': 61}; also ModifyNetworkInterfaceAttribute with ConnectionTrackingSpecification={'TcpEstablishedTimeout': 59}.
5. ec2.nfwr-workload-instance-default-route-resolves-dmz-attachment — build the workload/DMZ VPCs, transit gateway (default association and propagation disabled), TGW route table, two VPC attachments, associate both, add the 0.0.0.0/0 TGW route to the DMZ attachment and the VPC default route to the gateway, launch a t3.micro, then derive the chain through DescribeRouteTables, DescribeTransitGatewayAttachments and SearchTransitGatewayRoutes.
