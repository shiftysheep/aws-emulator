Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task ecs.e2e-daemon-instance-join-schedules-task-consequence
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 8818c36c7c7ca3c25bd0ffe728772382d4e2ac29

# ecs: a CloudFormation ASG-backed AWS::ECS::CapacityProvider never registers an agent-connected container instance, so RunTask with its capacityProviderStrategy never places a task (check killed at its 60 s budget)

> _Note: this issue was identified against the code base at commit `8818c36c7c7ca3c25bd0ffe728772382d4e2ac29`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunTask

## Description
Cause 1 of 1: an ASG-backed ECS capacity provider created through CloudFormation and associated to a cluster never yields an ACTIVE, agent-connected container instance, so the EC2 placement path behind RunTask(capacityProviderStrategy=...) never settles and the scenario is killed before it can grade anything.

AWS: Smithy models ECS RunTask with input member capacityProviderStrategy -> CapacityProviderStrategy (list of CapacityProviderStrategyItem{capacityProvider, weight, base}), output tasks/failures, errors ClientException/ClusterNotFoundException/InvalidParameterException (400), AccessDeniedException (403), ServerException (500); ContainerInstance carries status and agentConnected; Task carries lastStatus, launchType and containerInstanceArn. On real AWS, an AWS::AutoScaling::AutoScalingGroup referenced by an AWS::ECS::CapacityProvider launches an instance from the launch template whose UserData writes ECS_CLUSTER=<cluster> to /etc/ecs/ecs.config; that instance registers with the cluster, so ListContainerInstances(cluster, status="ACTIVE") returns its ARN and DescribeContainerInstances reports status "ACTIVE" with agentConnected true. RunTask naming that provider then returns tasks[0] with failures == [], and the task leaves PENDING for lastStatus "RUNNING" with launchType "EC2" and containerInstanceArn equal to that registered instance. Every one of those is a terminal outcome reached without operator action: AWS either converges or refuses, it never leaves the chain hanging.

Emulator: none of those states is ever reached. The check's process outlived its 60 s budget and was killed ('Error: the check timed out: its process outlived its 60s budget and was killed') with no verdict — neither the success assertions nor a recorded refusal. The check's own run-budget guards (_budget_s/_budget_spent, which convert a budget expiry into a 'not graded' TimeoutError) never fired, so the process was blocked inside a poll rather than returning an answer: either CreateStack never reaches CREATE_COMPLETE, or ListContainerInstances/DescribeContainerInstances never report an ACTIVE + agentConnected instance for the ASG-backed provider, or the task RunTask returned never leaves PENDING.

Why: a client that provisions EC2 capacity the documented way — CloudFormation ASG + AWS::ECS::CapacityProvider + AWS::ECS::ClusterCapacityProviderAssociations — and then calls RunTask against that provider gets a task that is accepted (no failures) but never becomes RUNNING and is never attributed to a container instance. The tasks_running waiter, and any orchestration polling DescribeTasks for lastStatus or DescribeContainerInstances for agentConnected, hangs forever instead of succeeding or being told why placement is impossible. There is no error code and no non-2xx for the client to handle: the call neither converges nor refuses.

Fix: the ECS capacity-provider / container-instance registration path and the EC2 placement path behind RunTask — the capacity provider's Auto Scaling group must register a container instance into the associated cluster (so ListContainerInstances/DescribeContainerInstances report it ACTIVE with agentConnected true), and RunTask's handler must place the task on that instance and advance it to RUNNING with launchType EC2 and that containerInstanceArn. If placement is genuinely impossible, the task must go STOPPED with a stoppedReason, or RunTask must return a failure entry, so the call reaches a terminal answer instead of hanging.

Note: several open issues describe the same family of symptoms but none carried this check's replay key, so the suite reported it as net-new rather than OWNED: 20261223T181125Z-ecs-a-cloudformation-asg-backed-aws-ecs-capacityprovider-a53672.md, 20261223T085259Z-ecs-a-cloudformation-asg-backed-aws-ecs-capacityprovider-aa5f3c.md, 20261222T141739Z-ecs-a-cloudformation-provisioned-asg-backed-aws-ecs-6a47b8.md, 20261222T030415Z-ecs-a-cloudformation-provisioned-asg-backed-aws-ecs.md, 20261220T084925Z-ecs-a-cloudformation-asg-backed-aws-ecs-capacityprovider-06fc9f.md, 20261219T150317Z-ecs-a-cloudformation-asg-backed-aws-ecs-capacityprovider.md, 20261218T150504Z-ecs-a-cloudformation-provisioned-asg-backed-capacity-provider.md and 20261117T121318Z-cloudformation-ecs-an-aws-ecs-capacityprovider-cannot-be.md. A fix must make this check converge, not merely be closed as a duplicate.

Traces: ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task.

## Evidence
Check: ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task (verdict: mismatch), listed under '### ecs' and marked neither ALREADY FILED nor OWNED.
Reported detail: 'Error: the check timed out: its process outlived its 60s budget and was killed'.

Expected (AWS), after the stack reaches CREATE_COMPLETE:
  - ListContainerInstances(cluster=<cluster>, status="ACTIVE") returns one container-instance ARN;
  - DescribeContainerInstances(cluster=<cluster>, containerInstances=[<arn>]) reports status == "ACTIVE" and agentConnected == true;
  - RunTask(cluster=<cluster>, taskDefinition=<family>, count=1, capacityProviderStrategy=[{capacityProvider:<cp>, weight:1}]) returns tasks[0] with failures == [];
  - DescribeTasks(cluster=<cluster>, tasks=[<taskArn>]) converges to lastStatus == "RUNNING", launchType == "EC2", containerInstanceArn == that ARN.
(The cluster name, provider name, task family and ARNs are generated per run; the requirement is the state transition, not any particular value.)

Actual (emulator): no status, no error code and no non-2xx response — the sequence never reaches any terminal state inside the run budget and the process is killed. The check's 'run budget ended first; not graded' path never fired, so the block is in a poll: ListContainerInstances/DescribeContainerInstances never report an ACTIVE agent-connected instance and/or DescribeTasks never leaves PENDING.

## Steps to Reproduce
1. git_clone this checkout and boot the emulator.
2. Resolve a VPC subnet and its default security group, and read /aws/service/ecs/optimized-ami/amazon-linux-2/recommended/image_id from SSM GetParameter.
3. CreateStack with a template containing: AWS::ECS::Cluster; AWS::IAM::Role + AWS::IAM::InstanceProfile (AmazonEC2ContainerServiceforEC2Role); AWS::EC2::LaunchTemplate (t3.micro, that AMI, UserData writing ECS_CLUSTER=<cluster> to /etc/ecs/ecs.config); AWS::AutoScaling::AutoScalingGroup (Min/Max/Desired 1) in that subnet; AWS::ECS::CapacityProvider referencing the ASG with ManagedScaling ENABLED / TargetCapacity 100 and ManagedTerminationProtection DISABLED; AWS::ECS::ClusterCapacityProviderAssociations binding the provider to the cluster as its default strategy. Wait for CREATE_COMPLETE.
4. Poll ListContainerInstances(cluster, status="ACTIVE") and DescribeContainerInstances until one instance reports status ACTIVE with agentConnected true — observe it never does.
5. RegisterTaskDefinition with networkMode "bridge" and one busybox container (memory 128, command sleep 300).
6. RunTask(cluster, taskDefinition=<family>, count=1, capacityProviderStrategy=[{capacityProvider:<cp>, weight:1}]).
7. Poll DescribeTasks for the returned taskArn — observe lastStatus never becomes RUNNING or STOPPED, so the scenario reaches no verdict and the process is killed at its 60 s budget.
8. Re-replay ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task.
