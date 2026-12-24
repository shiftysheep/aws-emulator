Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task ecs.e2e-daemon-instance-join-schedules-task-consequence
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 0b4ff0775b07369588dfa130f87d5173dfc80bfa

# ecs: a CloudFormation ASG-backed AWS::ECS::CapacityProvider still never yields an agent-connected container instance, so RunTask with its capacityProviderStrategy never places a task (check killed at its 60 s budget)

> _Note: this issue was identified against the code base at commit `0b4ff0775b07369588dfa130f87d5173dfc80bfa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunTask

## Description
Cause 1 of 1: an ASG-backed ECS capacity provider created through CloudFormation and associated to a cluster never produces an ACTIVE, agent-connected container instance, so the EC2 placement path behind RunTask(capacityProviderStrategy=...) never settles and the whole scenario is killed before it can grade anything.

AWS: RunTask (Smithy: RunTask.capacityProviderStrategy -> CapacityProviderStrategy; output tasks/failures; errors AccessDeniedException 403, ClientException/ClusterNotFoundException/InvalidParameterException 400, ServerException 500) places a task on EC2 capacity supplied by the named capacity provider. On real AWS, an AWS::AutoScaling::AutoScalingGroup referenced by an AWS::ECS::CapacityProvider launches an instance from the launch template whose UserData sets ECS_CLUSTER; that instance registers with the cluster, so ListContainerInstances(cluster, status="ACTIVE") returns its ARN and DescribeContainerInstances (Smithy: ContainerInstance.status, ContainerInstance.agentConnected) reports status "ACTIVE" with agentConnected true. RunTask with capacityProviderStrategy=[{capacityProvider:<name>, weight:1}] then returns a task with no failures, the task leaves PENDING for lastStatus "RUNNING", launchType "EC2", and containerInstanceArn equal to that registered instance. Every one of those is a terminal outcome reached without operator action; AWS never leaves the chain hanging indefinitely.

Emulator: the sequence never reaches any of those terminal states. The check's process outlived its 60 s budget and was killed ('Error: the check timed out: its process outlived its 60s budget and was killed') with no verdict — it never produced either the success assertions or a recorded refusal. The check's own guards (_budget_s/_budget_spent, which convert a run-budget expiry into a 'not graded' TimeoutError) did not fire, so the run was blocked inside a poll rather than returning an answer: either CreateStack never reaches CREATE_COMPLETE, or no ACTIVE + agentConnected container instance ever appears for the ASG-backed provider (ListContainerInstances/DescribeContainerInstances keep answering empty/not-connected), or the task returned by RunTask never leaves PENDING.

Why: a client that provisions EC2 capacity the documented way — CloudFormation ASG + AWS::ECS::CapacityProvider + AWS::ECS::ClusterCapacityProviderAssociations — and then calls RunTask against that provider gets a task that is accepted (no failures) but never becomes RUNNING and is never attributed to a container instance. Waiters such as tasks_running, and any orchestration that polls DescribeTasks for lastStatus or DescribeContainerInstances for agentConnected, hang forever instead of succeeding or being told why placement is impossible. There is no error for the client to handle: the call neither converges nor refuses.

Fix: the ECS capacity-provider / container-instance registration path and the EC2 placement path behind RunTask — the capacity provider's Auto Scaling group must actually register a container instance into the associated cluster (so ListContainerInstances/DescribeContainerInstances report it ACTIVE with agentConnected true), and RunTask's handler must place the task onto that instance and advance it to RUNNING with launchType EC2 and the instance's containerInstanceArn. If placement is genuinely impossible, the task must go STOPPED with a stoppedReason, or RunTask must return a failure entry, so the call reaches a terminal answer instead of hanging.

Note: several open issues describe the same family of symptoms but none carried this check's replay key, so the suite reported it as net-new: 20261218T150504Z-ecs-a-cloudformation-provisioned-asg-backed-capacity-provider.md, 20261219T150317Z-ecs-a-cloudformation-asg-backed-aws-ecs-capacityprovider.md, 20261220T084925Z-ecs-a-cloudformation-asg-backed-aws-ecs-capacityprovider-06fc9f.md, 20261222T030415Z-ecs-a-cloudformation-provisioned-asg-backed-aws-ecs.md, 20261223T085259Z-ecs-a-cloudformation-asg-backed-aws-ecs-capacityprovider-aa5f3c.md and 20261117T121318Z-cloudformation-ecs-an-aws-ecs-capacityprovider-cannot-be.md.

Traces: ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task.

## Evidence
Check: ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task (verdict: mismatch).
Reported detail: 'Error: the check timed out: its process outlived its 60s budget and was killed'.

Expected (AWS): after the stack reaches CREATE_COMPLETE,
  - ListContainerInstances(cluster=<cluster>, status="ACTIVE") returns one ARN;
  - DescribeContainerInstances(cluster=<cluster>, containerInstances=[<arn>]) reports status == "ACTIVE" and agentConnected == true;
  - RunTask(cluster=<cluster>, taskDefinition=<family>, count=1, capacityProviderStrategy=[{capacityProvider:<cp>, weight:1}]) returns tasks[0] with failures == [];
  - DescribeTasks(cluster=<cluster>, tasks=[<taskArn>]) converges to lastStatus == "RUNNING", launchType == "EC2", containerInstanceArn == the ARN above.
(The names/ARNs above are generated per run; the requirement is the state transition, not any particular value.)

Actual (emulator): none of those states is ever reached inside the run budget. The check's own 'run budget ended first; not graded' TimeoutError path (_budget_s/_budget_spent) never fired, so the process was blocked in a poll — ListContainerInstances/DescribeContainerInstances never report an ACTIVE agent-connected instance, and/or DescribeTasks never leaves PENDING. No error code and no non-2xx response was produced: the call simply never converges.

## Steps to Reproduce
1. Resolve a VPC subnet and its default security group, and read /aws/service/ecs/optimized-ami/amazon-linux-2/recommended/image_id from SSM.
2. CreateStack with a template containing: AWS::ECS::Cluster, AWS::IAM::Role + AWS::IAM::InstanceProfile (AmazonEC2ContainerServiceforEC2Role), AWS::EC2::LaunchTemplate (t3.micro, that AMI, UserData writing ECS_CLUSTER=<cluster> to /etc/ecs/ecs.config), AWS::AutoScaling::AutoScalingGroup (Min/Max/Desired 1) in that subnet, AWS::ECS::CapacityProvider referencing the ASG with ManagedScaling ENABLED/TargetCapacity 100, and AWS::ECS::ClusterCapacityProviderAssociations binding the provider to the cluster as the default strategy. Wait for CREATE_COMPLETE.
3. Poll ListContainerInstances(cluster, status="ACTIVE") and DescribeContainerInstances until one instance reports status ACTIVE and agentConnected true — observe it never does.
4. RegisterTaskDefinition with networkMode "bridge" and one busybox container (memory 128, command sleep 300).
5. RunTask(cluster, taskDefinition=<family>, count=1, capacityProviderStrategy=[{capacityProvider:<cp>, weight:1}]).
6. Poll DescribeTasks for the returned taskArn — observe lastStatus never becomes RUNNING or STOPPED, so the scenario never reaches a verdict and the process is killed at the 60 s budget.
