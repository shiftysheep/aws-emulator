Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-flex-cost-allocation-association-ids-count-bounds
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-flex-cost-allocation-association-ids-count-bounds ec2-network-insights-analysis-client-token-idempotency
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|DescribeNetworkingFlexCostAllocationPolicyAssociations|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|DescribeNetworkInsightsAnalyses|2xx->2xx|$.DescribeNetworkInsightsAnalysesResponse.networkInsightsAnalysisSet.item.forwardPathComponentSet.item[*].inboundHeader.destinationAddressSet.item
Issue-Key: ec2|DescribeNetworkInsightsAnalyses|2xx->2xx|$.DescribeNetworkInsightsAnalysesResponse.networkInsightsAnalysisSet.item.forwardPathComponentSet.item[*].inboundHeader.protocol
Issue-Key: ec2|DescribeNetworkInsightsAnalyses|2xx->2xx|$.DescribeNetworkInsightsAnalysesResponse.networkInsightsAnalysisSet.item.forwardPathComponentSet.item[*].inboundHeader.sourceAddressSet.item
Issue-Key: ec2|DescribeNetworkInsightsAnalyses|2xx->2xx|$.DescribeNetworkInsightsAnalysesResponse.networkInsightsAnalysisSet.item.forwardPathComponentSet.item[*].inboundHeader.sourcePortRangeSet
Issue-Key: ec2|DescribeNetworkInsightsAnalyses|2xx->2xx|$.DescribeNetworkInsightsAnalysesResponse.networkInsightsAnalysisSet.item.forwardPathComponentSet.item[*].outboundHeader.destinationAddressSet.item
Issue-Key: ec2|DescribeNetworkInsightsAnalyses|2xx->2xx|$.DescribeNetworkInsightsAnalysesResponse.networkInsightsAnalysisSet.item.forwardPathComponentSet.item[*].outboundHeader.protocol
Issue-Key: ec2|DescribeNetworkInsightsAnalyses|2xx->2xx|$.DescribeNetworkInsightsAnalysesResponse.networkInsightsAnalysisSet.item.forwardPathComponentSet.item[*].outboundHeader.sourceAddressSet.item
Issue-Key: ec2|DescribeNetworkInsightsAnalyses|2xx->2xx|$.DescribeNetworkInsightsAnalysesResponse.networkInsightsAnalysisSet.item.forwardPathComponentSet.item[*].outboundHeader.sourcePortRangeSet
Issue-Key: ec2|DescribeNetworkInsightsAnalyses|2xx->2xx|$.DescribeNetworkInsightsAnalysesResponse.networkInsightsAnalysisSet.item.forwardPathComponentSet.item[*].securityGroupRule.protocol
Issue-Related: 20261217T094653Z-ec2-mints-wrong-resource-id-prefixes-and-reports.md
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: f17e541dd4b7df41bfa86d0e2e29fa9242d11cdd

# ec2 DescribeNetworkingFlexCostAllocationPolicyAssociations limit wording and DescribeNetworkInsightsAnalyses path components diverge (2 causes)

> _Note: this issue was identified against the code base at commit `f17e541dd4b7df41bfa86d0e2e29fa9242d11cdd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeNetworkingFlexCostAllocationPolicyAssociations

## Description
Two net-new EC2 causes, both the emulator authoring its own text/shape for a response AWS specifies. A fixer must close BOTH before submitting.

Cause 1 of 2: DescribeNetworkingFlexCostAllocationPolicyAssociations refuses an over-long FcaPolicyAssociationIds list with the generic parameter-invalid template instead of AWS's per-operation limit sentence.
  AWS: Smithy: DescribeNetworkingFlexCostAllocationPolicyAssociations.FcaPolicyAssociationIds -> FlexCostAllocationPolicyAssociationIdList, @length min 1 max 1000 (the operation models no explicit errors; the refusal is the service-common Query error set). Recorded response: HTTP 400, Error Code InvalidParameterValue, Message 'Maximum of 1000 flex-cost-allocation-policy-associations can be queried at a time'. In that message the fixed text is 'Maximum of ' ... ' flex-cost-allocation-policy-associations can be queried at a time'; the only variable part is the limit, which is the member's modeled maximum (1000). No request value, id or name appears in it.
  Emulator: same status (400) and same code (InvalidParameterValue), but the message is 'Value (list exceeds limit. Max limit: 1000.) for parameter FcaPolicyAssociationIds is invalid.' — the generic 'Value (...) for parameter <Member> is invalid.' template, with an internal diagnostic sentence ('list exceeds limit. Max limit: 1000.') pushed into the value slot and the input member name exposed.
  Why: a client that keys on, logs or surfaces the refusal text sees an emulator-authored sentence naming an internal limit check rather than AWS's documented per-association cap, so message assertions and operator-facing error surfaces are wrong even though the code matches.
  Fix: the input validation for this operation's handler — the list-length check must emit the operation's own limit sentence rather than falling through to the shared 'Value (...) for parameter X is invalid.' formatter.
  Traces: ec2-flex-cost-allocation-association-ids-count-bounds#task#3.
  Related but NOT covering: open issue 20261228T084014Z-ec2-3-net-new-causes-describefleets-accepts-fleetids.md mentions a reworded NAT flex-cost dimension refusal; it does not carry this step's replay key.

Cause 2 of 2: DescribeNetworkInsightsAnalyses returns path components stripped of component identity and with packet headers in the wrong notation, and with no return path.
  AWS: Smithy: PathComponent.Component/Subnet/Vpc/AttachedTo -> AnalysisComponent, whose members are Id, Arn and Name; PathComponent.SecurityGroupRule -> AnalysisSecurityGroupRule (Cidr, Direction, SecurityGroupId, PortRange, PrefixListId, Protocol); PathComponent.OutboundHeader/InboundHeader -> AnalysisPacketHeader (SourceAddresses/DestinationAddresses -> IpAddressList, SourcePortRanges/DestinationPortRanges -> PortRangeList, Protocol -> String); the analysis carries both forwardPathComponentSet and returnPathComponentSet. Recorded behavior for the serialized values (the model does not constrain them): every AnalysisComponent is emitted with arn (arn:aws:ec2:<region>:<account-id>:<resource-type>/<resource-id>) and name (the analysed resource's name) alongside id; packet-header addresses are in CIDR notation, a single address appearing with a /32 host prefix; the header protocol is the numeric IANA protocol number rendered as a string ('6' for TCP); sourcePortRangeSet is present with an ephemeral item from 0 to 65535; the security-group rule's protocol likewise uses the recorded numeric form; and returnPathComponentSet is populated for a completed analysis.
  Emulator: HTTP 200 as expected, but the body drops component.arn and component.name on the path components (and component.id on the second), drops subnet.arn / subnet.name and vpc.arn / vpc.name, renders addresses bare ('10.42.1.4', '10.42.1.5') instead of '10.42.1.4/32', '10.42.1.5/32', renders the header protocol as 'tcp' instead of '6', omits outbound/inbound sourcePortRangeSet entirely, omits securityGroupRule on one component and mis-renders securityGroupRule.protocol on another, and omits returnPathComponentSet.
  Why: a Reachability Analyzer client walks the hops by component ARN/name and matches header fields; with ids-only components, host addresses missing their prefix length, a protocol name where a protocol number is specified and no return path at all, path rendering, hop-to-resource joins and any protocol/port comparison all break against the emulator while they work against AWS.
  Fix: the NetworkInsightsAnalysis path-component construction and serialization behind DescribeNetworkInsightsAnalyses (shared with StartNetworkInsightsAnalysis) — populate AnalysisComponent arn/name, normalise header addresses to CIDR and protocol to its numeric form, emit the port-range sets, and build the return path.
  Traces: ec2-network-insights-analysis-client-token-idempotency#task#8.
  Related but NOT covering: open issue 20261226T104743Z-ec2-elbv2-4-net-new-causes-describenetworkinsightspaths-refuses.md covers DescribeNetworkInsightsPaths tag filters and an analysis over a released interface; it does not carry this step's replay key.

## Evidence
Cause 1 (ec2-flex-cost-allocation-association-ids-count-bounds#task#3, DescribeNetworkingFlexCostAllocationPolicyAssociations, status 400 expected and 400 actual):
  $.Response.Errors.Error.Message: expected 'Maximum of 1000 flex-cost-allocation-policy-associations can be queried at a time', got 'Value (list exceeds limit. Max limit: 1000.) for parameter FcaPolicyAssociationIds is invalid.'
  (Error Code matched: InvalidParameterValue.)

Cause 2 (ec2-network-insights-analysis-client-token-idempotency#task#8, DescribeNetworkInsightsAnalyses, status 200 expected and 200 actual) — diverging keys under $.DescribeNetworkInsightsAnalysesResponse.networkInsightsAnalysisSet.item:
  forwardPathComponentSet.item[0].component.arn: expected an arn:aws:ec2:<region>:<account>:network-interface/<eni-id> value, got None
  forwardPathComponentSet.item[0].component.name: expected the component's name, got None
  forwardPathComponentSet.item[0].outboundHeader.sourceAddressSet.item: expected '10.42.1.4/32', got '10.42.1.4'
  forwardPathComponentSet.item[0].outboundHeader.destinationAddressSet.item: expected '10.42.1.5/32', got '10.42.1.5'
  forwardPathComponentSet.item[0].outboundHeader.protocol: expected '6', got 'tcp'
  forwardPathComponentSet.item[0].outboundHeader.sourcePortRangeSet: expected {'item': {'from': '0', 'to': '65535'}}, got None
  forwardPathComponentSet.item[0].subnet.arn / subnet.name / vpc.arn / vpc.name: expected arn:aws:ec2:<region>:<account>:subnet/<subnet-id>, arn:aws:ec2:<region>:<account>:vpc/<vpc-id> and their names, got None
  forwardPathComponentSet.item[1].component.arn / component.id / component.name and item[1].securityGroupRule: missing
  forwardPathComponentSet.item[2].component.arn / component.name and item[2].securityGroupRule.protocol: missing / mismatched
  forwardPathComponentSet.item[3].component.arn / component.name, inboundHeader.sourceAddressSet.item, inboundHeader.destinationAddressSet.item, inboundHeader.protocol, inboundHeader.sourcePortRangeSet, subnet.arn / subnet.name / vpc.arn / vpc.name: same pattern of omissions and notation mismatches
  returnPathComponentSet: diverged (not served)

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Cause 1 — replay fixture ec2-flex-cost-allocation-association-ids-count-bounds, step task#3: call DescribeNetworkingFlexCostAllocationPolicyAssociations with an FcaPolicyAssociationIds list longer than the modeled maximum of 1000. Observe HTTP 400 / InvalidParameterValue with the message 'Value (list exceeds limit. Max limit: 1000.) for parameter FcaPolicyAssociationIds is invalid.' where AWS answers 'Maximum of 1000 flex-cost-allocation-policy-associations can be queried at a time'.
3. Cause 2 — replay fixture ec2-network-insights-analysis-client-token-idempotency, step task#8: create a network-insights path, start an analysis, then call DescribeNetworkInsightsAnalyses for it. Inspect networkInsightsAnalysisSet.item: the forward path components carry no component/subnet/vpc arn or name, the outbound/inbound headers carry bare IP addresses instead of /32 CIDRs and the protocol name 'tcp' instead of '6', no sourcePortRangeSet is emitted, one component has no securityGroupRule, and there is no returnPathComponentSet.
