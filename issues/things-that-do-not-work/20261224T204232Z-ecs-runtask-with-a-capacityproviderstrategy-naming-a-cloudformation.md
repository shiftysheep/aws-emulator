Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task ecs.e2e-daemon-instance-join-schedules-task-consequence ecs.exec-disabled-task-session-rejected-while-enabled-streams ecs.exec-enabled-task-reports-an-execute-command-agent-on-every-container
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 40f4d96ee6941924997fa6713444eab51237a03b

# ecs: RunTask with a capacityProviderStrategy naming a CloudFormation ASG-backed capacity provider never yields a placed, RUNNING task

> _Note: this issue was identified against the code base at commit `40f4d96ee6941924997fa6713444eab51237a03b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunTask

## Description
Cause 1 of 1: a cluster whose capacity comes from a CloudFormation AWS::ECS::CapacityProvider over an ASG never produces a usable container instance / placed task, so RunTask with that capacityProviderStrategy reaches no RUNNING task.

AWS: RunTask (Smithy: RunTask.capacityProviderStrategy -> CapacityProviderStrategy, RunTask.cluster, output tasks/failures; refusals are modeled as ClientException/InvalidParameterException/ClusterNotFoundException, all 400) returns 200 with one task and an empty failures list, and the task then becomes visible with launchType EC2, containerInstanceArn equal to the ACTIVE container instance the ASG registered, and lastStatus RUNNING. Before that, DescribeContainerInstances/ListContainerInstances on the cluster reports one ACTIVE container instance registered by the ASG's instance (measured well inside the check's 600s wait).

Emulator: the check never reaches its launchType/containerInstanceArn/lastStatus assertions — it is killed at the suite's 60s process budget while waiting ("the check timed out: its process outlived its 60s budget and was killed"). Either the ASG-backed capacity provider never registers an ACTIVE container instance into the cluster, or the task RunTask places on it never advances to RUNNING; in both cases nothing settles and no error is returned.

Why: a client that provisions EC2 capacity through a CloudFormation capacity provider and then launches work with capacityProviderStrategy is left with a cluster that reports no capacity and a task that never runs, with no refusal to explain it — the ASG-backed capacity path is unusable end to end.

Fix: the capacity-provider/container-instance registration that an ASG-backed AWS::ECS::CapacityProvider plus ClusterCapacityProviderAssociations must produce in cluster state, and the task state machine that advances a task placed by capacityProviderStrategy on an EC2 container instance to RUNNING.

Related but not covering: 20261222T113215Z-ecs-2-net-new-causes-a-fargate-task.md mentions a CloudFormation ASG-backed capacity provider on this surface, but it does not carry this check's replay key, so this failure is filed rather than assumed covered.

Traces: ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task.

## Evidence
Suite report, ### ecs:
  [mismatch] ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task
  Error: the check timed out: its process outlived its 60s budget and was killed

Expected: an ACTIVE container instance arn for the ASG-backed capacity provider, then RunTask(capacityProviderStrategy=[{capacityProvider: <cp>, weight: 1}]) returning no failures and a task that reads launchType EC2, containerInstanceArn == that instance, lastStatus RUNNING.
Actual: the wait for the ACTIVE container instance / placed task never completes; the check is killed while polling, so no task state is ever produced.

## Steps to Reproduce
1. CreateStack with AWS::ECS::Cluster, an IAM instance role/profile, an AWS::EC2::LaunchTemplate writing ECS_CLUSTER into /etc/ecs/ecs.config, an AWS::AutoScaling::AutoScalingGroup (Min/Max/Desired 1), an AWS::ECS::CapacityProvider over that ASG, and ClusterCapacityProviderAssociations binding it to the cluster.
2. Poll ListContainerInstances/DescribeContainerInstances on the cluster for an ACTIVE container instance.
3. RegisterTaskDefinition with networkMode bridge and one 128 MiB container.
4. RunTask(cluster, taskDefinition, count=1, capacityProviderStrategy=[{capacityProvider: <cp name>, weight: 1}]) and poll DescribeTasks for lastStatus/launchType/containerInstanceArn.
5. Neither the ACTIVE container instance nor a RUNNING task appears.
