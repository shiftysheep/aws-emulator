Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task ecs.e2e-daemon-instance-join-schedules-task-consequence
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: b522b390b3e919458bc4575430b9d7de77e6b682

# ecs: a CloudFormation-declared ASG-backed capacity provider still never becomes usable for RunTask — the deploy → container-instance-registration → RunTask path reaches no verdict and the check is killed at the 60s cap (1 cause)

> _Note: this issue was identified against the code base at commit `b522b390b3e919458bc4575430b9d7de77e6b682`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunTask

## Description
One net-new root cause under the `### ecs` heading of this replay: the only failing check the suite lists there that it marks neither ALREADY FILED nor OWNED (a timed-out check carries no replay key, so the ownership index could bind it to no issue).

Cause 1 of 1: an EC2 capacity provider declared from a CloudFormation stack never reaches the state RunTask needs, so the whole ASG-capacity-provider placement workflow stays unobservable. Failing check id: ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task.

AWS:      Smithy (com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113) — RunTask input: taskDefinition @required, capacityProviderStrategy: CapacityProviderStrategy (list), cluster/count optional; output carries tasks + failures; modelled errors AccessDeniedException 403, BlockedException / ClientException / ClusterNotFoundException / ConflictException / InvalidParameterException / PlatformTaskDefinitionIncompatibilityException / PlatformUnknownException / UnsupportedFeatureException at 400 (httpError defaulted) and ServerException at 500. DescribeContainerInstances returns containerInstances + failures with the same 400/403/500 set; container-instance status is the ContainerInstanceStatus enum (ACTIVE, DRAINING, REGISTERING, DEREGISTERING, REGISTRATION_FAILED) and the placed task's launchType is the LaunchType enum value EC2. The sequencing is recorded behavior only: a stack of AWS::ECS::Cluster + AWS::IAM::Role/InstanceProfile + AWS::EC2::LaunchTemplate (ECS_CLUSTER user data) + AWS::AutoScaling::AutoScalingGroup (Min/Max/Desired 1) + AWS::ECS::CapacityProvider (ManagedScaling ENABLED, TargetCapacity 100) + AWS::ECS::ClusterCapacityProviderAssociations reaches a terminal CREATE_COMPLETE; the ASG-launched instance then registers so ListContainerInstances/DescribeContainerInstances answer with one instance at status 'ACTIVE'; RegisterTaskDefinition of a bridge-network family succeeds; and RunTask(cluster, taskDefinition=<family>, count=1, capacityProviderStrategy=[{capacityProvider: <provider>, weight: 1}]) answers 200 with failures == [] and one task that settles launchType 'EC2', containerInstanceArn equal to that instance's ARN and lastStatus 'RUNNING'. Cluster/provider/family names and ARNs are values from the request and the emulator's own state; the requirement is that each state is reached and readable, and that a genuinely unusable provider is refused with one of the modelled 400 errors rather than never answered.
Emulator: no observable outcome at all. The only replay output is the verdict `Error: the check timed out: its process outlived its 60s budget and was killed` — no assertion was reached, so the emulator produced neither a terminal stack status, nor an ACTIVE container instance, nor any RunTask response (no HTTP status, no error code, no message). Every wait inside the check is bounded and clamped to the runner's remaining budget (container-instance ACTIVE <= 600s via _budget_s, task placement bounded likewise), so an expiry would have surfaced its own assertion text; the process was instead killed while a poll still waited on a state the emulator never reaches. Other CloudFormation deploy checks in this same replay finish inside the same cap and fail on assertions, so the cap alone does not explain the verdict.
Why:      a client following the documented ASG-capacity-provider workflow gets no status it can branch on — no terminal CloudFormation state, no registered container instance, no RunTask result. A hang is indistinguishable from an unsupported resource type and strictly worse than a wrong answer, because no retry or error path is ever taken; SDK waiters and CFN/CDK deploys block to their own client timeout. An EC2 capacity provider is the only way to place non-Fargate tasks declared from a stack, so every stack-driven EC2 placement scenario is blocked behind this.
Fix:      the CloudFormation resource provisioners for AWS::ECS::CapacityProvider and AWS::ECS::ClusterCapacityProviderAssociations (with the AWS::EC2::LaunchTemplate + AWS::AutoScaling::AutoScalingGroup pair they depend on) must always drive the stack create to a terminal state, and the ECS crate's container-instance state must register an instance launched by the provider's Auto Scaling group as an ACTIVE container instance of the associated cluster, so RunTask's handler either places an EC2-launchType task on it or refuses with one of its modelled 400 errors.
Traces:   ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task (verdict [mismatch]). Open issues a fixer should read but which the suite bound to NO failure here, so none of them covers it: 20261226T034355Z-ecs-a-cloudformation-declared-asg-backed-capacity-provider.md, 20261226T022111Z-ecs-a-cfn-declared-asg-backed-capacity-provider-125e88.md and 20261028T235427Z-cloudformation-ecs-the-cdk-l2-ecs-asg-capacity.md all describe this same deploy-and-register path and name this check (or its CDK variant) in their trace ids — a timeout carries no replay key, so the ownership index could not bind it, and closing one should close all of them; 20261117T121318Z-cloudformation-ecs-an-aws-ecs-capacityprovider-cannot-be.md concerns in-place UpdateStack of a provider, not a create that never becomes usable; 20261227T204656Z-ecs-4-net-new-causes-awsvpc-task-enis.md covers awsvpc ENI attachment under the same heading.

## Evidence
Failing check ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task — verdict [mismatch], detail verbatim: `Error: the check timed out: its process outlived its 60s budget and was killed`. No assertion was reached, so the emulator produced no HTTP status, error code or message for any step.

Expected (AWS), in order:
  1. CreateStack of the capacity-provider template reaches a terminal CREATE_COMPLETE.
  2. ListContainerInstances / DescribeContainerInstances on the cluster answer with one ASG-launched container instance whose status is 'ACTIVE' and whose containerInstanceArn is non-empty.
  3. RegisterTaskDefinition(family, networkMode='bridge', one essential container) succeeds.
  4. RunTask(cluster, taskDefinition=family, count=1, capacityProviderStrategy=[{capacityProvider: <provider>, weight: 1}]) answers 200 with failures == [] and exactly one task.
  5. That task settles launchType 'EC2', containerInstanceArn == the registered instance's ARN, lastStatus 'RUNNING' (not 'STOPPED' with a stoppedReason).
  Alternatively, if the provider is genuinely unusable, RunTask refuses with a modelled 400 error (InvalidParameterException / ClientException / UnsupportedFeatureException) naming the capacity provider from the request.

Actual (emulator): none of the above was observed; the check process was killed at the harness cap with no assertion result — no terminal stack status, no container instance, no RunTask response. The requirement is the reachability of those states and the RunTask response shape (failures empty, launchType 'EC2', lastStatus 'RUNNING'), not the particular cluster name, provider name, instance ARN or task ARN any one run mints.

## Steps to Reproduce
1. git_clone this checkout and boot the emulator.
2. Resolve the shared network's VPC, a subnet and its default security group, and ssm.GetParameter('/aws/service/ecs/optimized-ami/amazon-linux-2/recommended/image_id') for an ImageId.
3. cloudformation.CreateStack with AWS::ECS::Cluster, AWS::IAM::Role + AWS::IAM::InstanceProfile, AWS::EC2::LaunchTemplate (t3.micro, ECS_CLUSTER user data), AWS::AutoScaling::AutoScalingGroup Min/Max/Desired 1 in that subnet, AWS::ECS::CapacityProvider over that ASG (ManagedScaling ENABLED, TargetCapacity 100, ManagedTerminationProtection DISABLED) and AWS::ECS::ClusterCapacityProviderAssociations binding it as the cluster's default strategy; poll DescribeStacks for a terminal status.
4. Poll ecs.ListContainerInstances / ecs.DescribeContainerInstances on the cluster — expect exactly one instance reading status 'ACTIVE'.
5. ecs.RegisterTaskDefinition(family, networkMode='bridge', one essential container, memory 128).
6. ecs.RunTask(cluster=<cluster>, taskDefinition=<family>, count=1, capacityProviderStrategy=[{capacityProvider: <provider>, weight: 1}]) — expect failures == [] and a task settling RUNNING with launchType 'EC2' on that container instance ARN.
7. Observe instead that no step answers and the check is killed at the 60s cap; re-replay the check id in trace_ids to confirm a fix.
