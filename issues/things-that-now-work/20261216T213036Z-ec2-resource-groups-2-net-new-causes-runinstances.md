Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__resource-groups.run-instances-targeting-a-non-pool-resource-group-rejected ec2__resource-groups.launch-template-group-target-runs-in-the-groups-reservation
Issue-Key: ec2__resource-groups.run-instances-targeting-a-non-pool-resource-group-rejected|_error#22|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: ec2__resource-groups.launch-template-group-target-runs-in-the-groups-reservation|_until#32|AssertionError|raise AssertionError(f"{what} not reached in {budget_s:.0f}s; last read {value!r}")
Issue-Finder-Service: com.amazonaws.resourcegroups#Ardi
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.resourcegroups#Ardi
Issue-Commit: 0ce43f3add2f0bcbdf9a5ad490bf1193417232c4

# ec2__resource-groups: 2 net-new causes — RunInstances accepts a non-pool resource group as its capacity-reservation target, and a group-targeted launch is never matched into the group's reservation

> _Note: this issue was identified against the code base at commit `0ce43f3add2f0bcbdf9a5ad490bf1193417232c4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunInstances

## Description
Two net-new root causes, both in EC2's handling of CapacityReservationSpecification.CapacityReservationTarget.CapacityReservationResourceGroupArn. Both must be closed before submitting.

Cause 1 of 2 — a launch whose capacity-reservation target is an ordinary tag-query resource group (not a capacity-reservation pool group) is accepted instead of refused.
AWS: Smithy — RunInstances takes CapacityReservationSpecification.CapacityReservationTarget.CapacityReservationResourceGroupArn, documented as "The ARN of the Capacity Reservation resource group in which to run the instance". Only a resource group created with the capacity-reservation-pool Configuration qualifies (https://docs.aws.amazon.com/ARG/latest/userguide/about-slg-types.html); a group whose query is TAG_FILTERS_1_0 is not a reservation pool and EC2 does not see it as one. The launch is refused with error code InvalidParameterValue and the message `The given resource group arn <arn> does not exist.` — fixed text "The given resource group arn " + the ARN exactly as supplied in the request + " does not exist." No instance is created: a DescribeInstances filtered on the launch's Name tag and the non-terminated states returns nothing. The identical launch naming a pool group succeeds.
Emulator: RunInstances returns HTTP 200 with a full Reservation and a pending instance (ReservationId r-..., Instances[0] with a Name tag and launch-template tags), i.e. the tag-query group ARN is accepted as a capacity-reservation pool and the instance is launched.
Why: a client's mis-targeted launch is silently honoured — it believes it is running in reserved capacity when it is not, and the stray instance it leaves behind bills and must be reaped; a configuration error that AWS surfaces at the API call is only discovered in production.
Fix: the RunInstances handler's validation of CapacityReservationTarget — it must resolve CapacityReservationResourceGroupArn against Resource Groups, confirm the group is a capacity-reservation pool, and raise InvalidParameterValue with the AWS message when it is not, before any instance is created.
Traces: ec2__resource-groups.run-instances-targeting-a-non-pool-resource-group-rejected.

Cause 2 of 2 — an instance launched with a reservation-group capacity target neither joins the group's targeted reservation nor reports its capacity specification.
AWS: recorded behavior only (https://docs.aws.amazon.com/AWSEC2/latest/UserGuide/cr-groups-launch.html). Given a targeted capacity reservation (InstanceMatchCriteria=targeted) that is a member of a capacity-reservation pool group, and a launch template whose LaunchTemplateData.CapacityReservationSpecification targets that group ARN, the launched instance ends up running IN that reservation: DescribeInstances reports the instance with State "running", CapacityReservationId equal to the reservation's id, and CapacityReservationSpecification echoing {"CapacityReservationTarget": {"CapacityReservationResourceGroupArn": <group ARN>}}; DescribeCapacityReservations shows AvailableInstanceCount dropping from 1 to 0 while the instance lives and returning to 1 after it is terminated.
Emulator: the instance is created and provisioned (volume attached, ENI in-use) but DescribeInstances reports no CapacityReservationId and no CapacityReservationSpecification member at all, so it is never matched into the group's reservation; the group-targeted launch is treated as plain on-demand capacity. (The same omission shows in the other check's response: no CapacityReservationSpecification appears on any launched instance.)
Why: a client cannot verify that its workload actually consumed the reserved capacity it paid for — reservation accounting (AvailableInstanceCount) never moves, and tooling that reads instance.CapacityReservationId to confirm placement sees nothing.
Fix: the RunInstances handler and the instance state/serializer — store the request's (or the launch template version's) CapacityReservationSpecification on the instance, resolve a reservation-group target to a matching member reservation, record CapacityReservationId, and decrement/restore the reservation's AvailableInstanceCount on launch and termination.
Traces: ec2__resource-groups.launch-template-group-target-runs-in-the-groups-reservation.

## Evidence
Both checks are mismatches from suite simparity-behavioral-aws-v1 (service heading: ec2__resource-groups, 0/2 passed).

Cause 1 — run-instances-targeting-a-non-pool-resource-group-rejected: AssertionError: expected a refusal, but the call succeeded: {'ReservationId': 'r-...', 'OwnerId': '<account>', 'Groups': [], 'Instances': [{... 'StateReason': {'Code': 'pending', 'Message': 'pending'}, 'Tags': [{'Key': 'Name', ...}, {'Key': 'aws:ec2launchtemplate:id', ...}]}]}. Expected ('InvalidParameterValue', 'The given resource group arn <query-group ARN> does not exist.') and no instance left behind.

Cause 2 — launch-template-group-target-runs-in-the-groups-reservation: AssertionError: instance running in the group's reservation not reached; last read of DescribeInstances shows a provisioned instance (BlockDeviceMappings Ebs Status 'attached', NetworkInterfaces Status 'in-use') with neither 'CapacityReservationId' nor 'CapacityReservationSpecification' present. Expected CapacityReservationId == the cr-... id of the reservation held by the pool group, CapacityReservationSpecification == {'CapacityReservationTarget': {'CapacityReservationResourceGroupArn': <pool group ARN>}}, and DescribeCapacityReservations AvailableInstanceCount 1 -> 0 -> 1 across the instance's lifetime. The preceding assertions in the same check passed: the pool group was created, GroupResources added the reservation ARN, ListGroupResources listed it, the launch template stored the CapacityReservationSpecification verbatim, and the reservation reported 1 free slot before the launch — so the divergence is isolated to the launch's reservation matching and reporting.

## Steps to Reproduce
1. Boot the emulator and replay suite simparity-behavioral-aws-v1.
2. Cause 1: create a VPC + subnet; CreateGroup with Type TAG_FILTERS_1_0 over AWS::EC2::CapacityReservation; CreateLaunchTemplate; call RunInstances(MinCount=1, MaxCount=1, SubnetId=..., LaunchTemplate={...}, CapacityReservationSpecification={'CapacityReservationTarget': {'CapacityReservationResourceGroupArn': <tag-query group ARN>}}). The emulator returns 200 and launches an instance; AWS refuses with InvalidParameterValue "The given resource group arn <arn> does not exist." and launches nothing. Repeat with a capacity-reservation-pool group: that launch must succeed.
3. Cause 2: create a VPC + subnet and a targeted CapacityReservation (InstanceMatchCriteria='targeted', InstanceCount=1); CreateGroup with the capacity-reservation-pool Configuration and GroupResources the reservation ARN into it; CreateLaunchTemplate whose LaunchTemplateData.CapacityReservationSpecification targets the group ARN; RunInstances from that template. Poll DescribeInstances: the emulator never reports CapacityReservationId or CapacityReservationSpecification, and DescribeCapacityReservations keeps AvailableInstanceCount at 1. AWS reports the instance running with CapacityReservationId == the reservation id and AvailableInstanceCount 0, restored to 1 after TerminateInstances.
