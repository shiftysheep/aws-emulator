Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.accept-endpoint-connections-by-transit-gateway-attachment-on-nlb-service-rejected ec2.ena-queue-count-above-the-m8i-flex-2xlarge-interface-maximum-rejected ec2.ena-queue-count-over-the-m8gb-large-interface-maximum-rejected ec2.nfwr-workload-instance-default-route-resolves-dmz-attachment ec2.run-instances-ena-queue-count-above-eight-on-m8a-2xlarge-rejected ec2.run-instances-enclave-options-rejected-on-unsupported-type ec2.tgwc-attachment-second-route-table-association-rejected ec2.tgwc-attachments-associate-propagate-and-route-both-vpcs ec2.tgwc-unpropagated-route-table-blocked-from-return-route ec2.transit-gateway-connect-fifth-peer-rejected ec2.op-contract-describe-vpc-endpoint-service-permissions
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.accept-endpoint-connections-by-transit-gateway-attachment-on-nlb-service-rejected|run#37|AssertionError|assert code == "InvalidTransitGatewayAttachmentID.NotFound", (
Issue-Key: ec2.op-contract-describe-vpc-endpoint-service-permissions|run#11|AssertionError|assert not_found_message == f"The vpc-endpoint-service ID '{bogus_service_id}' does not exist", (
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 8cdfaf6f2a46f1c5bb65a8fb6fe491bef44e9e06

# ec2 — 3 net-new causes: AcceptVpcEndpointConnections refuses a transit-gateway-attachment-only request as MissingParameter, the m8i-flex.2xlarge ENA-queue launch flow never settles, and DescribeVpcEndpointServicePermissions' NotFound message is not AWS's wording

> _Note: this issue was identified against the code base at commit `8cdfaf6f2a46f1c5bb65a8fb6fe491bef44e9e06`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AcceptVpcEndpointConnections

## Description
Three distinct, independent root causes found in the behavioral replay of service `ec2`. They are numbered below; each must be closed before this work item is submitted. None of them is marked ALREADY FILED or OWNED by the replay report, so no open issue carries their replay keys — where an existing open issue describes a similar symptom it is named explicitly under that cause, but it does not cover it.

=== Cause 1 of 3: AcceptVpcEndpointConnections rejects a request that names only TransitGatewayAttachmentIds with MissingParameter instead of validating the attachment ids ===

AWS: Smithy (com-amazonaws-ec2-amazonec2): AcceptVpcEndpointConnections input has ServiceId (VpcEndpointServiceId, required), VpcEndpointIds (VpcEndpointIdList, xmlName VpcEndpointId, required with clientOptional:true) and TransitGatewayAttachmentIds (TransitGatewayAttachmentIdList, @length min 0 max 50); output is only `Unsuccessful` (UnsuccessfulItemSet); the operation declares no modelled errors. Under the ec2Query protocol an empty list member serialises to no `VpcEndpointId.N` entries at all, so a request that carries only TransitGatewayAttachmentIds is a well-formed AWS request. Recorded behaviour: AWS accepts it, resolves the named transit-gateway attachment against the connections of the given endpoint service, and — because an NLB-backed endpoint service has no transit-gateway-attachment connections — refuses the call with HTTP 400, error code `InvalidTransitGatewayAttachmentID.NotFound` and message `The transit gateway attachment ID '<TransitGatewayAttachmentId>' does not exist.` In that message the fixed text is `The transit gateway attachment ID '` … `' does not exist.`; the only variable part is the attachment id taken from the request. The refusal changes nothing: the attachment itself still reads state `available`, and the endpoint connection still reads `pendingAcceptance`.

Emulator: the call is refused with error code `MissingParameter`. The handler applies the `required` trait of VpcEndpointIds to the decoded request and fails before it ever looks at TransitGatewayAttachmentIds, so the per-attachment lookup and its NotFound classification are never reached.

Why: a client that accepts PrivateLink connections by transit-gateway attachment — the only way to accept an attachment connection — gets a request-shape error for a request AWS accepts. It cannot tell "this attachment is not a connection of this service" from "my SDK call is malformed", and any code path that passes an empty VpcEndpointIds beside TransitGatewayAttachmentIds (what every SDK emits for `VpcEndpointIds=[]`) is unusable against the emulator.

Fix: the AcceptVpcEndpointConnections handler's input validation (an absent/empty VpcEndpointIds must be accepted when TransitGatewayAttachmentIds is present) and the attachment-id resolution + refusal in that same handler.

Traces: ec2.accept-endpoint-connections-by-transit-gateway-attachment-on-nlb-service-rejected

=== Cause 2 of 3: the m8i-flex.2xlarge flexible-ENA-queue launch flow reaches no verdict — the check is killed at its 60 s budget ===

AWS: recorded behaviour only (the Smithy model constrains none of this). The recorded flow is: DescribeInstanceTypeOfferings filtered to instance-type m8i-flex.2xlarge returns its zones; DescribeInstanceTypes for that type returns NetworkInfo.NetworkCards[0].MaximumEnaQueueCountPerInterface = 4; CreateSecurityGroup succeeds; RunInstances with NetworkInterfaces[0].EnaQueueCount set to twice the maximum is refused with error code `InvalidParameterValue` and message `The ENA queue count for an interface on network card 0 exceeds the maximum allowed value of <maximum>` (fixed text with the network-card index and the per-interface maximum taken from the instance type's published NetworkCards entry), leaving no instance behind; RunInstances at the maximum launches, and DescribeInstances returns the primary interface's Attachment with EnaQueueCount equal to the launched value. Every one of those calls answers promptly in the recording.

Emulator: the replay produces no verdict at all — "the check timed out: its process outlived its 60s budget and was killed". The emulator therefore either never answers, or never converges to a readable state, somewhere in that sequence (the describe of the instance type, the refused launch, the launch at the limit, or the DescribeInstances read-back of the new instance). No status, error code or message was obtained, so the divergence here is the non-termination itself rather than a wrong value.

Why: a client calling this ordinary RunInstances/DescribeInstances sequence blocks instead of getting an answer; nothing it can do distinguishes a slow launch from a hung one, so the whole flexible-ENA-queue launch path is unusable.

Fix: whichever of the RunInstances ENA-queue validation path, the instance-creation state machine, or the DescribeInstances read-back of a freshly launched instance fails to settle — the handlers and state behind the m8i-flex.2xlarge launch path.

Note: open issues 20261223T125832Z-ec2-the-m8i-flex-2xlarge-flexible-ena-queue.md, 20261225T155839Z-ec2-the-m8i-flex-2xlarge-ena-queue-launch.md, 20261224T042629Z-ec2-2-causes-runinstances-httpputresponsehoplimit-refusal-message-is-not.md, 20261225T004945Z-ec2-2-net-new-causes-a-flex-cost.md, 20261225T212835Z-ec2-2-net-new-causes-the-com-amazonaws.md and 20261218T114440Z-ec2-flexible-ena-queues-describeinstancetypes-omits-the-ena.md describe closely related ENA-queue symptoms, but the replay report binds this check's replay key to none of them, so it is filed here.

Traces: ec2.ena-queue-count-above-the-m8i-flex-2xlarge-interface-maximum-rejected

=== Cause 3 of 3: DescribeVpcEndpointServicePermissions' InvalidVpcEndpointServiceId.NotFound message uses an emulator-authored resource label ===

AWS: Smithy: DescribeVpcEndpointServicePermissions input ServiceId (VpcEndpointServiceId, required), DryRun, Filters, MaxResults, NextToken; output AllowedPrincipals (AllowedPrincipalSet) + NextToken; no modelled errors. Recorded behaviour: for a well-formed but non-existent service id the real call is refused with HTTP 400, error code `InvalidVpcEndpointServiceId.NotFound` and message `The vpc-endpoint-service ID '<ServiceId>' does not exist`. The fixed text is `The vpc-endpoint-service ID '` … `' does not exist` — note AWS's hyphenated resource token `vpc-endpoint-service` and the upper-case `ID`; the only variable part is the service id copied from the request. (The same request with DryRun=true answers `DryRunOperation` / `Request would have succeeded, but DryRun flag is set.`, which the emulator gets right.)

Emulator: the error code is correct but the message reads `The VpcEndpointService Id '<ServiceId>' does not exist` — it formats the Smithy shape name (`VpcEndpointService Id`) instead of AWS's resource token (`vpc-endpoint-service ID`).

Why: a client or test that matches the documented refusal text — the common way to tell an unknown service id from any other 400 on this operation, since the operation models no errors — does not match, and any shared EC2 "<resource> ID '<id>' does not exist" parser keyed on the resource token mis-reads the refusal.

Fix: the NotFound refusal emitted by the DescribeVpcEndpointServicePermissions handler (and the shared EC2 id-not-found message formatter it draws the resource label from).

Traces: ec2.op-contract-describe-vpc-endpoint-service-permissions

## Evidence
Cause 1 — ec2.accept-endpoint-connections-by-transit-gateway-attachment-on-nlb-service-rejected [mismatch]:
  File "check_ec2_accept_endpoint_connections_by_transit_gateway_attachment_on_nlb_service_rejected.py", line 246, in run
    assert code == "InvalidTransitGatewayAttachmentID.NotFound", (
  AssertionError: accepting by attachment id gave code 'MissingParameter'
  Expected (AWS): code `InvalidTransitGatewayAttachmentID.NotFound`, message `The transit gateway attachment ID '<tgw-attach-id>' does not exist.`, the attachment still `available` and the endpoint connection still `pendingAcceptance`.
  Actual (emulator): code `MissingParameter`.
  Request: AcceptVpcEndpointConnections(ServiceId=<vpce-svc-id of an NLB-backed service with AcceptanceRequired=true>, VpcEndpointIds=[], TransitGatewayAttachmentIds=[<available tgw-attach-id>]).

Cause 2 — ec2.ena-queue-count-above-the-m8i-flex-2xlarge-interface-maximum-rejected [mismatch]:
  Error: the check timed out: its process outlived its 60s budget and was killed
  Expected (AWS): the whole sequence (DescribeInstanceTypeOfferings -> DescribeInstanceTypes -> CreateSecurityGroup -> refused RunInstances at 2x maximum -> RunInstances at the maximum -> DescribeInstances read-back of Attachment.EnaQueueCount) completes, with the over-limit launch refused `InvalidParameterValue` / `The ENA queue count for an interface on network card 0 exceeds the maximum allowed value of 4` and the at-limit launch readable.
  Actual (emulator): no response obtained for the sequence within 60 s; the check process was killed, so no status, error code or message exists to compare.

Cause 3 — ec2.op-contract-describe-vpc-endpoint-service-permissions [mismatch]:
  File "check_ec2_op_contract_describe_vpc_endpoint_service_permissions.py", line 38, in run
    assert not_found_message == f"The vpc-endpoint-service ID '{bogus_service_id}' does not exist", (
  AssertionError: unexpected InvalidVpcEndpointServiceId.NotFound message: "The VpcEndpointService Id 'vpce-svc-00000000000000000' does not exist"
  Expected (AWS): `The vpc-endpoint-service ID '<ServiceId>' does not exist`.
  Actual (emulator): `The VpcEndpointService Id '<ServiceId>' does not exist`.
  (The DryRun=true leg of the same call matched: `DryRunOperation` / `Request would have succeeded, but DryRun flag is set.`)

## Steps to Reproduce
Cause 1:
1. Create a VPC with a subnet, a transit gateway, and a transit-gateway VPC attachment; wait for the attachment to read state `available`.
2. Create an internal network load balancer in that subnet and wait for it to become `active`.
3. CreateVpcEndpointServiceConfiguration(NetworkLoadBalancerArns=[<nlb arn>], AcceptanceRequired=true); allow the caller's account as a principal; CreateVpcEndpoint(VpcEndpointType=Interface, ServiceName=<the service name>) and wait until the connection reads `pendingAcceptance`.
4. Call AcceptVpcEndpointConnections(ServiceId=<service id>, VpcEndpointIds=[], TransitGatewayAttachmentIds=[<the available attachment id>]).
   Observe `MissingParameter`; AWS answers `InvalidTransitGatewayAttachmentID.NotFound` with `The transit gateway attachment ID '<id>' does not exist.` and leaves both the attachment (`available`) and the connection (`pendingAcceptance`) untouched.

Cause 2:
1. Pick a zone that DescribeInstanceTypeOfferings(LocationType=availability-zone, Filters=[instance-type=m8i-flex.2xlarge]) offers, and a subnet there.
2. DescribeInstanceTypes(InstanceTypes=[m8i-flex.2xlarge]) and read NetworkInfo.NetworkCards[0].MaximumEnaQueueCountPerInterface (AWS: 4).
3. CreateSecurityGroup in that VPC.
4. RunInstances(ImageId=<al2023 x86_64>, InstanceType=m8i-flex.2xlarge, MinCount=1, MaxCount=1, NetworkInterfaces=[{DeviceIndex:0, SubnetId:<subnet>, Groups:[<sg>], EnaQueueCount: 8}]) — expect the InvalidParameterValue refusal and no instance left behind.
5. RunInstances again with EnaQueueCount: 4, then DescribeInstances on the new instance and read NetworkInterfaces[DeviceIndex=0].Attachment.EnaQueueCount.
   Observe the sequence never finishes: the replay is killed at its 60 s budget with no response.

Cause 3:
1. Create an NLB-backed VPC endpoint service configuration and confirm DescribeVpcEndpointServicePermissions(ServiceId=<its id>) returns AllowedPrincipals == [].
2. Call DescribeVpcEndpointServicePermissions(ServiceId="vpce-svc-00000000000000000", DryRun=true) — answers `DryRunOperation` / `Request would have succeeded, but DryRun flag is set.` (correct).
3. Call DescribeVpcEndpointServicePermissions(ServiceId="vpce-svc-00000000000000000") without DryRun.
   Observe code `InvalidVpcEndpointServiceId.NotFound` with message `The VpcEndpointService Id 'vpce-svc-00000000000000000' does not exist`; AWS answers `The vpc-endpoint-service ID 'vpce-svc-00000000000000000' does not exist`.
