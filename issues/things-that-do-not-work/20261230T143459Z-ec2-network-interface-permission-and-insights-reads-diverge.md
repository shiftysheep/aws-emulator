Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-network-interface-permission-grant-and-revoke
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-network-interface-permission-grant-and-revoke ec2-network-interface-permission-lifecycle ec2-dry-run-delete-validation-across-network-resources ec2-network-insights-access-scope-analysis-client-token-replay ec2-network-insights-analysis-client-token-idempotency
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|CreateNetworkInterfacePermission|2xx->4xx|$.CreateNetworkInterfacePermissionResponse
Issue-Key: ec2|CreateNetworkInterfacePermission|2xx->4xx|status
Issue-Key: ec2|DescribeNetworkInsightsAccessScopeAnalyses|2xx->2xx|$.DescribeNetworkInsightsAccessScopeAnalysesResponse.networkInsightsAccessScopeAnalysisSet.item.tagSet.item.value
Issue-Key: ec2|DescribeNetworkInsightsAnalyses|2xx->2xx|$.DescribeNetworkInsightsAnalysesResponse.networkInsightsAnalysisSet.item.forwardPathComponentSet.item[*]
Issue-Key: ec2|DescribeNetworkInsightsAnalyses|2xx->2xx|$.DescribeNetworkInsightsAnalysesResponse.networkInsightsAnalysisSet.item.forwardPathComponentSet.item[*].component.arn
Issue-Key: ec2|DescribeNetworkInsightsAnalyses|2xx->2xx|$.DescribeNetworkInsightsAnalysesResponse.networkInsightsAnalysisSet.item.forwardPathComponentSet.item[*].component.id
Issue-Key: ec2|DescribeNetworkInsightsAnalyses|2xx->2xx|$.DescribeNetworkInsightsAnalysesResponse.networkInsightsAnalysisSet.item.forwardPathComponentSet.item[*].component.name
Issue-Key: ec2|DescribeNetworkInsightsAnalyses|2xx->2xx|$.DescribeNetworkInsightsAnalysesResponse.networkInsightsAnalysisSet.item.forwardPathComponentSet.item[*].securityGroupRule
Issue-Key: ec2|DescribeNetworkInsightsAnalyses|2xx->2xx|$.DescribeNetworkInsightsAnalysesResponse.networkInsightsAnalysisSet.item.returnPathComponentSet.item[*]
Issue-Key: ec2|DescribeNetworkInsightsAnalyses|2xx->2xx|$.DescribeNetworkInsightsAnalysesResponse.networkInsightsAnalysisSet.item.returnPathComponentSet.item[*].component.arn
Issue-Key: ec2|DescribeNetworkInsightsAnalyses|2xx->2xx|$.DescribeNetworkInsightsAnalysesResponse.networkInsightsAnalysisSet.item.returnPathComponentSet.item[*].component.id
Issue-Key: ec2|DescribeNetworkInsightsAnalyses|2xx->2xx|$.DescribeNetworkInsightsAnalysesResponse.networkInsightsAnalysisSet.item.returnPathComponentSet.item[*].component.name
Issue-Key: ec2|DescribeNetworkInsightsAnalyses|2xx->2xx|$.DescribeNetworkInsightsAnalysesResponse.networkInsightsAnalysisSet.item.returnPathComponentSet.item[*].inboundHeader.destinationAddressSet.item
Issue-Key: ec2|DescribeNetworkInsightsAnalyses|2xx->2xx|$.DescribeNetworkInsightsAnalysesResponse.networkInsightsAnalysisSet.item.returnPathComponentSet.item[*].inboundHeader.destinationPortRangeSet
Issue-Key: ec2|DescribeNetworkInsightsAnalyses|2xx->2xx|$.DescribeNetworkInsightsAnalysesResponse.networkInsightsAnalysisSet.item.returnPathComponentSet.item[*].inboundHeader.protocol
Issue-Key: ec2|DescribeNetworkInsightsAnalyses|2xx->2xx|$.DescribeNetworkInsightsAnalysesResponse.networkInsightsAnalysisSet.item.returnPathComponentSet.item[*].inboundHeader.sourceAddressSet.item
Issue-Key: ec2|DescribeNetworkInsightsAnalyses|2xx->2xx|$.DescribeNetworkInsightsAnalysesResponse.networkInsightsAnalysisSet.item.returnPathComponentSet.item[*].outboundHeader.destinationAddressSet.item
Issue-Key: ec2|DescribeNetworkInsightsAnalyses|2xx->2xx|$.DescribeNetworkInsightsAnalysesResponse.networkInsightsAnalysisSet.item.returnPathComponentSet.item[*].outboundHeader.destinationPortRangeSet
Issue-Key: ec2|DescribeNetworkInsightsAnalyses|2xx->2xx|$.DescribeNetworkInsightsAnalysesResponse.networkInsightsAnalysisSet.item.returnPathComponentSet.item[*].outboundHeader.protocol
Issue-Key: ec2|DescribeNetworkInsightsAnalyses|2xx->2xx|$.DescribeNetworkInsightsAnalysesResponse.networkInsightsAnalysisSet.item.returnPathComponentSet.item[*].outboundHeader.sourceAddressSet.item
Issue-Related: 20261230T070521Z-ec2-describenetworkingflexcostallocationpolicyassociations-limit-wording-and-describenetworkinsightsanalyses-path-components.md
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: f6fe29250242dfd9fce32873300f4d713820e8d5

# EC2 network interface permission and insights reads diverge

> _Note: this issue was identified against the code base at commit `f6fe29250242dfd9fce32873300f4d713820e8d5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateNetworkInterfacePermission

## Description
4 causes in EC2's network-resource surface: one operation refuses a request AWS accepts, and three reads return state that does not match what the recorded service returns.

Cause 1 of 4: CreateNetworkInterfacePermission is refused outright.
  AWS: recorded behavior only — granting INSTANCE-ATTACH permission on an existing network interface to another account id succeeds with HTTP 200 and a CreateNetworkInterfacePermissionResponse carrying interfacePermission with awsAccountId, networkInterfaceId, networkInterfacePermissionId, permission 'INSTANCE-ATTACH' and permissionState.state 'GRANTED'.
  Emulator: HTTP 400 with no CreateNetworkInterfacePermissionResponse body at all — the grant never happens.
  Why: the whole interface-permission lifecycle (grant, describe, revoke) is unusable, and any scenario that sets one up during setup fails before it begins.
  Fix: implement the grant in the CreateNetworkInterfacePermission handler and persist the permission in network-interface state so Describe/Delete see it.
  Traces: ec2-network-interface-permission-grant-and-revoke#task#4 (cluster also covers ec2-network-interface-permission-lifecycle#task#5).

Cause 2 of 4: the same refusal fires during setup of an unrelated scenario.
  AWS: recorded behavior only — the setup step returns HTTP 200.
  Emulator: HTTP 400, so the dry-run/delete validation walk across network resources never reaches its assertions.
  Why: this is the same handler gap observed from a second fixture; it is listed separately because it is a distinct replay unit a fixer must re-run.
  Fix: as cause 1.
  Traces: ec2-dry-run-delete-validation-across-network-resources#setup#6.

Cause 3 of 4: a Network Insights access-scope analysis started twice with the same ClientToken is not idempotent.
  AWS: recorded behavior only — a repeated StartNetworkInsightsAccessScopeAnalysis with an already-seen ClientToken returns the ORIGINAL analysis, so the subsequent DescribeNetworkInsightsAccessScopeAnalyses read shows the tag value set on the first call.
  Emulator: HTTP 200, but the analysis read back carries the tag value from the SECOND call — a fresh analysis was created for the replayed token instead of the first one being returned.
  Why: a client that retries a start after a timeout silently gets two analyses and bills/polls the wrong one; the ClientToken contract is not honoured.
  Fix: the access-scope-analysis start path must key its idempotency cache on ClientToken and return the stored analysis (with its original tags) on replay, in the Network Insights state.
  Traces: ec2-network-insights-access-scope-analysis-client-token-replay#task#5.

Cause 4 of 4: DescribeNetworkInsightsAnalyses renders path components in the wrong shape.
  AWS: recorded behavior only — in each forward/return path component AWS renders outboundHeader/inboundHeader addresses as CIDRs ('<ip>/32' for a single address), the protocol as its IANA NUMBER ('6' for TCP), and always emits sourcePortRangeSet (a full 0-65535 range when unconstrained); securityGroupRule.protocol is rendered as the keyword 'all' for the all-protocols rule; and the component sequence places the security-group component before the route-table component, each component carrying component.name.
  Emulator: addresses are bare IPs with no prefix length, protocol is the keyword 'tcp' instead of '6', sourcePortRangeSet is omitted, securityGroupRule.protocol is '-1' instead of 'all', the components appear in a different order (route-table where the security group belongs, so component.arn/id disagree), component.name is missing, and securityGroupRule is absent from the component that should carry it.
  Why: a client walking a reachability analysis cannot match components to resources or read the admitted protocol/port ranges, so the analysis result is not interpretable.
  Fix: the DescribeNetworkInsightsAnalyses serializer and the path-component builder must normalise addresses to CIDR, emit numeric protocol in packet headers and the 'all' keyword in security-group rules, always populate port-range sets, carry component.name, and order components as the recorded path does.
  Note: the open issue 'ec2 DescribeNetworkingFlexCostAllocationPolicyAssociations limit wording and DescribeNetworkInsightsAnalyses path components diverge (2 causes)' (20261230T070521Z) names the same operation but does not carry this replay key, so it does not cover this step.
  Traces: ec2-network-insights-analysis-client-token-idempotency#task#8.

## Evidence
Cause 1 — ec2-network-interface-permission-grant-and-revoke#task#4, CreateNetworkInterfacePermission. Expected status 200, actual 400. $.CreateNetworkInterfacePermissionResponse missing; expected interfacePermission {awsAccountId '123456789012', networkInterfaceId 'eni-...', networkInterfacePermissionId <shaped>, permission 'INSTANCE-ATTACH', permissionState.state 'GRANTED'}. 2 steps.
Cause 2 — ec2-dry-run-delete-validation-across-network-resources#setup#6, CreateNetworkInterfacePermission. Expected status 200, actual 400.
Cause 3 — ec2-network-insights-access-scope-analysis-client-token-replay#task#5, DescribeNetworkInsightsAccessScopeAnalyses, 200->200. networkInsightsAccessScopeAnalysisSet.item.tagSet.item.value expected the first call's tag value, got the replayed call's tag value.
Cause 4 — ec2-network-insights-analysis-client-token-idempotency#task#8, DescribeNetworkInsightsAnalyses, 200->200. forwardPathComponentSet.item[0].outboundHeader.destinationAddressSet.item expected '10.42.1.5/32', got '10.42.1.5'; .protocol expected '6', got 'tcp'; .sourceAddressSet.item expected '10.42.1.4/32', got '10.42.1.4'; .sourcePortRangeSet expected {item:{from '0', to '65535'}}, got None; item[1].securityGroupRule.protocol expected 'all', got '-1'; item[2].component.arn expected '...:security-group/sg-...', got '...:route-table/rtb-...'; item[2].component.name expected 'default', got None; item[2].securityGroupRule expected {direction 'ingress', protocol 'all', securityGroupId 'sg-...'}, got None; the same divergences repeat across forward and return path components.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire fixture corpus (trace set simparity-wire-aws-v1).
2. Cause 1: fixture ec2-network-interface-permission-grant-and-revoke, step task#4 — CreateNetworkInterfacePermission granting INSTANCE-ATTACH on an existing ENI to another account; expect 200 with interfacePermission in GRANTED state.
3. Cause 2: fixture ec2-dry-run-delete-validation-across-network-resources, step setup#6 — the same call during setup; expect 200.
4. Cause 3: fixture ec2-network-insights-access-scope-analysis-client-token-replay, step task#5 — start an access-scope analysis, replay the start with the same ClientToken and different tags, then DescribeNetworkInsightsAccessScopeAnalyses; the original analysis and its original tags must be returned.
5. Cause 4: fixture ec2-network-insights-analysis-client-token-idempotency, step task#8 — DescribeNetworkInsightsAnalyses and compare forwardPathComponentSet/returnPathComponentSet: addresses as /32 CIDRs, packet-header protocol as '6', sourcePortRangeSet present, securityGroupRule.protocol 'all', component.name present and components in the recorded order.
