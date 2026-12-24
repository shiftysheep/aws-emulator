Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.ena-queue-count-above-the-m8i-flex-2xlarge-interface-maximum-rejected ec2.ena-queue-count-over-the-m8gb-large-interface-maximum-rejected ec2.nfwr-workload-instance-default-route-resolves-dmz-attachment ec2.run-instances-ena-queue-count-above-eight-on-m8a-2xlarge-rejected ec2.run-instances-enclave-options-rejected-on-unsupported-type ec2.tgwc-attachment-second-route-table-association-rejected ec2.tgwc-attachments-associate-propagate-and-route-both-vpcs ec2.tgwc-unpropagated-route-table-blocked-from-return-route ec2.transit-gateway-connect-fifth-peer-rejected
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: a300498405c9eeed4fc13c1cad56e26d053b15da

# ec2: the m8i-flex.2xlarge flexible-ENA-queue flow never settles — RunInstances/DescribeInstances keep the check past its 60 s budget

> _Note: this issue was identified against the code base at commit `a300498405c9eeed4fc13c1cad56e26d053b15da`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunInstances

## Description
ONE net-new root cause in the ec2 emulator (crate services/service-com-amazonaws-ec2-amazonec2). The failing check is marked neither "ALREADY FILED" nor "OWNED by" in the suite report, so no open issue carries its replay key.

=== Cause 1 of 1: the per-interface ENA-queue contract for m8i-flex.2xlarge reaches no verdict because the launch/read-back path never settles inside a client session ===
Failing check: ec2.ena-queue-count-above-the-m8i-flex-2xlarge-interface-maximum-rejected.

AWS:      Smithy (com.amazonaws.ec2#AmazonEC2): DescribeInstanceTypes output carries InstanceTypeInfo.NetworkInfo.NetworkCards[] of shape NetworkCardInfo, whose members include MaximumEnaQueueCountPerInterface (integer, wire name maximumEnaQueueCountPerInterface), MaximumEnaQueueCount and DefaultEnaQueueCountPerInterface; RunInstances takes NetworkInterfaces[].EnaQueueCount and DescribeInstances reports it back on the interface's Attachment. For the behavior itself the model says nothing (ec2Query models no per-operation errors), so: recorded behavior only, with the published limit as reference (https://docs.aws.amazon.com/AWSEC2/latest/UserGuide/ena-queues.html). DescribeInstanceTypes for m8i-flex.2xlarge reports NetworkCards[0].MaximumEnaQueueCountPerInterface = 4. A RunInstances naming one interface with EnaQueueCount ABOVE that maximum is refused with HTTP 400, error code InvalidParameterValue and the sentence "The ENA queue count for an interface on network card 0 exceeds the maximum allowed value of <maximum>" — fixed text apart from the network-card index and the type's published per-interface maximum, both taken from the request and the catalog — and leaves no instance behind. The identical launch AT the maximum is accepted, and the primary interface's Attachment reads EnaQueueCount back as the value it was launched with. Every one of those stages settles promptly enough for a client to run the refusal, the launch, the describe read-back and the terminate inside one short session.
Emulator: the check reaches no verdict at all — the replay reports "Error: the check timed out: its process outlived its 60s budget and was killed". Neither the over-maximum refusal nor the at-the-limit launch and attachment read-back is graded. Hypothesis (neither model nor recording states which call held the budget): the flow's only unbounded waits are the poll for the new instance to become readable through DescribeInstances (the primary interface's Attachment) and the terminate-to-terminated poll in cleanup, so one of those states is what never arrives.
Why:      a client that sizes flexible ENA queues on this instance type gets nothing it can rely on: it cannot read the published per-interface maximum, cannot count on an over-maximum launch being refused (an over-provisioned launch may be silently accepted), cannot read the applied queue count off the attachment, and — worst for automation — a client that launches and then polls for its instance or its termination can hang until its own deadline instead of getting an answer.
Fix:      the ec2 crate's RunInstances ENA-queue validation and the DescribeInstanceTypes network-card data it reads the maximum from, plus whatever in the launch → describe → terminate path does not reach a terminal, readable state promptly. Related OPEN issues that do NOT carry this check's replay key: 20261220T002419Z-ec2-3-net-new-causes-createfleet-s-launch.md (describes the same flow as its Cause 3) and 20261218T114440Z-ec2-flexible-ena-queues-describeinstancetypes-omits-the-ena.md (owns the sibling type-by-type ENA-queue checks). Neither covers this check.
Traces:   ec2.ena-queue-count-above-the-m8i-flex-2xlarge-interface-maximum-rejected.

## Evidence
Suite simparity-behavioral-aws-v1: 2342/3271 passed (71.6%); service ec2 1470/2004 with 534 failures, of which this is one of only two failures in the whole report marked neither "ALREADY FILED" nor "OWNED by".

[mismatch] ec2.ena-queue-count-above-the-m8i-flex-2xlarge-interface-maximum-rejected
  Error: the check timed out: its process outlived its 60s budget and was killed
  Nothing graded.

Expected (AWS):
  1. DescribeInstanceTypes(InstanceTypes=['m8i-flex.2xlarge']).NetworkInfo.NetworkCards[0].MaximumEnaQueueCountPerInterface == 4.
  2. RunInstances with NetworkInterfaces[0].EnaQueueCount = 8 (twice the maximum) refused: HTTP 400, code InvalidParameterValue, message "The ENA queue count for an interface on network card 0 exceeds the maximum allowed value of 4" — fixed text apart from the card index (0, from the request's DeviceIndex/network card) and the maximum (4, the type's published per-interface maximum); DescribeInstances filtered on the refused launch's tag returns no instance.
  3. RunInstances with EnaQueueCount = 4 accepted; DescribeInstances on the new instance reports NetworkInterfaces[DeviceIndex 0].Attachment.EnaQueueCount == 4, and the instance is listed under its own tag.
  4. Each of those answers, plus the terminate-to-terminated transition, arrives inside a client's short session.

Actual (emulator): no response graded at all; the client process was killed at the 60 s budget, so the refusal, the acceptance, the read-back and the teardown are all unverified.

## Steps to Reproduce
Boot the emulator from this checkout and point a boto3 ec2 client at it, in a VPC with a subnet in a zone that offers m8i-flex.2xlarge and one security group.

1. ec2.describe_instance_type_offerings(LocationType='availability-zone', Filters=[{'Name':'instance-type','Values':['m8i-flex.2xlarge']}]) and pick a subnet in one of the offered zones.
2. ec2.describe_instance_types(InstanceTypes=['m8i-flex.2xlarge']) and read NetworkInfo.NetworkCards[0].MaximumEnaQueueCountPerInterface — expect 4.
3. ec2.run_instances(ImageId=<al2023 x86_64 AMI>, InstanceType='m8i-flex.2xlarge', MinCount=1, MaxCount=1, NetworkInterfaces=[{'DeviceIndex':0,'SubnetId':<subnet>,'Groups':[<sg>],'AssociatePublicIpAddress':False,'DeleteOnTermination':True,'EnaQueueCount':8}]) — expect InvalidParameterValue "The ENA queue count for an interface on network card 0 exceeds the maximum allowed value of 4" and no instance left behind (describe_instances filtered on the launch's tag returns nothing).
4. Repeat step 3 with EnaQueueCount=4 — expect success; then poll ec2.describe_instances(InstanceIds=[<id>]) for the primary interface and assert Attachment.EnaQueueCount == 4.
5. ec2.terminate_instances(InstanceIds=[<id>]) and poll describe_instances until State.Name == 'terminated'.
Time the whole sequence: against the emulator the client's 60 s session is consumed before any of it is graded.

Re-replay check ec2.ena-queue-count-above-the-m8i-flex-2xlarge-interface-maximum-rejected to confirm the fix.
