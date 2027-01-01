Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.create-fleet-launch-template-name-length-bounds-rejected ec2.dpeer-overlapping-cidr-peering-fails-and-never-carries-traffic ec2.ena-queue-count-above-the-m8i-flex-2xlarge-interface-maximum-rejected ec2.ena-queue-count-over-the-m8gb-large-interface-maximum-rejected ec2.nfwr-workload-instance-default-route-resolves-dmz-attachment ec2.run-instances-ena-queue-count-above-eight-on-m8a-2xlarge-rejected ec2.run-instances-enclave-options-rejected-on-unsupported-type ec2.run-instances-subnet-zone-mismatched-availability-zone-rejected ec2.tgwc-attachment-second-route-table-association-rejected ec2.tgwc-attachments-associate-propagate-and-route-both-vpcs ec2.tgwc-unpropagated-route-table-blocked-from-return-route ec2.transit-gateway-connect-fifth-peer-rejected
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.create-fleet-launch-template-name-length-bounds-rejected|run#7|AssertionError|assert message == expected, f"{len(name)}-character name: message {message!r}, expected {expected!r}"
Issue-Key: ec2.dpeer-overlapping-cidr-peering-fails-and-never-carries-traffic|<lambda>#5|Timeout|sent = _call_with_retry(lambda: ssm.send_command(
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 8839986f7cc654e8c1af6907ebaaad6ef757bb9b

# ec2 — 3 net-new causes: CreateFleet's launch-template NotFound message is emulator-authored, and the overlapping-CIDR peering and m8i-flex.2xlarge ENA-queue flows never settle

> _Note: this issue was identified against the code base at commit `8839986f7cc654e8c1af6907ebaaad6ef757bb9b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateFleet

## Description
THREE net-new root causes in the ec2 emulator (crate services/service-com-amazonaws-ec2-amazonec2). None of the three failing checks is marked "ALREADY FILED" or "OWNED by" in the suite report. A fixer must close all three before submitting.

=== Cause 1 of 3: CreateFleet answers InvalidLaunchTemplateName.NotFoundException with the wrong message ===
Failing check: ec2.create-fleet-launch-template-name-length-bounds-rejected.
AWS:      Smithy (com.amazonaws.ec2#AmazonEC2): CreateFleet input LaunchTemplateConfigs[].LaunchTemplateSpecification is a FleetLaunchTemplateSpecificationRequest whose LaunchTemplateName carries @length min 3, max 128 and pattern ^[a-zA-Z0-9\(\)\.\-/_]+$. A name INSIDE those bounds that names no template is a lookup failure, not a shape failure: EC2 answers HTTP 400, error code InvalidLaunchTemplateName.NotFoundException with the single-template sentence "The specified launch template, with template name <name>, does not exist." — fixed text apart from <name>, which is the LaunchTemplateName from the request. (A name outside the bounds is the separate InvalidLaunchTemplateName.MalformedException with "A launch template name must be between 3 and 128 characters, and may contain letters, numbers, and the following characters: - ( ) . / _."; the emulator already answers that one correctly, for both the 2-character and the 129-character name.)
Emulator: the error code is right but the message is the emulator's own plural wording, "At least one of the launch templates specified in the request does not exist.", for a request that names exactly one template. Observed for the 3-character boundary name and therefore for every in-bounds unknown name.
Why:      clients and operators read the message to learn WHICH template is missing; AWS names it, the emulator does not. Log scraping, error surfacing in CDK/Terraform-style tooling and any assertion on AWS's documented sentence all diverge, and the message does not even distinguish a one-template request from a multi-config one.
Fix:      the CreateFleet handler's launch-template resolution in the ec2 crate — emit AWS's per-name NotFound sentence (naming the requested LaunchTemplateName, or LaunchTemplateId for an id lookup) instead of a fixed plural string, keeping the existing, already-correct Malformed path untouched.

=== Cause 2 of 3: the overlapping-CIDR VPC-peering flow never settles within a client's session ===
Failing check: ec2.dpeer-overlapping-cidr-peering-fails-and-never-carries-traffic.
AWS:      recorded behavior only (EC2 is ec2Query and models none of these errors). CreateVpcPeeringConnection between two VPCs that share a CIDR is NOT refused synchronously: it mints a pcx- id with Status.Code 'initiating-request', and the connection then moves on its own to Status.Code 'failed' with Status.Message "Failed due to incorrect VPC-ID, Account ID, overlapping CIDR range, or VPC Encryption Control posture" (fixed text). A failed connection admits no transition: AcceptVpcPeeringConnection, RejectVpcPeeringConnection and DeleteVpcPeeringConnection each answer InvalidStateTransition with "Invalid state transition for <pcx-id>, attempted to transition from failed to <provisioning|rejected|deleting>" — fixed text apart from the pcx id from the request and the target state implied by the call. CreateRoute to a destination equal to the VPC's own CIDR answers InvalidParameterValue with "The destination CIDR block <cidr> is equal to or more specific than one of this VPC's CIDR blocks. This route can target only an interface or an instance." Each of these stages settles promptly enough that a client can also launch its two guests, bring their SSM agents Online and run the four reachability legs inside one session.
Emulator: the check is killed by the harness — "Error: Check timed out after 60.0s" — with no part of the peering lifecycle or the data path graded. Nothing in the replay says which call held the budget; what it does say is that this whole flow reaches no verdict against the emulator.
Why:      a client that peers two VPCs and then reacts to the outcome never gets one. The overlapping-CIDR 'failed' terminal state, its reason message, the InvalidStateTransition refusals on a failed connection, the self-CIDR CreateRoute refusal and the fact that a packet into the overlapping space is DROPPED (client times out) rather than refused are all unverified, and a client polling for a terminal peering state can hang indefinitely.
Fix:      the ec2 crate's VPC-peering state machine and the instance/SSM bring-up it depends on — every stage this flow polls (initiating-request -> failed, guest reaching Online, route state) must reach its terminal value promptly, so the flow completes rather than consuming a client's whole session. Related open issues carry the sibling dpeer checks but not this one: 20261212T075923Z-ec2-2-net-new-causes-an-accepted-spot.md (dpeer-bidirectional-traffic...) and 20261207T230701Z-ec2-the-pending-acceptance-vpc-peering-blackhole-check.md (dpeer-route-is-blackhole...).

=== Cause 3 of 3: the m8i-flex.2xlarge per-interface ENA-queue flow never completes ===
Failing check: ec2.ena-queue-count-above-the-m8i-flex-2xlarge-interface-maximum-rejected.
AWS:      recorded behavior only, with the published limit as its reference (https://docs.aws.amazon.com/AWSEC2/latest/UserGuide/ena-queues.html). DescribeInstanceTypes for m8i-flex.2xlarge reports NetworkInfo.NetworkCards[0].MaximumEnaQueueCountPerInterface = 4. RunInstances with NetworkInterfaces[0].EnaQueueCount above that maximum is refused with InvalidParameterValue and "The ENA queue count for an interface on network card 0 exceeds the maximum allowed value of <maximum>" — fixed text apart from the network-card index and the type's published maximum — and starts no instance; the same launch AT the maximum succeeds and DescribeInstances reads EnaQueueCount back on the primary interface's Attachment.
Emulator: the check is killed by the harness — "Error: the check timed out: its process outlived its 60s budget and was killed" — so neither the refusal nor the at-the-limit launch and read-back is graded.
Why:      the whole flexible-ENA-queue contract for this instance type is unverified: a client cannot learn the published maximum, cannot rely on the over-maximum launch being refused, and cannot read the applied queue count back off the attachment.
Fix:      the ec2 crate's RunInstances ENA-queue validation and the DescribeInstanceTypes network-card data it reads the maximum from, plus whatever in the launch/terminate path does not settle inside a client's session. The sibling type-by-type checks are owned by 20261218T114440Z-ec2-flexible-ena-queues-describeinstancetypes-omits-the-ena.md, which does not carry this check's replay key.

Traces:   ec2.create-fleet-launch-template-name-length-bounds-rejected, ec2.dpeer-overlapping-cidr-peering-fails-and-never-carries-traffic, ec2.ena-queue-count-above-the-m8i-flex-2xlarge-interface-maximum-rejected.

## Evidence
Suite simparity-behavioral-aws-v1: 2234/3271 passed (68.3%); service ec2 1425/2004 with 579 failures, of which these three are the only ones the report marks neither "ALREADY FILED" nor "OWNED by".

Cause 1 — [mismatch] ec2.create-fleet-launch-template-name-length-bounds-rejected
  File "check_ec2_create_fleet_launch_template_name_length_bounds_rejected.py", line 66, in run
    assert message == expected, f"{len(name)}-character name: message {message!r}, expected {expected!r}"
  AssertionError: 3-character name: message 'At least one of the launch templates specified in the request does not exist.', expected 'The specified launch template, with template name <name>, does not exist.'
  Expected (AWS): code InvalidLaunchTemplateName.NotFoundException + "The specified launch template, with template name <name>, does not exist." where <name> is the request's LaunchTemplateName.
  Actual (emulator): correct code, fixed plural message naming no template.
  Already correct in the emulator (do not change): the 2-char and 129-char names are refused with InvalidLaunchTemplateName.MalformedException and AWS's exact malformed sentence.

Cause 2 — [mismatch] ec2.dpeer-overlapping-cidr-peering-fails-and-never-carries-traffic
  Error: Check timed out after 60.0s
  Nothing graded. The flow's own stages and their budgets: CreateVpcPeeringConnection must answer Status.Code 'initiating-request'; the connection must leave it within 420 s and land on 'failed' with Status.Message "Failed due to incorrect VPC-ID, Account ID, overlapping CIDR range, or VPC Encryption Control posture"; accept/reject/delete on it must each answer InvalidStateTransition "Invalid state transition for <pcx-id>, attempted to transition from failed to <target>"; CreateRoute for the overlapping /16 must answer InvalidParameterValue "The destination CIDR block <cidr> is equal to or more specific than one of this VPC's CIDR blocks. This route can target only an interface or an instance."

Cause 3 — [mismatch] ec2.ena-queue-count-above-the-m8i-flex-2xlarge-interface-maximum-rejected
  Error: the check timed out: its process outlived its 60s budget and was killed
  Nothing graded. Expected (AWS): DescribeInstanceTypes(m8i-flex.2xlarge).NetworkInfo.NetworkCards[0].MaximumEnaQueueCountPerInterface == 4; RunInstances with EnaQueueCount=8 on one interface refused with InvalidParameterValue "The ENA queue count for an interface on network card 0 exceeds the maximum allowed value of 4" and no instance left behind; RunInstances with EnaQueueCount=4 accepted and the primary Attachment reading EnaQueueCount 4.

## Steps to Reproduce
Boot the emulator from this checkout and point boto3 ec2/ssm/iam clients at it.

Cause 1 (CreateFleet NotFound message): with a boto3 client built with Config(parameter_validation=False), call ec2.create_fleet(Type='instant', LaunchTemplateConfigs=[{'LaunchTemplateSpecification': {'LaunchTemplateName': <a 3-character name that exists nowhere>, 'Version': '$Latest'}}], TargetCapacitySpecification={'TotalTargetCapacity': 1, 'DefaultTargetCapacityType': 'on-demand'}). Expect InvalidLaunchTemplateName.NotFoundException with "The specified launch template, with template name <that name>, does not exist."; the emulator answers the plural sentence. Repeat with a 128-character in-pattern name for the same result, and with a 2-character and a 129-character name to confirm the Malformed path is unchanged.

Cause 2 (overlapping-CIDR peering): create VPC A 10.65.0.0/16 and VPC B 10.65.0.0/16 (distinct VPCs, same CIDR), plus a disjoint VPC C 10.66.0.0/16, each A and C with an internet gateway, a subnet, a security group and one SSM-managed guest at a fixed private address. Then ec2.create_vpc_peering_connection(VpcId=<A>, PeerVpcId=<B>) and poll describe_vpc_peering_connections for a status other than 'initiating-request'; then accept/reject/delete it; then create_route on A's main table for 10.65.0.0/16 via that pcx. Time each stage: against the emulator the client's 60 s session is gone before any of it is graded.

Cause 3 (m8i-flex.2xlarge ENA queues): ec2.describe_instance_types(InstanceTypes=['m8i-flex.2xlarge']) and read NetworkInfo.NetworkCards[0].MaximumEnaQueueCountPerInterface; then ec2.run_instances(InstanceType='m8i-flex.2xlarge', NetworkInterfaces=[{'DeviceIndex':0,'SubnetId':<subnet>,'Groups':[<sg>],'EnaQueueCount': 8}]) expecting InvalidParameterValue, then the identical call with EnaQueueCount=4 expecting success and an Attachment reading EnaQueueCount 4.

Replay ec2.create-fleet-launch-template-name-length-bounds-rejected, ec2.dpeer-overlapping-cidr-peering-fails-and-never-carries-traffic and ec2.ena-queue-count-above-the-m8i-flex-2xlarge-interface-maximum-rejected.
