Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.acm-interface-endpoint-reaches-available-and-deletes-with-its-interface ec2.ena-queue-count-above-the-m8i-flex-2xlarge-interface-maximum-rejected ec2.ena-queue-count-over-the-m8gb-large-interface-maximum-rejected ec2.nfwr-workload-instance-default-route-resolves-dmz-attachment ec2.run-instances-ena-queue-count-above-eight-on-m8a-2xlarge-rejected ec2.run-instances-enclave-options-rejected-on-unsupported-type ec2.tgwc-attachment-second-route-table-association-rejected ec2.tgwc-attachments-associate-propagate-and-route-both-vpcs ec2.tgwc-unpropagated-route-table-blocked-from-return-route ec2.transit-gateway-connect-fifth-peer-rejected
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|DescribeVpcEndpointServices|InvalidServiceName
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: c0333aa8dd667117c2c114d9a04a8ffa1b06c206

# ec2: 2 net-new causes — the com.amazonaws.<region>.acm interface endpoint service is absent from DescribeVpcEndpointServices, and the m8i-flex.2xlarge ENA-queue flow reaches no verdict

> _Note: this issue was identified against the code base at commit `c0333aa8dd667117c2c114d9a04a8ffa1b06c206`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeVpcEndpointServices

## Description
Two independent root causes in the EC2 emulator, both grounded in failing behavioral checks of the `ec2` suite service. They are bundled because they belong to one service; they must both be closed before this issue is submitted.

Cause 1 of 2: DescribeVpcEndpointServices does not know the AWS-owned ACM interface endpoint service, so every AWS PrivateLink flow for `com.amazonaws.<region>.acm` is refused at its first call.
  AWS: DescribeVpcEndpointServices answers, for a ServiceNames entry naming an existing AWS-owned endpoint service, one ServiceDetail whose ServiceName equals the requested name, Owner is the literal `amazon`, ServiceType is exactly `[{"ServiceType":"Interface"}]`, and AvailabilityZones is non-empty. `com.amazonaws.<region>.acm` is such a service in every commercial region (AWS Certificate Manager interface endpoint). Smithy: EC2 DescribeVpcEndpointServices takes ServiceNames (ValueStringList) and returns ServiceDetailSet; `InvalidServiceName` is the refusal reserved for a name that identifies no endpoint service. Recorded behavior: the operation succeeds for this name and the subsequent CreateVpcEndpoint(VpcEndpointType=Interface) reaches `available` with exactly one `vpc_endpoint` network interface in the requested subnet, and DeleteVpcEndpoints removes both.
  Emulator: the call is refused with HTTP 400 and error code `InvalidServiceName`, message `The Vpc Endpoint Service 'com.amazonaws.us-west-2.acm' does not exist`. The fixed text of that message is `The Vpc Endpoint Service '<name>' does not exist`; the quoted name is the ServiceNames value from the request and the region inside it is the request's region — neither is part of the requirement, only the shape of the message is. The emulator is emitting an existing-name refusal for a name AWS serves.
  Why: a client cannot create an interface endpoint for ACM at all. Everything downstream — endpoint creation, the endpoint ENI, private DNS for the ACM API inside a VPC, and the teardown path — is unreachable, and a client that discovers endpoint services by name sees ACM as not offered in the region.
  Fix: the endpoint-service catalog that backs DescribeVpcEndpointServices (and the service-name validation CreateVpcEndpoint shares with it) in the EC2 crate — the AWS-owned `com.amazonaws.<region>.acm` Interface service, its `amazon` owner and its per-region zone list are missing from it.
  Traces: ec2.acm-interface-endpoint-reaches-available-and-deletes-with-its-interface.

Cause 2 of 2: the m8i-flex.2xlarge ENA-queue boundary flow never settles — the check is killed at its 60 s budget with nothing graded.
  AWS: an m8i-flex.2xlarge network card reports MaximumEnaQueueCountPerInterface = 4 from DescribeInstanceTypes; RunInstances with NetworkInterfaces[0].EnaQueueCount = 8 is refused with HTTP 400, error code `InvalidParameterValue` and message `The ENA queue count for an interface on network card 0 exceeds the maximum allowed value of 4` (fixed text `The ENA queue count for an interface on network card <card index> exceeds the maximum allowed value of <maximum>`; the card index and the maximum come from the request and from the instance type's published network card, never from one run), leaving no instance behind; the same request with EnaQueueCount = 4 launches and the primary attachment reads back EnaQueueCount = 4. The whole sequence answers well inside a client session.
  Emulator: the check reaches no verdict at all — its process outlived the 60 s budget and was killed, so none of DescribeInstanceTypes, the over-limit RunInstances refusal, or the at-limit launch read-back was ever graded. Sibling checks for the other instance types in this family answer (wrongly) rather than hanging; those are already tracked by the open issue 20261218T114440Z-ec2-flexible-ena-queues-describeinstancetypes-omits-the-ena.md, which does not cover this one — this check is not merely wrong, it never answers.
  Why: a client driving the documented ENA-queue flow for this instance type hangs instead of receiving either a refusal or a launch; no timeout-aware client can distinguish that from the service being down.
  Fix: whichever step of the DescribeInstanceTypes → RunInstances path does not return for m8i-flex.2xlarge, in the EC2 crate's RunInstances handler and its instance-type/network-card catalog. Hypothesis: the ENA-queue validation or the instance-type lookup for the `m8i-flex` family does not terminate; the recorded flow states only that AWS answers it inside the budget.
  Traces: ec2.ena-queue-count-above-the-m8i-flex-2xlarge-interface-maximum-rejected.

## Evidence
Cause 1 — expected: DescribeVpcEndpointServices(ServiceNames=['com.amazonaws.<region>.acm']) returns one ServiceDetail with ServiceName == the requested name, Owner == 'amazon', ServiceType == [{'ServiceType': 'Interface'}] and a non-empty AvailabilityZones. Actual: botocore.exceptions.ClientError: An error occurred (InvalidServiceName) when calling the DescribeVpcEndpointServices operation: The Vpc Endpoint Service 'com.amazonaws.us-west-2.acm' does not exist — HTTP 400. The check never reaches CreateVpcEndpoint, so the endpoint's `available` state, its single `vpc_endpoint`-type ENI and the delete path are all ungraded.

Cause 2 — expected: DescribeInstanceTypes reports MaximumEnaQueueCountPerInterface == 4 for m8i-flex.2xlarge; RunInstances with EnaQueueCount=8 is refused ('InvalidParameterValue', 'The ENA queue count for an interface on network card 0 exceeds the maximum allowed value of 4') and leaves no live instance; RunInstances with EnaQueueCount=4 launches and the primary attachment reads EnaQueueCount == 4. Actual: 'the check timed out: its process outlived its 60s budget and was killed' — no assertion in the check was reached.

## Steps to Reproduce
Cause 1: against the emulator, call ec2 DescribeVpcEndpointServices with ServiceNames=['com.amazonaws.<region>.acm']. It is refused with InvalidServiceName; on AWS it returns the amazon-owned Interface service detail. Then CreateVpcEndpoint(VpcEndpointType='Interface', ServiceName='com.amazonaws.<region>.acm', SubnetIds=[<subnet>], SecurityGroupIds=[<sg>]) and observe that the endpoint flow cannot be started.

Cause 2: against the emulator, call ec2 DescribeInstanceTypes(InstanceTypes=['m8i-flex.2xlarge']), then RunInstances for that type with NetworkInterfaces[0].EnaQueueCount=8, then the same request with EnaQueueCount=4 and read the primary attachment with DescribeInstances. The sequence does not complete inside a 60 s client budget.

Replay: run the behavioral suite and re-replay the two check ids in trace_ids.
