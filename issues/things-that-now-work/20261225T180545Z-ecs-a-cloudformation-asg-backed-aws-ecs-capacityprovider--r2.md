Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task ecs.e2e-daemon-instance-join-schedules-task-consequence
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 0abba6cd2e86d8f3b9f5cf06b92835c41ae1f1f7

# ecs: a CloudFormation ASG-backed AWS::ECS::CapacityProvider never becomes usable — no ACTIVE container instance and no RUNNING task for RunTask with that capacityProviderStrategy, and the sequence never settles

> _Note: this issue was identified against the code base at commit `0abba6cd2e86d8f3b9f5cf06b92835c41ae1f1f7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunTask

## Description
Cause 1 of 1: a CloudFormation stack declaring an AWS::ECS::Cluster, an AutoScalingGroup, an AWS::ECS::CapacityProvider over that ASG and ClusterCapacityProviderAssociations never produces usable capacity: no ACTIVE container instance appears in the cluster and RunTask with that capacityProviderStrategy never yields a placed, RUNNING task. The sequence neither succeeds nor is refused — it never settles.

AWS: Smithy (com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113): RunTask.capacityProviderStrategy -> CapacityProviderStrategy, output tasks/failures; refusals on this path are modeled as ClientException / InvalidParameterException / ClusterNotFoundException, all HTTP 400. Recorded behavior: once the stack is CREATE_COMPLETE, the ASG's instance registers into the named cluster and ListContainerInstances/DescribeContainerInstances report one ACTIVE container instance; RunTask(cluster, taskDefinition, count=1, capacityProviderStrategy=[{capacityProvider: <cp>, weight: 1}]) then answers HTTP 200 with one task and an empty failures list, and that task reads launchType EC2, containerInstanceArn equal to the ASG-registered instance, and lastStatus RUNNING.

Emulator: the check never reaches those assertions — it is killed at the suite's process budget ("the check timed out: its process outlived its 60s budget and was killed"). The check's own waits are capped to the runner's remaining time and would each fail with their own assertion message, so the stall is a state that never converges rather than a poll reporting its own expiry: either the ASG-backed capacity provider registers no ACTIVE container instance into the cluster, or the task placed through capacityProviderStrategy never advances to RUNNING. No error is returned in either case.

Why: a client that provisions EC2 capacity through a CloudFormation capacity provider and then launches work with capacityProviderStrategy sees a cluster that reports no capacity and a task that never runs, with no refusal explaining why — the ASG-backed capacity path is unusable end to end, and a caller cannot distinguish "still converging" from "will never converge".

Fix: the container-instance registration an ASG-backed AWS::ECS::CapacityProvider plus ClusterCapacityProviderAssociations must produce in ECS cluster state, and the task state machine that advances a task placed by capacityProviderStrategy on an EC2 container instance to RUNNING.

Already-open issues naming this surface: 20261224T204232Z-ecs-runtask-with-a-capacityproviderstrategy-naming-a-cloudformation.md already lists this check id in its Issue-Trace-Ids, and 20261222T141739Z, 20261223T085259Z, 20261223T181125Z and 20261224T042242Z describe the same surface. The replay report did NOT mark this failing check "ALREADY FILED" or "OWNED by" any of them, so it is filed here rather than assumed covered; if those issues are still open, treat this as the same work item and close them together.

Traces: ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task.

## Evidence
Suite report, ### ecs:
  [mismatch] ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task
  Error: the check timed out: its process outlived its 60s budget and was killed

Expected: an ACTIVE container instance ARN for the ASG-backed capacity provider, then RunTask(capacityProviderStrategy=[{capacityProvider: <cp>, weight: 1}]) returning HTTP 200 with no failures and a task reading launchType EC2, containerInstanceArn == that instance, lastStatus RUNNING.
Actual: the wait for an ACTIVE container instance / placed RUNNING task never completes and no refusal is returned; the check process is killed while polling, so no task state is ever produced.

## Steps to Reproduce
1. CreateStack with: AWS::ECS::Cluster, an IAM role + instance profile, an AWS::EC2::LaunchTemplate whose UserData writes ECS_CLUSTER=<cluster> into /etc/ecs/ecs.config, an AWS::AutoScaling::AutoScalingGroup (Min/Max/Desired = 1) over that launch template, an AWS::ECS::CapacityProvider over that ASG (ManagedScaling ENABLED, TargetCapacity 100, ManagedTerminationProtection DISABLED), and AWS::ECS::ClusterCapacityProviderAssociations binding the provider to the cluster with a default strategy.
2. Poll ListContainerInstances / DescribeContainerInstances on the cluster for an ACTIVE container instance.
3. RegisterTaskDefinition with networkMode bridge and one 128 MiB essential container.
4. RunTask(cluster, taskDefinition, count=1, capacityProviderStrategy=[{capacityProvider: <cp name>, weight: 1}]).
5. Poll DescribeTasks for lastStatus / launchType / containerInstanceArn: neither the ACTIVE container instance nor a RUNNING task ever appears, and nothing is refused.
