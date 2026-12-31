Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task ecs.e2e-daemon-instance-join-schedules-task-consequence
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: b038ce979634d338b50673141d245512f70379ac

# ecs: a CFN-declared ASG-backed capacity provider never becomes usable for RunTask — the deploy → container-instance-registration → RunTask(capacityProviderStrategy) chain never reaches an observable end state and the check is killed at its budget

> _Note: this issue was identified against the code base at commit `b038ce979634d338b50673141d245512f70379ac`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunTask

## Description
One root cause, grounded in the one failing behavioral check listed under '### ecs' that the suite marks neither ALREADY FILED nor OWNED.

Cause 1 of 1: the end-to-end path 'ASG-backed AWS::ECS::CapacityProvider + AWS::ECS::ClusterCapacityProviderAssociations -> an ACTIVE, agent-connected container instance in the cluster -> RunTask(capacityProviderStrategy) places a task on it -> the task reaches RUNNING' never becomes observable. Failing check id for this cause: ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task.

AWS:      a CloudFormation stack holding an AWS::ECS::Cluster, an AWS::IAM::Role + InstanceProfile, an AWS::EC2::LaunchTemplate over the ECS-optimized AMI whose UserData writes ECS_CLUSTER, an AWS::AutoScaling::AutoScalingGroup (MinSize/MaxSize/DesiredCapacity 1), an AWS::ECS::CapacityProvider whose AutoScalingGroupProvider has ManagedScaling Status ENABLED / TargetCapacity 100 and ManagedTerminationProtection DISABLED, and an AWS::ECS::ClusterCapacityProviderAssociations binding that provider to the cluster with a DefaultCapacityProviderStrategy, reaches CREATE_COMPLETE. The group's instance then joins the cluster, so ecs.ListContainerInstances(cluster, status='ACTIVE') returns its ARN and ecs.DescribeContainerInstances reports that entry with status 'ACTIVE' and agentConnected true. RunTask then accepts a capacityProviderStrategy naming that provider and the task is placed on that instance and reaches RUNNING with launchType 'EC2'. Smithy (com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113): RunTask input carries capacityProviderStrategy (list CapacityProviderStrategy), count (BoxedInteger), launchType (enum LaunchType) and taskDefinition (@required); output carries tasks and failures; modelled errors include ClusterNotFoundException, InvalidParameterException and UnsupportedFeatureException, all client 400. ListContainerInstances input carries status (enum ContainerInstanceStatus) and output containerInstanceArns (paginated on nextToken/maxResults); DescribeContainerInstances takes containerInstances (@required) and returns containerInstances (each carrying status and agentConnected) plus failures. The convergence timings are recorded behavior only; the shape above is what the model and the recording show.

Emulator: the check never completes — the replay detail is, verbatim, 'Error: the check timed out: its process outlived its 60s budget and was killed'. The scenario is a chain of bounded polls (the stack_create_complete waiter, then up to 600 s for an ACTIVE agent-connected container instance, then up to 180 s for the task to leave PENDING, then a bounded stack-delete/stop-task teardown), and the emulator produced none of the awaited observations before the process was killed, so at least one of them never becomes true. No HTTP status, error code or error message diverges here: the divergence is a state that is never reached. Hypothesis (stated by neither the model nor the recording): the emulator either never brings this stack to CREATE_COMPLETE, or completes it without ever registering the Auto Scaling group's instance into the cluster as an ACTIVE, agentConnected container instance, so a task requested through the capacity provider stays PENDING forever; the teardown (which disassociates the providers, deregisters container instances and deletes the stack) then also never settles. The verdict does not name which poll expired, so a fixer must re-replay the check id in trace_ids to localize it.

Why:      a client that provisions EC2 capacity the documented way (Auto Scaling group + capacity provider + cluster association) and then runs work through capacityProviderStrategy gets a task that is accepted and then never starts, and never an error either — DescribeTasks reports PENDING indefinitely and DescribeContainerInstances never shows any capacity. Every EC2-launch-type workload built on capacity providers is unusable, and any tool or waiter that blocks on RUNNING or on CREATE_COMPLETE hangs instead of failing fast.

Fix:      the ECS crate's container-instance registration and task-placement components — the capacity-provider / Auto Scaling group backing must register the group's instance into its cluster as an ACTIVE, agentConnected container instance, and the RunTask handler's capacityProviderStrategy placement path must then place the task on it and advance lastStatus to RUNNING with launchType 'EC2' and that instance's containerInstanceArn — together with the CloudFormation resource providers for AWS::ECS::CapacityProvider and AWS::ECS::ClusterCapacityProviderAssociations, whose create and delete handlers must bring such a stack to CREATE_COMPLETE and then to DELETE_COMPLETE.

Related open issues the suite did NOT treat as covering this failure — they describe this same check from earlier runs, are still unfixed, and should be closed together with this one: 20261228T214121Z-ecs-a-cfn-deployed-asg-backed-capacity-provider.md, 20261226T034355Z-ecs-a-cloudformation-declared-asg-backed-capacity-provider.md and 20261226T022111Z-ecs-a-cfn-declared-asg-backed-capacity-provider-125e88.md. Their recorded replay keys no longer match this run's, so the suite reported the failure as net-new. Adjacent but not covering: 20261117T121318Z-cloudformation-ecs-an-aws-ecs-capacityprovider-cannot-be.md (the in-place UPDATE of an AWS::ECS::CapacityProvider) and 20261028T235427Z-cloudformation-ecs-the-cdk-l2-ecs-asg-capacity.md (the CDK L2 variant, filed under a different service heading).

Traces:   ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task.

## Evidence
Failing check ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task — verdict [mismatch].

Detail verbatim:
  Error: the check timed out: its process outlived its 60s budget and was killed

Scenario shape (from the replayed check source): ssm.GetParameter('/aws/service/ecs/optimized-ami/amazon-linux-2/recommended/image_id'); cloudformation.CreateStack(Capabilities=['CAPABILITY_IAM'], OnFailure='DELETE') of a template with AWS::ECS::Cluster, AWS::IAM::Role + AWS::IAM::InstanceProfile, AWS::EC2::LaunchTemplate (t3.micro, that AMI, UserData writing ECS_CLUSTER), AWS::AutoScaling::AutoScalingGroup (Min/Max/Desired 1), AWS::ECS::CapacityProvider (ManagedScaling ENABLED, TargetCapacity 100, ManagedTerminationProtection DISABLED) and AWS::ECS::ClusterCapacityProviderAssociations (with a DefaultCapacityProviderStrategy); then ecs.RegisterTaskDefinition(networkMode='bridge', one busybox container, memory 128) and ecs.RunTask(count=1, capacityProviderStrategy=[{capacityProvider: <cp>, weight: 1}]).

Expected (AWS), in order:
  1. the stack reaches CREATE_COMPLETE;
  2. ecs.ListContainerInstances(cluster, status='ACTIVE') returns an ARN whose ecs.DescribeContainerInstances entry has status 'ACTIVE' and agentConnected true (polled up to 600 s);
  3. ecs.RunTask returns tasks with an empty failures list;
  4. ecs.DescribeTasks shows that task leaving PENDING (polled up to 180 s) with lastStatus 'RUNNING', launchType 'EC2' and containerInstanceArn equal to the registered container instance's ARN.

Actual (emulator): none of these observations arrived. The check's process outlived its 60 s budget while polling (the check's own waits are budget-aware and would otherwise have reported 'not graded', so the hang is in a wait or teardown the emulator never satisfies) and was killed. The emulator leaves this chain permanently unresolved rather than answering with a wrong value.

## Steps to Reproduce
1. git_clone this checkout and boot the emulator.
2. ssm.GetParameter(Name='/aws/service/ecs/optimized-ami/amazon-linux-2/recommended/image_id'); pick a subnet and the default security group of the shared VPC.
3. cloudformation.CreateStack with the template described in Evidence (ECS cluster, instance role/profile, launch template, ASG Min/Max/Desired 1, AWS::ECS::CapacityProvider with ManagedScaling ENABLED / TargetCapacity 100 / ManagedTerminationProtection DISABLED, AWS::ECS::ClusterCapacityProviderAssociations with a DefaultCapacityProviderStrategy), Capabilities=['CAPABILITY_IAM'], OnFailure='DELETE'; poll DescribeStacks for CREATE_COMPLETE.
4. Poll ecs.ListContainerInstances(cluster=<cluster>, status='ACTIVE') and ecs.DescribeContainerInstances(cluster=<cluster>, containerInstances=[<arns>]) for an entry with status 'ACTIVE' and agentConnected true — observe whether any instance is ever registered.
5. ecs.RegisterTaskDefinition(family=<f>, networkMode='bridge', containerDefinitions=[{name:'app', image:'public.ecr.aws/docker/library/busybox:1.36', command:['sh','-c','sleep 300'], memory:128, essential:true}]).
6. ecs.RunTask(cluster=<cluster>, taskDefinition=<f>, count=1, capacityProviderStrategy=[{capacityProvider:<cp>, weight:1}]); assert failures is empty, then poll ecs.DescribeTasks for lastStatus 'RUNNING' with launchType 'EC2' and containerInstanceArn equal to the registered instance — observe that it never leaves PENDING.
7. Tear down: ecs.PutClusterCapacityProviders(cluster=<cluster>, capacityProviders=[], defaultCapacityProviderStrategy=[]), deregister any container instances, then cloudformation.DeleteStack and poll for DELETE_COMPLETE — observe whether the stack settles.
8. Re-replay the check id in trace_ids (it currently exhausts its 60 s budget while polling).
