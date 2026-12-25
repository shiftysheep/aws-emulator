Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task ecs.e2e-daemon-instance-join-schedules-task-consequence
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: f7d85b1fe24152297bf03ad6fd6c413141500f86

# ecs: a CloudFormation ASG-backed AWS::ECS::CapacityProvider estate never becomes usable for RunTask — the capacity-provider placement scenario reaches no verdict

> _Note: this issue was identified against the code base at commit `f7d85b1fe24152297bf03ad6fd6c413141500f86`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunTask

## Description
Cause 1 of 1: the CFN-deployed ASG-backed capacity provider never yields an ACTIVE container instance that RunTask can place an EC2 task on, and the whole scenario (deploy, place, tear down) never settles inside the runner's wall clock.
  AWS: recorded behavior only for the end-to-end sequence (Smithy models the pieces but not the lifecycle): a stack holding AWS::ECS::Cluster, an IAM instance role/profile, an EC2 LaunchTemplate whose UserData writes ECS_CLUSTER, an AutoScalingGroup at desired capacity 1, AWS::ECS::CapacityProvider (AutoScalingGroupProvider with ManagedScaling ENABLED, TargetCapacity 100) and AWS::ECS::ClusterCapacityProviderAssociations reaches CREATE_COMPLETE; ListContainerInstances/DescribeContainerInstances then report one container instance in status ACTIVE in that cluster; RunTask with capacityProviderStrategy=[{capacityProvider: <name>, weight: 1}] returns a task with no failures whose launchType is `EC2` and whose containerInstanceArn is that instance, and which reaches lastStatus RUNNING; DeleteStack then reaches DELETE_COMPLETE.
  Emulator: nothing in that sequence completes within the 60s the runner allows — `the check timed out: its process outlived its 60s budget and was killed`. The check caps each of its own waits to the runner's remaining time precisely so it can report which step stalled, so the kill means it was blocked in a call or cleanup wait that never returns (the stack_create_complete waiter, the ACTIVE-container-instance poll, or the stack delete wait, which is fixed at 400s). Hypothesis: the ASG instance never registers as a container instance of the cluster named in the launch template's UserData, so the capacity provider never has capacity and the stack never settles in either direction; the replay output states only that nothing settled.
  Why: a client that provisions EC2 capacity the supported way — an ASG-backed capacity provider wired to a cluster by CloudFormation — can never place a task on it: RunTask has no instance to place on, and the stack it created can neither finish nor be deleted, so the account is left holding resources.
  Fix: the ECS capacity-provider/container-instance state and its CloudFormation resource handlers (AWS::ECS::CapacityProvider and AWS::ECS::ClusterCapacityProviderAssociations) — an ASG-backed provider must register its ASG's instances as ACTIVE container instances of the associated cluster, make them placement candidates for RunTask with a capacityProviderStrategy (launchType EC2), and clear the association on delete so the stack reaches DELETE_COMPLETE.
  Traces: ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task.

## Evidence
Check ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task.
Expected: CreateStack → stack_create_complete; an ACTIVE container instance ARN in the cluster; RunTask(capacityProviderStrategy=[{capacityProvider, weight 1}]) with no failures; DescribeTasks reports launchType `EC2`, containerInstanceArn equal to that instance, lastStatus `RUNNING`; cleanup DeleteStack → DELETE_COMPLETE.
Actual: `the check timed out: its process outlived its 60s budget and was killed`. The check's own waits are capped to the runner's remaining budget (`_budget_s`) so that an exceeded wait fails with its own message; the kill instead shows it was still blocked, so the estate never settled and none of the RunTask placement assertions was reached.

## Steps to Reproduce
1. CreateStack with: AWS::ECS::Cluster, an IAM role + instance profile with AmazonEC2ContainerServiceforEC2Role, an EC2 LaunchTemplate (t3.micro, ECS-optimized AMI, UserData `echo ECS_CLUSTER=<cluster> >> /etc/ecs/ecs.config`), an AutoScalingGroup Min/Max/Desired 1, an AWS::ECS::CapacityProvider over that ASG (ManagedScaling ENABLED, TargetCapacity 100) and AWS::ECS::ClusterCapacityProviderAssociations binding it to the cluster with a default strategy.
2. Wait for the stack to reach CREATE_COMPLETE.
3. Poll ListContainerInstances/DescribeContainerInstances on the cluster for an ACTIVE container instance.
4. RegisterTaskDefinition (networkMode bridge, busybox, memory 128) and RunTask with capacityProviderStrategy naming the provider.
5. Observe that the sequence never settles: no ACTIVE container instance / no placed RUNNING task, and the scenario is killed at the runner's budget.
6. Replay: ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task.
