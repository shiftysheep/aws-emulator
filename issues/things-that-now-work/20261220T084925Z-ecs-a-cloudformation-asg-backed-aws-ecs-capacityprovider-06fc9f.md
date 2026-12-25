Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task ecs.e2e-daemon-instance-join-schedules-task-consequence ecs.exec-disabled-task-session-rejected-while-enabled-streams
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 129d6a06bf6e85c35ddd8abd673a368617c1a816

# ecs: a CloudFormation ASG-backed AWS::ECS::CapacityProvider estate still never becomes usable for RunTask — no ACTIVE container instance appears and the placement scenario reaches no verdict

> _Note: this issue was identified against the code base at commit `129d6a06bf6e85c35ddd8abd673a368617c1a816`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunTask

## Description
Cause 1 of 1: a CloudFormation stack that provisions an ECS cluster, an EC2 LaunchTemplate whose UserData writes ECS_CLUSTER, an AutoScalingGroup at desired capacity 1, an AWS::ECS::CapacityProvider over that ASG and an AWS::ECS::ClusterCapacityProviderAssociations never yields an ACTIVE container instance in the cluster, so RunTask with that capacityProviderStrategy has nothing to place on; the whole deploy/place/tear-down sequence is killed at the runner's 60 s wall clock with no assertion reached.
  AWS: recorded behavior only for the end-to-end sequence; the pieces are modelled. Smithy: ecs RunTask.capacityProviderStrategy of CapacityProviderStrategyItem{capacityProvider (required), weight 0-1000, base 0-100000}; the shape's own documentation states that only capacity providers already associated with a cluster and in ACTIVE or UPDATING status can be used in a strategy, and that an Auto Scaling group capacity provider must already be created. Recorded AWS behavior: the stack reaches CREATE_COMPLETE; ListContainerInstances/DescribeContainerInstances then report one container instance with status `ACTIVE` in that cluster; RunTask with capacityProviderStrategy=[{capacityProvider: <name>, weight: 1}] returns a task with an empty `failures` list whose `launchType` is `EC2` and whose `containerInstanceArn` equals that instance's ARN, and the task reaches lastStatus `RUNNING`; DeleteStack then reaches DELETE_COMPLETE.
  Emulator: nothing in that sequence completes — the replay reports `the check timed out: its process outlived its 60s budget and was killed`. The check caps each of its own waits to the runner's remaining budget precisely so an exceeded wait fails with its own quoted message, so a kill shows it was still blocked inside a call or a poll that never returns a terminal value (the stack-create waiter, the ACTIVE-container-instance poll, or the stack-delete wait). Hypothesis: the ASG instance is never registered as a container instance of the cluster named in the launch template's UserData, so the capacity provider never holds capacity and neither the placement nor the stack lifecycle settles; the replay output states only that nothing settled.
  Why: a client that provisions EC2 capacity the supported way — an ASG-backed capacity provider wired to a cluster by CloudFormation — can never place a task on it. RunTask has no placement candidate, DescribeTasks never reports launchType EC2 on the ASG instance, and the stack it created neither finishes nor deletes, leaving resources behind.
  Fix: the ECS capacity-provider / container-instance state and the CloudFormation resource handlers for AWS::ECS::CapacityProvider and AWS::ECS::ClusterCapacityProviderAssociations — an ASG-backed provider must register its ASG's instances as ACTIVE container instances of the associated cluster, make them placement candidates for RunTask with a capacityProviderStrategy (launchType EC2), and release the association on delete so the stack reaches DELETE_COMPLETE.
  Traces: ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task.

Related open issues describing the same check that the suite did not mark as owning its replay key in this run: 20261218T150504Z-ecs-a-cloudformation-provisioned-asg-backed-capacity-provider.md, 20261219T103423Z-ecs-a-cloudformation-provisioned-asg-backed-capacity-provider-de1159.md, 20261219T150317Z-ecs-a-cloudformation-asg-backed-aws-ecs-capacityprovider.md, 20261218T111255Z-ecs-3-net-new-causes-updategateway-answers-accessdeniedexception.md.

## Evidence
Check ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task.
Expected (AWS): CreateStack → stack_create_complete; an ACTIVE container instance ARN in the cluster; RegisterTaskDefinition (networkMode bridge, busybox, memory 128) then RunTask(cluster, taskDefinition, count 1, capacityProviderStrategy=[{capacityProvider: <cp>, weight: 1}]) returns no `failures`; DescribeTasks reports `launchType` == `EC2`, `containerInstanceArn` equal to the ASG-registered instance and `lastStatus` == `RUNNING`; cleanup DeleteStack → DELETE_COMPLETE.
Actual (emulator): `the check timed out: its process outlived its 60s budget and was killed`. The check's waits are bounded to the runner's remaining budget and raise their own messages when exceeded, so the kill shows the emulator was still blocked: no ACTIVE container instance ever appeared and none of the RunTask placement assertions was reached.

## Steps to Reproduce
1. ssm GetParameter /aws/service/ecs/optimized-ami/amazon-linux-2/recommended/image_id for an ECS-optimized AMI.
2. CreateStack with AWS::ECS::Cluster, an IAM role + instance profile carrying AmazonEC2ContainerServiceforEC2Role, an AWS::EC2::LaunchTemplate (t3.micro, that AMI, UserData `echo ECS_CLUSTER=<cluster> >> /etc/ecs/ecs.config`), an AWS::AutoScaling::AutoScalingGroup with Min/Max/Desired 1, an AWS::ECS::CapacityProvider over that ASG (ManagedScaling ENABLED, TargetCapacity 100) and AWS::ECS::ClusterCapacityProviderAssociations binding it to the cluster.
3. Wait for CREATE_COMPLETE.
4. Poll ListContainerInstances / DescribeContainerInstances on the cluster for a container instance with status ACTIVE.
5. RegisterTaskDefinition (networkMode bridge, busybox:1.36, memory 128) and RunTask with capacityProviderStrategy=[{capacityProvider: <cp>, weight: 1}].
6. DescribeTasks and observe launchType, containerInstanceArn and lastStatus.
7. Observe that no ACTIVE container instance appears, no task is placed, and the scenario is killed at the runner's 60 s budget.
8. Replay: ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task.
