Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-describe-instance-event-windows-max-results-range
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-describe-instance-event-windows-max-results-range ec2-describe-networking-flex-cost-allocation-policies-max-results-range ec2-describe-replace-root-volume-tasks-max-results-bounds ec2-describe-route-server-endpoints-max-results-range ec2-describe-service-link-virtual-interfaces-max-results-range ec2-describe-vpc-endpoint-associations-max-results-bounds ec2-store-image-tasks-page-size-bounds ec2-transit-gateway-attachments-max-results-bounds ec2-describe-address-transfers-max-results-range ec2-describe-capacity-manager-data-exports-max-results-range
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|DescribeInstanceEventWindows|2xx->4xx|$.DescribeInstanceEventWindowsResponse
Issue-Key: ec2|DescribeInstanceEventWindows|2xx->4xx|status
Issue-Key: ec2|DescribeNetworkingFlexCostAllocationPolicies|2xx->4xx|$.DescribeNetworkingFlexCostAllocationPoliciesResponse
Issue-Key: ec2|DescribeNetworkingFlexCostAllocationPolicies|2xx->4xx|status
Issue-Key: ec2|DescribeReplaceRootVolumeTasks|2xx->4xx|$.DescribeReplaceRootVolumeTasksResponse
Issue-Key: ec2|DescribeReplaceRootVolumeTasks|2xx->4xx|status
Issue-Key: ec2|DescribeRouteServerEndpoints|2xx->4xx|$.DescribeRouteServerEndpointsResponse
Issue-Key: ec2|DescribeRouteServerEndpoints|2xx->4xx|status
Issue-Key: ec2|DescribeServiceLinkVirtualInterfaces|2xx->4xx|$.DescribeServiceLinkVirtualInterfacesResponse
Issue-Key: ec2|DescribeServiceLinkVirtualInterfaces|2xx->4xx|status
Issue-Key: ec2|DescribeVpcEndpointAssociations|2xx->4xx|$.DescribeVpcEndpointAssociationsResponse
Issue-Key: ec2|DescribeVpcEndpointAssociations|2xx->4xx|status
Issue-Key: ec2|DescribeStoreImageTasks|2xx->4xx|$.DescribeStoreImageTasksResponse
Issue-Key: ec2|DescribeStoreImageTasks|2xx->4xx|status
Issue-Key: ec2|DescribeTransitGatewayAttachments|2xx->4xx|$.DescribeTransitGatewayAttachmentsResponse
Issue-Key: ec2|DescribeTransitGatewayAttachments|2xx->4xx|status
Issue-Key: ec2|DescribeAddressTransfers|2xx->4xx|$.DescribeAddressTransfersResponse
Issue-Key: ec2|DescribeAddressTransfers|2xx->4xx|status
Issue-Key: ec2|DescribeCapacityManagerDataExports|2xx->4xx|$.DescribeCapacityManagerDataExportsResponse
Issue-Key: ec2|DescribeCapacityManagerDataExports|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: b86b83ec27debed2fb097e8c76de0ff620d743b5

# ec2 paginated Describe calls refuse with 400 a request AWS answers 200

> _Note: this issue was identified against the code base at commit `b86b83ec27debed2fb097e8c76de0ff620d743b5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeInstanceEventWindows

## Description
10 causes. In each cause the fixture sends a page-size value that is INSIDE the operation's documented range (the surrounding steps of the same fixture probe the bounds), AWS answers 200 with an empty result set, and the emulator refuses the call with 400 and no result element at all. The emulator's page-size guard is therefore narrower than the operation's own @range, so the first legal page of a paginated read is unreachable. The requirement is the 200 and the empty collection element, not the ids in it.

Cause 1 of 10: DescribeInstanceEventWindows.
  AWS: 200 with DescribeInstanceEventWindowsResponse.instanceEventWindowSet present and empty.
  Emulator: 400, no DescribeInstanceEventWindowsResponse.
  Why: a client paging event windows gets an error instead of an empty page and cannot proceed.
  Fix: DescribeInstanceEventWindows MaxResults validation (accept the whole modelled range).
  Traces: ec2-describe-instance-event-windows-max-results-range#task#1

Cause 2 of 10: DescribeNetworkingFlexCostAllocationPolicies.
  AWS: 200 with flexCostAllocationPolicies present and empty.  Emulator: 400, response absent.
  Fix: that operation's page-size validation.
  Traces: ec2-describe-networking-flex-cost-allocation-policies-max-results-range#task#4

Cause 3 of 10: DescribeReplaceRootVolumeTasks.
  AWS: 200 with replaceRootVolumeTaskSet present and empty.  Emulator: 400.
  Fix: DescribeReplaceRootVolumeTasks page-size validation.
  Traces: ec2-describe-replace-root-volume-tasks-max-results-bounds#task#5

Cause 4 of 10: DescribeRouteServerEndpoints.
  AWS: 200 with routeServerEndpointSet present and empty.  Emulator: 400.
  Fix: DescribeRouteServerEndpoints page-size validation.
  Traces: ec2-describe-route-server-endpoints-max-results-range#task#1

Cause 5 of 10: DescribeServiceLinkVirtualInterfaces.
  AWS: 200 with serviceLinkVirtualInterfaceSet present and empty.  Emulator: 400.
  Fix: that operation's page-size validation.
  Traces: ec2-describe-service-link-virtual-interfaces-max-results-range#task#2

Cause 6 of 10: DescribeVpcEndpointAssociations.
  AWS: 200 with vpcEndpointAssociationSet present and empty.  Emulator: 400.
  Fix: DescribeVpcEndpointAssociations page-size validation.
  Traces: ec2-describe-vpc-endpoint-associations-max-results-bounds#task#2

Cause 7 of 10: DescribeStoreImageTasks.
  AWS: 200 with storeImageTaskResultSet present and empty.  Emulator: 400.
  Fix: DescribeStoreImageTasks page-size validation.
  Traces: ec2-store-image-tasks-page-size-bounds#task#4

Cause 8 of 10: DescribeTransitGatewayAttachments.
  AWS: 200 with transitGatewayAttachments present and empty.  Emulator: 400.
  Fix: DescribeTransitGatewayAttachments page-size validation.
  Traces: ec2-transit-gateway-attachments-max-results-bounds#task#1

Cause 9 of 10: DescribeAddressTransfers.
  AWS: 200 with addressTransferSet present and empty.  Emulator: 400.
  Fix: DescribeAddressTransfers page-size validation.
  Traces: ec2-describe-address-transfers-max-results-range#task#2

Cause 10 of 10: DescribeCapacityManagerDataExports.
  AWS: 200 with capacityManagerDataExportSet present and empty.  Emulator: 400.
  Fix: DescribeCapacityManagerDataExports page-size validation.
  Traces: ec2-describe-capacity-manager-data-exports-max-results-range#task#4

## Evidence
Replay of simparity-wire-aws-v1 (ec2, 10 mismatch clusters). Representative: fixture ec2-describe-instance-event-windows-max-results-range step task#1 — expected status 200 with $.DescribeInstanceEventWindowsResponse = {requestId, instanceEventWindowSet: ''}; actual status 400 and $.DescribeInstanceEventWindowsResponse missing. The other nine clusters are the same expected-200/actual-400 shape on nine other paginated reads.

## Steps to Reproduce
1. Boot the emulator from this checkout. 2. Replay the wire corpus. 3. Call each named Describe with the in-range MaxResults the cited step sends and observe the 400 where the recording has 200 plus an empty collection.
