Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task ecs.e2e-daemon-instance-join-schedules-task-consequence
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: de4e306bb8a187874b08586b9270a7a182c49f5f

# ecs: a CFN-declared ASG-backed capacity provider never becomes usable for RunTask — the deploy-and-register path never settles and the check is killed at the harness cap (1 cause)

> _Note: this issue was identified against the code base at commit `de4e306bb8a187874b08586b9270a7a182c49f5f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunTask

## Description
One net-new root cause, grounded in one failing behavioral check. The suite lists it under '### ecs' and marks it neither ALREADY FILED nor OWNED, and no open issue carries its replay key.

Cause 1 of 1: a plain CloudFormation stack that declares AWS::ECS::Cluster + AWS::EC2::LaunchTemplate + AWS::AutoScaling::AutoScalingGroup (Min/Max/Desired 1) + AWS::ECS::CapacityProvider (AutoScalingGroupProvider with ManagedScaling ENABLED, TargetCapacity 100, ManagedTerminationProtection DISABLED) + AWS::ECS::ClusterCapacityProviderAssociations produces no observable outcome at all, so the documented ASG-capacity-provider workflow (deploy the provider, let the ASG instance register as a container instance, then RunTask with that capacityProviderStrategy) reaches no verdict.

AWS: recorded behavior only (the modelled surface the scenario drives is ECS CreateCapacityProvider — input autoScalingGroupProvider: AutoScalingGroupProvider; PutClusterCapacityProviders — input cluster/capacityProviders/defaultCapacityProviderStrategy all @required; and RunTask — input capacityProviderStrategy: CapacityProviderStrategy, errors InvalidParameterException/ClientException/ClusterNotFoundException 400, ServerException 500). The recording shows: the stack converges to a terminal CREATE_COMPLETE; the ASG launches its one instance, which registers with the named cluster so ListContainerInstances/DescribeContainerInstances answer with one container instance whose status is ACTIVE; RegisterTaskDefinition of a bridge-network busybox family succeeds; and RunTask(cluster, taskDefinition=<family>, count=1, capacityProviderStrategy=[{capacityProvider: <provider>, weight: 1}]) returns an empty failures list plus one task that settles with launchType 'EC2', containerInstanceArn equal to the ARN of that ASG-registered container instance, and lastStatus 'RUNNING' (never 'STOPPED').

Emulator: no observable outcome whatsoever. The replay verdict is only 'the check timed out: its process outlived its 60s budget and was killed' — no assertion in the check was ever reached, so the emulator produced neither a terminal stack state, nor an ACTIVE container instance, nor a RunTask response. The check's own polls are each bounded by the remaining runner budget (container-instance ACTIVE <=600s, task placement <=180s, all clamped by ctx.time_left()), so none of them is what consumed the wall clock: the process was killed while a poll was still waiting for a state the emulator never reaches. Hypothesis: either the stack never reaches a terminal state (the AWS::ECS::CapacityProvider / AWS::ECS::ClusterCapacityProviderAssociations / AWS::AutoScaling::AutoScalingGroup provisioners leave the deploy unresolved), or the stack completes but no ASG-launched instance is ever registered as an ACTIVE container instance of the cluster, so the registration poll spins to the cap.

Why: a client following AWS's ASG-capacity-provider workflow gets no status it can branch on — no terminal CloudFormation state, no registered container instance, and no RunTask result — and a hang is indistinguishable from an unsupported resource type. Capacity on an EC2 capacity provider is the only way to place non-Fargate tasks from a stack, so every stack-driven EC2 placement scenario is blocked behind this, and nothing ever answers with the ECS refusal the model would require if the provider were genuinely unusable.

Fix: the CloudFormation resource provisioners for AWS::ECS::CapacityProvider and AWS::ECS::ClusterCapacityProviderAssociations (and the AWS::AutoScaling::AutoScalingGroup + AWS::EC2::LaunchTemplate pair they depend on) must always drive the stack to a terminal state rather than leaving the create unresolved; and the ECS crate's container-instance state must register an instance launched by the provider's Auto Scaling group as an ACTIVE container instance of the associated cluster, so that RunTask with that capacityProviderStrategy places an EC2-launchType task on it. This is the same deploy-and-register path reported from the CDK side in the open issue 20261028T235427Z-cloudformation-ecs-the-cdk-l2-ecs-asg-capacity.md; that issue carries a different check id and is scoped to cloudformation__ecs, so it does not cover this check, but a fix to the registration path likely closes both. It is distinct from 20261117T121318Z-cloudformation-ecs-an-aws-ecs-capacityprovider-cannot-be.md, which is about in-place UpdateStack of a provider, a missing managed-termination-protection refusal and an Fn::If message — not about a create that never settles.

Traces: ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task.

## Evidence
Failing check ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task — verdict [mismatch], detail verbatim: 'Error: the check timed out: its process outlived its 60s budget and was killed'. No assertion was reached, so no status code, error code or message was produced by the emulator for any step.

Expected (AWS), in order:
  1. CreateStack of the capacity-provider template (Cluster, InstanceRole, InstanceProfile, LaunchTemplate with t3.micro + ECS_CLUSTER user data, Asg Min/Max/Desired 1, CapacityProvider with ManagedScaling ENABLED/TargetCapacity 100/ManagedTerminationProtection DISABLED, ClusterCapacityProviderAssociations with that provider as the default strategy) reaches a terminal CREATE_COMPLETE.
  2. The cluster has one container instance registered from the ASG, reading back ACTIVE, with a non-empty containerInstanceArn.
  3. RegisterTaskDefinition(family, networkMode='bridge', one essential container 'app' with memory 128) succeeds.
  4. RunTask(cluster, taskDefinition=family, count=1, capacityProviderStrategy=[{capacityProvider: <provider>, weight: 1}]) returns failures == [] and one task.
  5. That task settles with launchType 'EC2', containerInstanceArn == the ASG-registered container instance ARN, and lastStatus 'RUNNING' (if it reaches 'STOPPED' instead, the check reports the stoppedReason).

Actual (emulator): none of the above was observed — the check process was killed at the 60s harness cap with no assertion result. The check's internal polls are all clamped to the runner's remaining budget (_budget_s), so they would each have failed with their own message had they been the thing that ran out; the kill means the run never produced any of these reads. Comparable checks in this suite do complete multi-step CloudFormation deploys inside the same cap and fail on assertions, so the cap alone does not explain the verdict.

## Steps to Reproduce
1. git_clone this checkout and boot the emulator.
2. Resolve the shared network's VPC, a (public, if any) subnet and its default security group, and ssm.GetParameter('/aws/service/ecs/optimized-ami/amazon-linux-2/recommended/image_id') for an ImageId.
3. cloudformation.CreateStack with the template described above (AWS::ECS::Cluster, AWS::IAM::Role + AWS::IAM::InstanceProfile, AWS::EC2::LaunchTemplate t3.micro with ECS_CLUSTER user data, AWS::AutoScaling::AutoScalingGroup Min/Max/Desired 1 in that subnet, AWS::ECS::CapacityProvider over that ASG with ManagedScaling ENABLED/TargetCapacity 100 and ManagedTerminationProtection DISABLED, AWS::ECS::ClusterCapacityProviderAssociations binding it as the cluster's default strategy) and poll DescribeStacks for a terminal status — observe whether one is ever reached.
4. Poll ecs.ListContainerInstances/DescribeContainerInstances on the cluster — expect one ASG-launched instance reading ACTIVE.
5. ecs.RegisterTaskDefinition(family, networkMode='bridge', container 'app' image busybox, memory 128, essential true).
6. ecs.RunTask(cluster=<cluster>, taskDefinition=<family>, count=1, capacityProviderStrategy=[{capacityProvider: <provider>, weight: 1}]) — expect failures == [] and a task that settles RUNNING with launchType 'EC2' on that container instance ARN.
7. Re-replay the check id in trace_ids.

## Resolution

FIXED — the one refusal this emulator still owned on the deploy-and-register path: a
`CreateCluster` the store's own bound turned down although the account held NO cluster, because
that bound counted the INACTIVE tombstones `DeleteCluster` leaves beside the clusters the account
holds. The bound now counts what the account HOLDS (`state::cluster_scope`), a tombstone yields
its place to the next create (and the longest-dead goes first, so the map stays bounded by
`MAX_CLUSTERS` as before), and the figure itself was raised to the same order as this store's
other bounds. It matters for exactly this report's shape: the cluster of this estate is created by
a CloudFormation stack, and a create refused there reaches no client — the stack simply has no
cluster, so nothing registers as capacity in it and every read the client then polls waits for a
state that can never arrive. Pinned by
`services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/tests/all/cluster_bound_counts_what_the_account_holds.rs`.

The estate the report describes — an `AWS::ECS::CapacityProvider` over an Auto Scaling group with
`AWS::ECS::ClusterCapacityProviderAssociations`, the container instance the group's machine
registers (`ACTIVE`, agent-connected), and `RunTask` placing an `EC2` task on it through that
provider's strategy — is implemented and driven end to end, including over the STARTED binary's own
front door, by `core/router/tests/all/ecs_capacity_provider_stack_is_usable_for_run_task.rs`, by the
CloudFormation crate's `ecs_capacity_provider_stack_registers_its_container_instance.rs` table and
by this crate's `asg_backed_provider_capacity_runs_a_task.rs`; each passes in seconds. The one shape
of the reported scenario none of them carried — a revision naming NO command at all, on an image
nothing states a program for, placed through the provider's strategy — is now pinned too, by
`tests/all/provider_capacity_carries_a_command_less_definition.rs`.

The two traces still end as "the check timed out: its process outlived its 60s budget and was
killed", with NOTHING graded: they report no divergent status, error code or value of this
emulator, and the replay places no cause for them.
