Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task ecs.e2e-daemon-instance-join-schedules-task-consequence
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: e8d8a1324c7f6b7626b1fc935b912fa7f0b64e84

# ecs: a CFN-declared ASG-backed capacity provider never becomes usable for RunTask — the deploy → container-instance-registration → RunTask path reaches no observable state and the check is killed at the harness cap (1 cause)

> _Note: this issue was identified against the code base at commit `e8d8a1324c7f6b7626b1fc935b912fa7f0b64e84`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunTask

## Description
One root cause, grounded in the single failing behavioral check the suite lists under '### ecs' that it marks neither ALREADY FILED nor OWNED (a timed-out check carries no replay key, so the ownership index could not bind it to an existing issue).

Cause 1 of 1 — an EC2 capacity provider declared from CloudFormation never reaches the state RunTask needs, so the whole ASG-capacity-provider workflow is unobservable. Failing check id for this cause: ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task.

AWS:      Smithy (services/service-com-amazonaws-ecs-amazonec2containerservicev20141113) — RunTask input member capacityProviderStrategy targets CapacityProviderStrategy, taskDefinition is @required; its modelled errors are AccessDeniedException 403, BlockedException / ClientException / ClusterNotFoundException / ConflictException / InvalidParameterException / PlatformTaskDefinitionIncompatibilityException / PlatformUnknownException / UnsupportedFeatureException at 400 and ServerException at 500; output carries tasks + failures. Smithy: ContainerInstanceStatus enum = [ACTIVE, DRAINING, REGISTERING, DEREGISTERING, REGISTRATION_FAILED]. The sequencing is recorded behavior only: the recording shows a stack declaring AWS::ECS::Cluster + AWS::IAM::Role/InstanceProfile + AWS::EC2::LaunchTemplate (ECS_CLUSTER user data) + AWS::AutoScaling::AutoScalingGroup (Min/Max/Desired 1) + AWS::ECS::CapacityProvider (AutoScalingGroupProvider, ManagedScaling ENABLED, TargetCapacity 100, ManagedTerminationProtection DISABLED) + AWS::ECS::ClusterCapacityProviderAssociations converging to a terminal CREATE_COMPLETE; the ASG-launched instance then registering so ListContainerInstances/DescribeContainerInstances answer with one container instance at status ACTIVE; RegisterTaskDefinition of a bridge-network family succeeding; and RunTask(cluster, taskDefinition=<family>, count=1, capacityProviderStrategy=[{capacityProvider: <provider>, weight: 1}]) answering 200 with failures == [] and one task that settles with launchType 'EC2', containerInstanceArn equal to that ASG-registered instance's ARN and lastStatus 'RUNNING' (never 'STOPPED'). Cluster name, provider name, family, instance ARN and task ARN are values taken from the request and the emulator's state; the requirement is that each of those states is reached and readable, and that if the provider is genuinely unusable RunTask refuses with one of the modelled 400 errors rather than never answering.

Emulator: no observable outcome at all. The replay verdict is only 'the check timed out: its process outlived its 60s budget and was killed' — no assertion in the check was reached, so the emulator produced neither a terminal stack state, nor an ACTIVE container instance, nor any RunTask response (no status, no error code, no message). Every wait inside the check is itself bounded and clamped to the runner's remaining budget (container-instance ACTIVE <= 600s via _budget_s, task placement <= 180s), so each would have raised its own description had it been the thing that expired; the process was killed while a poll still waited on a state the emulator never reaches. Other multi-step CloudFormation deploy checks in this same replay do finish inside the same cap and fail on assertions, so the cap alone does not explain the verdict. Hypothesis (stated by neither the model nor any captured response): either the AWS::ECS::CapacityProvider / AWS::ECS::ClusterCapacityProviderAssociations / AWS::AutoScaling::AutoScalingGroup provisioners leave the create unresolved, or the stack completes but no ASG-launched instance is ever registered as an ACTIVE container instance of the cluster.

Why:      a client following the documented ASG-capacity-provider workflow gets no status it can branch on — no terminal CloudFormation state, no registered container instance, no RunTask result — and a hang is indistinguishable from an unsupported resource type, which is strictly worse than a wrong answer because no retry or error path is taken. An EC2 capacity provider is the only way to place non-Fargate tasks declared from a stack, so every stack-driven EC2 placement scenario is blocked behind it.

Fix:      the CloudFormation resource provisioners for AWS::ECS::CapacityProvider and AWS::ECS::ClusterCapacityProviderAssociations (and the AWS::EC2::LaunchTemplate + AWS::AutoScaling::AutoScalingGroup pair they depend on) must always drive the stack create to a terminal state instead of leaving it unresolved; and the ECS crate's container-instance state must register an instance launched by the provider's Auto Scaling group as an ACTIVE container instance of the associated cluster, so that RunTask's handler places an EC2-launchType task on it (or refuses with a modelled 400 error).

Traces:   ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task (verdict [mismatch], detail 'the check timed out: its process outlived its 60s budget and was killed'). Open issues a fixer should read but which the suite did NOT bind to this failure, so they do not cover it: 20261225T073319Z-ecs-a-cfn-declared-asg-backed-capacity-provider-91b87a.md and 20261225T045644Z-ecs-a-cfn-declared-asg-backed-capacity-provider.md both describe this same deploy-and-register path and name this check in their trace ids (a timeout carries no replay key, so the ownership index could not bind it; closing one should close all three); 20261028T235427Z-cloudformation-ecs-the-cdk-l2-ecs-asg-capacity.md reports the CDK-side variant under a different service token; 20261117T121318Z-cloudformation-ecs-an-aws-ecs-capacityprovider-cannot-be.md is about in-place UpdateStack of a provider, not a create that never settles.

## Evidence
Failing check ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task — verdict [mismatch], detail verbatim: 'Error: the check timed out: its process outlived its 60s budget and was killed'. No assertion was reached, so the emulator produced no HTTP status, error code or message for any step.

Expected (AWS), in order:
  1. CreateStack of the capacity-provider template reaches a terminal CREATE_COMPLETE.
  2. ListContainerInstances/DescribeContainerInstances on the cluster answer with one ASG-launched container instance whose status is 'ACTIVE' (ContainerInstanceStatus enum) and whose containerInstanceArn is non-empty.
  3. RegisterTaskDefinition(family, networkMode='bridge', one essential container with memory 128) succeeds.
  4. RunTask(cluster, taskDefinition=family, count=1, capacityProviderStrategy=[{capacityProvider: <provider>, weight: 1}]) answers 200 with failures == [] and exactly one task.
  5. That task settles with launchType 'EC2', containerInstanceArn == the ASG-registered container instance ARN, and lastStatus 'RUNNING'.

Actual (emulator): none of the above was observed; the process was killed at the harness cap with no assertion result. The requirement is the reachability of those states and the RunTask response shape (failures empty, launchType 'EC2', lastStatus 'RUNNING'), not the particular cluster name, provider name, instance ARN or task ARN any one run mints.

## Steps to Reproduce
1. git_clone the checkout and boot the emulator.
2. Resolve the shared network's VPC, a subnet and its default security group, and ssm.GetParameter('/aws/service/ecs/optimized-ami/amazon-linux-2/recommended/image_id') for an ImageId.
3. cloudformation.CreateStack with a template containing AWS::ECS::Cluster, AWS::IAM::Role + AWS::IAM::InstanceProfile, AWS::EC2::LaunchTemplate (t3.micro, ECS_CLUSTER user data), AWS::AutoScaling::AutoScalingGroup Min/Max/Desired 1 in that subnet, AWS::ECS::CapacityProvider over that ASG (ManagedScaling ENABLED, TargetCapacity 100, ManagedTerminationProtection DISABLED) and AWS::ECS::ClusterCapacityProviderAssociations binding it as the cluster's default strategy; poll DescribeStacks for a terminal status.
4. Poll ecs.ListContainerInstances / ecs.DescribeContainerInstances on the cluster — expect one instance reading status 'ACTIVE'.
5. ecs.RegisterTaskDefinition(family, networkMode='bridge', one essential container, memory 128).
6. ecs.RunTask(cluster=<cluster>, taskDefinition=<family>, count=1, capacityProviderStrategy=[{capacityProvider: <provider>, weight: 1}]) — expect failures == [] and a task settling RUNNING with launchType 'EC2' on that container instance ARN.
7. Re-replay the check id in trace_ids.
