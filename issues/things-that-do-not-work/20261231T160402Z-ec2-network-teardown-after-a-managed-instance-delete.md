Issue-Source: trace-sweep-divergence
Issue-Trace: workspaces-instances-billing-configuration-monthly-reflected-in-get
Issue-Step: teardown#9
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: workspaces-instances-billing-configuration-monthly-reflected-in-get
Issue-Shape-Id: com.amazonaws.workspacesinstances#EUCMIFrontendAPIService
Issue-Key: ec2|DeleteSubnet|2xx->4xx|status
Issue-Key: ec2|DeleteVpc|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.workspacesinstances#EUCMIFrontendAPIService
Issue-Trace-Services: com.amazonaws.workspacesinstances#EUCMIFrontendAPIService
Issue-Commit: 2fe63b2f9be7265213be954233d87b7e4ffca68f

# ec2 network teardown after a managed-instance delete: DeleteSubnet and DeleteVpc refuse with 400

> _Note: this issue was identified against the code base at commit `2fe63b2f9be7265213be954233d87b7e4ffca68f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteSubnet

## Description
Tearing the network down after the EC2 instance in it has been asked to go away is refused by this emulator. Both deletes in the fixture's teardown answer HTTP 400 where the recording answers HTTP 200, so the subnet and the VPC a scenario created can never be removed once anything was ever launched into them. 2 causes, both ec2, both in the same fixture's teardown and both rooted in the same reading of "what still holds this network".

Cause 1 of 2 — DeleteSubnet answers 400 for a subnet whose only occupant is an instance already on its way out (fixture workspaces-instances-billing-configuration-monthly-reflected-in-get, step teardown#9).
AWS: Smithy: DeleteSubnet(SubnetId required, DryRun), output Unit, no modelled error shapes (EC2 returns its error codes through the common Query error channel); the operation's own documentation is "Deletes the specified subnet. You must terminate all running instances in the subnet before you can delete the subnet." The condition AWS states is about RUNNING instances: an instance whose termination has been accepted is no longer running, and the interface that held its place in the subnet goes with it. The recorded response for this step is HTTP 200 with the empty success document for this operation (a DeleteSubnetResponse carrying only requestId and return=true) — i.e. AWS deleted the subnet at this point in the teardown, after the WorkSpaces Instance that managed the only instance in that subnet had been deleted. The refusal class AWS uses when a subnet really is still occupied is HTTP 400, error code DependencyViolation, message "The subnet '<subnet-id>' has dependencies and cannot be deleted." — fixed text, with the subnet id taken from the request as its only variable part.
Emulator: answers HTTP 400 for this step instead of 200. The only 400 paths this handler has are InvalidSubnetID.NotFound (for a subnet the store does not hold) and the DependencyViolation above; the subnet was created earlier in the same fixture and every earlier teardown step passed, so what it answers is the dependency refusal. The reading behind it counts EVERY instance state except `terminated` as holding the subnet, so an instance in `shutting-down` — the state a just-accepted termination leaves it in — still blocks the delete, and the instance's primary network interface is only dropped when the termination SETTLES on the store's transition clock. Hypothesis: the WorkSpaces Instances teardown of the managed instance (DeleteWorkspaceInstance, which hops to EC2 TerminateInstances) is reported as complete on the WorkSpaces side while EC2 still holds the instance in `shutting-down` plus its ENI, so the very next step is refused.
Why: a client that follows the documented teardown order — delete the workload, then the subnet, then the VPC — gets DependencyViolation instead of a deleted subnet, and the only way out is an unbounded retry loop on an emulator clock the API never exposes. Every scenario that creates its own network leaks it, and any later step that depends on the ids being free (re-creating the same CIDR, a CloudFormation stack delete, a cdk destroy) fails behind it.
Fix: the subnet-dependency reading used by the DeleteSubnet handler's refusal — an instance must stop holding its subnet when its termination is ACCEPTED (the states AWS calls not-running), not only when the emulator's transition clock settles it, and the primary interface minted for that instance must go at the same instant.
Traces: fixture workspaces-instances-billing-configuration-monthly-reflected-in-get, step teardown#9 (DeleteSubnet, expected 200, got 400). Handler: services/service-com-amazonaws-ec2-amazonec2/src/ops/delete_subnet.rs lines 166-182 (not-found check, then `subnet_dependencies` -> `dependency_violation`). Dependency reading: services/service-com-amazonaws-ec2-amazonec2/src/state/resource_dependencies_and_conversion_tasks.rs lines 47-59 (`instances_in_subnet`: every state but `Terminated`), 108-114 (`network_interfaces_in_subnet`: every stored interface) and 190-197 (`subnet_dependencies`). Termination writer: services/service-com-amazonaws-ec2-amazonec2/src/ops/terminate_instances.rs lines 244-261 and services/service-com-amazonaws-ec2-amazonec2/src/state/instances_and_filters.rs lines 533-547 (`begin_instance_termination_for` leaves `shutting-down` with `terminated` owed to the clock) and lines 1025-1033 (interfaces are deleted/detached only when the clock applies `terminated`).

Cause 2 of 2 — DeleteVpc answers 400 for the VPC of that same subnet (fixture workspaces-instances-billing-configuration-monthly-reflected-in-get, step teardown#10).
AWS: Smithy: DeleteVpc(VpcId required, DryRun), output Unit, no modelled error shapes; documented as deleting the VPC once "you must detach or delete all gateways and resources that are associated with the VPC" has been done — again stated in terms of instances that are RUNNING and resources that still exist. The recorded response for this step is HTTP 200 with the empty success document for the operation (a DeleteVpcResponse carrying only requestId and return=true). The refusal class for a VPC that really is still held is HTTP 400, error code DependencyViolation, message "The vpc '<vpc-id>' has dependencies and cannot be deleted." — fixed text, with the VPC id taken from the request as its only variable part.
Emulator: answers HTTP 400 for this step instead of 200. Its VPC-dependency reading counts the VPC's subnets, its non-default security groups, the interfaces created in it and the instances still in it, so the subnet cause 1 failed to delete is itself a dependency here, and the same non-terminal instance plus its ENI are counted a second time directly.
Why: the teardown cannot complete at all — the account is left holding a VPC, a subnet, an ENI and an instance record that the client has already asked to be removed, so the next run of the same scenario collides on names, CIDRs and quotas.
Fix: the same dependency bookkeeping, read from the DeleteVpc handler — with cause 1 fixed the subnet is gone and this delete goes through, but the VPC-level reading of a shutting-down instance and its interface needs the same correction so the VPC does not stay blocked on its own.
Traces: fixture workspaces-instances-billing-configuration-monthly-reflected-in-get, step teardown#10 (DeleteVpc, expected 200, got 400). Handler: services/service-com-amazonaws-ec2-amazonec2/src/ops/delete_vpc.rs lines 169-185. Dependency reading: services/service-com-amazonaws-ec2-amazonec2/src/state/resource_dependencies_and_conversion_tasks.rs from line 249 (`vpc_dependencies`).

No open issue covers either cause: searches of the open issues for "DeleteSubnet", "DeleteVpc" and "DependencyViolation" return nothing, and the nearest-looking open issue, 20261227T195714Z-ec2-lambda-createcapacityprovider-refuses-a-deleted-subnet-with.md, is about ECS CreateCapacityProvider's wording for an ALREADY-deleted subnet, not about a delete being refused. The third divergence this replay reported in the same service (DescribeInstances operator block / managed-launch tags) is owned by 20261116T033416Z-ec2-describeinstances-omits-the-operator-block-and-the.md and is not re-filed here.

## Evidence
Replay of trace set simparity-wire-aws-v1 (53/58 steps passed, score 91.4%, emulator_up true, bootstrap_signal false):

1) fixture workspaces-instances-billing-configuration-monthly-reflected-in-get, step teardown#9, service ec2, operation DeleteSubnet, verdict mismatch, detail "status: expected 200, got 400" (expected_status 200, actual_status 400, affected: workspaces-instances-billing-configuration-monthly-reflected-in-get#teardown#9, stub_path empty, owned_by empty).
Expected (recorded AWS): HTTP 200, empty DeleteSubnetResponse (requestId + return=true).
Actual (emulator): HTTP 400. The handler's only 400 outcomes are InvalidSubnetID.NotFound and DependencyViolation "The subnet '<subnet-id>' has dependencies and cannot be deleted."; the subnet exists (created earlier in the same fixture, all earlier teardown steps passed), so the answer is the dependency refusal.

2) fixture workspaces-instances-billing-configuration-monthly-reflected-in-get, step teardown#10, service ec2, operation DeleteVpc, verdict mismatch, detail "status: expected 200, got 400" (expected_status 200, actual_status 400, affected: workspaces-instances-billing-configuration-monthly-reflected-in-get#teardown#10, stub_path empty, owned_by empty).
Expected (recorded AWS): HTTP 200, empty DeleteVpcResponse (requestId + return=true).
Actual (emulator): HTTP 400 — DependencyViolation "The vpc '<vpc-id>' has dependencies and cannot be deleted." (the subnet of cause 1 is itself one of the dependencies counted).

Code evidence that a not-yet-settled termination is what holds the network:
- src/state/resource_dependencies_and_conversion_tasks.rs:47-59 — instances_in_subnet keeps every instance whose state != Terminated, so `shutting-down` still holds the subnet.
- src/state/resource_dependencies_and_conversion_tasks.rs:108-114, 190-197 — every stored interface in the subnet is a dependency too.
- src/state/instances_and_filters.rs:533-547 — a termination only sets `shutting-down` and owes `terminated` to the transition clock.
- src/state/instances_and_filters.rs:1025-1033 — the instance's interfaces are deleted/detached only when the clock applies `terminated`.
- src/ops/delete_subnet.rs:166-182 and src/ops/delete_vpc.rs:169-185 — the refusal paths that read those sets.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the wire corpus (trace set simparity-wire-aws-v1) and watch fixture workspaces-instances-billing-configuration-monthly-reflected-in-get.
3. By hand, against the emulator's EC2 endpoint: CreateVpc, CreateSubnet in it, then launch an instance into that subnet (directly with RunInstances, or via workspaces-instances CreateWorkspaceInstance as the fixture does, which hops to RunInstances).
4. Ask for the instance to go away (TerminateInstances, or DeleteWorkspaceInstance for the managed case) and, as the fixture's teardown does, immediately call DeleteSubnet on that subnet: the emulator answers HTTP 400 DependencyViolation ("The subnet '<subnet-id>' has dependencies and cannot be deleted.") where the recording has HTTP 200 with the empty DeleteSubnetResponse — step teardown#9.
5. Call DeleteVpc on the VPC: the emulator answers HTTP 400 DependencyViolation ("The vpc '<vpc-id>' has dependencies and cannot be deleted.") where the recording has HTTP 200 with the empty DeleteVpcResponse — step teardown#10.
6. Re-replay both steps of that fixture after the fix to confirm each answers 200.
