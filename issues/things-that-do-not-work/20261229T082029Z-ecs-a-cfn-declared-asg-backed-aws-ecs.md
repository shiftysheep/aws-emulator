Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task ecs.e2e-daemon-instance-join-schedules-task-consequence
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 3000af6679f4e20e096ac285f3fd4a2511fd302c

# ecs: a CFN-declared ASG-backed AWS::ECS::CapacityProvider still yields no ACTIVE agent-connected container instance, so RunTask with its capacityProviderStrategy never places a task (check killed at its budget)

> _Note: this issue was identified against the code base at commit `3000af6679f4e20e096ac285f3fd4a2511fd302c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunTask

## Description
One root cause, grounded in the only failing behavioral check under '### ecs' that the suite marks neither ALREADY FILED nor OWNED.

Cause 1 of 1: the chain 'CloudFormation stack with an ASG-backed AWS::ECS::CapacityProvider + AWS::ECS::ClusterCapacityProviderAssociations -> an ACTIVE, agent-connected container instance in the cluster -> RunTask(capacityProviderStrategy) places that task on the ASG instance' never reaches any observable end state. Failing check id for this cause: ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task.

AWS:      a stack declaring AWS::ECS::Cluster, an IAM instance role/profile, an AWS::EC2::LaunchTemplate over the ECS-optimized AMI whose UserData writes ECS_CLUSTER, an AWS::AutoScaling::AutoScalingGroup (Min/Max/Desired 1), an AWS::ECS::CapacityProvider (AutoScalingGroupProvider.ManagedScaling ENABLED, TargetCapacity 100, ManagedTerminationProtection DISABLED) and an AWS::ECS::ClusterCapacityProviderAssociations binding the provider to that cluster reaches CREATE_COMPLETE; the group's instance then registers into the cluster, so ListContainerInstances(cluster, status='ACTIVE') returns its ARN and DescribeContainerInstances reports that entry with status 'ACTIVE' and agentConnected true. RunTask(cluster, taskDefinition, count=1, capacityProviderStrategy=[{capacityProvider:<name>, weight:1}]) then answers 200 with a task and an empty failures list, and DescribeTasks shows that task reaching lastStatus 'RUNNING' with launchType 'EC2' and containerInstanceArn equal to that registered instance. Smithy (ecs): RunTask input carries capacityProviderStrategy (CapacityProviderStrategy) with taskDefinition @required and output carries tasks + failures; ListContainerInstances takes status (ContainerInstanceStatus enum) and returns containerInstanceArns; DescribeContainerInstances returns containerInstances (status, agentConnected) + failures. The concrete settling times are recorded behavior only; the model states only the shapes.

Emulator: the check produces no verdict at all. The replay detail is, verbatim: 'Error: the check timed out: its process outlived its 60s budget and was killed'. The scenario is nothing but bounded polls (the stack_create_complete waiter, then up to 600 s for an ACTIVE, agentConnected container instance, then up to 180 s for the task to leave PENDING), so none of the awaited observations ever arrived. Hypothesis (stated by neither the model nor a recording): the emulator either never brings this stack to CREATE_COMPLETE or completes it while never registering the ASG instance as an ACTIVE, agentConnected container instance, leaving a capacity-provider task PENDING forever; the replay output does not say which poll expired, so a fixer must re-replay the check to localize it.

Related open issues that do NOT cover this check (the suite marks it neither ALREADY FILED nor OWNED, so none of them carries its replay key): 20261228T214121Z-ecs-a-cfn-deployed-asg-backed-capacity-provider.md, 20261228T162740Z-ecs-a-cloudformation-declared-asg-backed-capacity-provider-f16917.md, 20261228T095521Z-ecs-a-cloudformation-declared-asg-backed-aws-ecs-0647ac.md, 20261228T084526Z-ecs-a-cloudformation-asg-backed-aws-ecs-capacityprovider--r3.md, 20261227T032506Z-ecs-a-cfn-deployed-asg-backed-ecs-capacity.md, 20261226T034355Z-ecs-a-cloudformation-declared-asg-backed-capacity-provider.md, 20261226T022111Z-ecs-a-cfn-declared-asg-backed-capacity-provider-125e88.md, 20261224T204232Z-ecs-runtask-with-a-capacityproviderstrategy-naming-a-cloudformation.md and 20261223T181125Z-ecs-a-cloudformation-asg-backed-aws-ecs-capacityprovider-a53672.md describe the same area; 20261117T121318Z-cloudformation-ecs-an-aws-ecs-capacityprovider-cannot-be.md covers the in-place UPDATE of a capacity provider, its missing managed-termination-protection validation and an Fn::If message, not the create-then-use path asserted here. Several resolved issues (for example 20261225T231530Z, 20261223T085259Z-ecs-a-cloudformation-asg-backed..., 20261218T150504Z) claimed this path fixed; the behavior persists, but the check fails by exhausting its budget while polling rather than by a refusal, so this is reported as the live divergence and not as a reopened refusal.

Why:     a client that provisions EC2 capacity the documented way (ASG + capacity provider + cluster association) and then schedules work through capacityProviderStrategy is never told anything: RunTask is accepted, DescribeTasks reports PENDING indefinitely, and DescribeContainerInstances never shows any capacity. Every EC2-launch-type workload built on capacity providers is unusable, and tooling (CLI/CDK waiters) blocks forever instead of failing.

Fix:     the ECS crate's container-instance registration and placement components — the capacity provider / Auto Scaling group backing must register the group's instance into the cluster as an ACTIVE, agentConnected container instance, and the RunTask handler's capacityProviderStrategy placement path must then place the task on it and advance lastStatus to RUNNING with launchType 'EC2' and that instance's containerInstanceArn — together with the CloudFormation resource providers for AWS::ECS::CapacityProvider and AWS::ECS::ClusterCapacityProviderAssociations that must bring such a stack to CREATE_COMPLETE.

Traces:  ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task.

## Evidence
Failing check ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task — verdict [mismatch], listed under '### ecs' with no ALREADY FILED and no OWNED marker.

Detail verbatim:
  Error: the check timed out: its process outlived its 60s budget and was killed

Scenario shape (from the replayed check source): cloudformation.CreateStack(Capabilities=['CAPABILITY_IAM'], OnFailure='DELETE') of AWS::ECS::Cluster + AWS::IAM::Role/InstanceProfile + AWS::EC2::LaunchTemplate (ECS-optimized AMI from SSM /aws/service/ecs/optimized-ami/amazon-linux-2/recommended/image_id, t3.micro, UserData writing ECS_CLUSTER) + AWS::AutoScaling::AutoScalingGroup (Min/Max/Desired 1) + AWS::ECS::CapacityProvider (ManagedScaling ENABLED, TargetCapacity 100, ManagedTerminationProtection DISABLED) + AWS::ECS::ClusterCapacityProviderAssociations (with DefaultCapacityProviderStrategy), then RegisterTaskDefinition (networkMode 'bridge', one busybox container, memory 128) and RunTask(count=1, capacityProviderStrategy=[{capacityProvider:<cp>, weight:1}]).

Expected (AWS), in order:
  1. the stack reaches CREATE_COMPLETE;
  2. ListContainerInstances(cluster, status='ACTIVE') returns an ARN whose DescribeContainerInstances entry has status 'ACTIVE' and agentConnected true (polled up to 600 s);
  3. RunTask returns an empty failures list;
  4. DescribeTasks shows the task leaving PENDING (polled up to 180 s) with lastStatus 'RUNNING', launchType 'EC2' and containerInstanceArn equal to the ASG-registered container instance ARN.

Actual (emulator): none of these observations arrived. The check's process outlived its 60 s budget while polling and was killed — the emulator leaves the chain permanently unresolved rather than answering with a wrong value or an error.

## Steps to Reproduce
1. git_clone this checkout and boot the emulator.
2. ssm.GetParameter(Name='/aws/service/ecs/optimized-ami/amazon-linux-2/recommended/image_id'); pick a subnet and the default security group of the shared VPC.
3. cloudformation.CreateStack with the template in Evidence (ECS cluster, instance role/profile, launch template, ASG Min/Max/Desired 1, AWS::ECS::CapacityProvider with ManagedScaling ENABLED/TargetCapacity 100/ManagedTerminationProtection DISABLED, AWS::ECS::ClusterCapacityProviderAssociations) with Capabilities=['CAPABILITY_IAM']; poll DescribeStacks for CREATE_COMPLETE.
4. Poll ecs.ListContainerInstances(cluster=<cluster>, status='ACTIVE') and ecs.DescribeContainerInstances for an entry with status 'ACTIVE' and agentConnected true — observe that no instance is ever registered.
5. ecs.RegisterTaskDefinition(family=<f>, networkMode='bridge', containerDefinitions=[{name:'app', image:'public.ecr.aws/docker/library/busybox:1.36', command:['sh','-c','sleep 300'], memory:128, essential:true}]).
6. ecs.RunTask(cluster=<cluster>, taskDefinition=<f>, count=1, capacityProviderStrategy=[{capacityProvider:<cp>, weight:1}]) and poll ecs.DescribeTasks for lastStatus 'RUNNING' with launchType 'EC2' and containerInstanceArn equal to the registered instance — observe that it never leaves PENDING.
7. Re-replay the check id in trace_ids (it currently exhausts its time budget while polling).
