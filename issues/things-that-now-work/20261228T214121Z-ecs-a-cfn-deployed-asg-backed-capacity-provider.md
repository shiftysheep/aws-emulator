Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task ecs.e2e-daemon-instance-join-schedules-task-consequence
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 8974c22e711ce80c8a17d9b3c05708742c3e3d21

# ecs: a CFN-deployed ASG-backed capacity provider never yields an ACTIVE agent-connected container instance, so RunTask with that capacityProviderStrategy never places a task (check hangs until killed)

> _Note: this issue was identified against the code base at commit `8974c22e711ce80c8a17d9b3c05708742c3e3d21`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunTask

## Description
One root cause, grounded in the single failing behavioral check listed under '### ecs' that the suite marks neither ALREADY FILED nor OWNED.

Cause 1 of 1: the end-to-end path 'ASG-backed AWS::ECS::CapacityProvider + ClusterCapacityProviderAssociations -> a registered container instance -> RunTask(capacityProviderStrategy) places a task on it' never reaches an observable end state. Failing check id for this cause: ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task.

AWS:      a CloudFormation stack containing an AWS::ECS::Cluster, an ASG (MinSize/MaxSize/DesiredCapacity 1) over an ECS-optimized launch template whose UserData writes ECS_CLUSTER, an AWS::ECS::CapacityProvider with AutoScalingGroupProvider.ManagedScaling ENABLED / TargetCapacity 100 / ManagedTerminationProtection DISABLED, and an AWS::ECS::ClusterCapacityProviderAssociations binding the provider to the cluster, reaches CREATE_COMPLETE; the ASG's instance then registers with the cluster so ListContainerInstances(cluster, status='ACTIVE') returns its ARN and DescribeContainerInstances reports status 'ACTIVE' with agentConnected true. RunTask(cluster, taskDefinition, count=1, capacityProviderStrategy=[{capacityProvider: <name>, weight: 1}]) then returns a task with no failures — Smithy (ecs): RunTask input carries capacityProviderStrategy (CapacityProviderStrategy) and taskDefinition @required, output carries tasks and failures — and DescribeTasks shows that task reaching lastStatus 'RUNNING' with launchType 'EC2' and containerInstanceArn equal to the ASG-registered instance's ARN. Smithy (ecs): ListContainerInstances takes status (ContainerInstanceStatus) and returns containerInstanceArns; DescribeContainerInstances returns containerInstances (with status and agentConnected) and failures. (The exact timings are recorded behavior only; the shape above is what the model and the recording show.)

Emulator: the check never completes — the replay verdict is, verbatim, 'Error: the check timed out: its process outlived its 60s budget and was killed'. The scenario is a chain of bounded polls (the stack_create_complete waiter, then up to 600 s for an ACTIVE agent-connected container instance, then up to 180 s for the task to leave PENDING), and none of the awaited observations arrived before the process was killed. Hypothesis (not stated by the model or a recording): the emulator either never brings this stack to CREATE_COMPLETE, or completes it without ever registering the ASG instance as an ACTIVE, agentConnected container instance, so the task requested through the capacity provider stays PENDING forever; the replay output does not distinguish which poll expired, so a fixer must re-replay the check to localize it. Related but NOT covering this: open issue 20261117T121318Z-cloudformation-ecs-an-aws-ecs-capacityprovider-cannot-be.md covers the in-place UPDATE of an AWS::ECS::CapacityProvider, its missing managed-termination-protection validation and an Fn::If message — not the create-then-use path asserted here, and this check is listed under '### ecs' and is marked neither ALREADY FILED nor OWNED.

Why:     a client that provisions EC2 capacity the documented way (ASG + capacity provider + cluster association) and then runs work through capacityProviderStrategy gets a task that is accepted and then never starts, and never an error either: DescribeTasks reports PENDING indefinitely and DescribeContainerInstances never shows the capacity. Every EC2-launch-type workload built on capacity providers is unusable, and tooling that waits for RUNNING blocks forever instead of failing.

Fix:     the ECS crate's container-instance registration and placement components — the capacity provider / Auto Scaling group backing must register the group's instance into the cluster as an ACTIVE, agentConnected container instance, and the RunTask handler's capacityProviderStrategy placement path must then place the task on it and advance its lastStatus to RUNNING with launchType EC2 and the instance's containerInstanceArn — together with the CloudFormation resource providers for AWS::ECS::CapacityProvider and AWS::ECS::ClusterCapacityProviderAssociations that must bring such a stack to CREATE_COMPLETE.

Traces:  ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task.

## Evidence
Failing check ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task — verdict [mismatch].

Detail verbatim:
  Error: the check timed out: its process outlived its 60s budget and was killed

Scenario shape (from the replayed check source): CreateStack (Capabilities=['CAPABILITY_IAM'], OnFailure='DELETE') of a template with AWS::ECS::Cluster, AWS::IAM::Role + InstanceProfile, AWS::EC2::LaunchTemplate (ECS-optimized AMI from SSM /aws/service/ecs/optimized-ami/amazon-linux-2/recommended/image_id, t3.micro, UserData writing ECS_CLUSTER), AWS::AutoScaling::AutoScalingGroup (Min/Max/Desired 1), AWS::ECS::CapacityProvider (ManagedScaling ENABLED, TargetCapacity 100, ManagedTerminationProtection DISABLED) and AWS::ECS::ClusterCapacityProviderAssociations (with a DefaultCapacityProviderStrategy), then RegisterTaskDefinition (networkMode bridge, one busybox container, memory 128) and RunTask(count=1, capacityProviderStrategy=[{capacityProvider: <cp>, weight: 1}]).

Expected (AWS), in order:
  1. the stack reaches CREATE_COMPLETE;
  2. ListContainerInstances(cluster, status='ACTIVE') returns an ARN whose DescribeContainerInstances entry has status 'ACTIVE' and agentConnected true (polled up to 600 s);
  3. RunTask returns no failures;
  4. DescribeTasks shows the task leaving PENDING (polled up to 180 s) with lastStatus 'RUNNING', launchType 'EC2' and containerInstanceArn equal to the ASG-registered container instance ARN.

Actual (emulator): none of these observations arrived; the check's process outlived its 60 s budget while polling and was killed, i.e. the emulator leaves this chain permanently unresolved rather than answering with a wrong value.

## Steps to Reproduce
1. git_clone this checkout and boot the emulator.
2. ssm.GetParameter(Name='/aws/service/ecs/optimized-ami/amazon-linux-2/recommended/image_id') and pick a subnet plus the default security group of the shared VPC.
3. cloudformation.CreateStack with the template described in Evidence (ECS cluster, instance role/profile, launch template, ASG Min/Max/Desired 1, AWS::ECS::CapacityProvider with ManagedScaling ENABLED/TargetCapacity 100, AWS::ECS::ClusterCapacityProviderAssociations) and Capabilities=['CAPABILITY_IAM']; poll DescribeStacks for CREATE_COMPLETE.
4. Poll ecs.ListContainerInstances(cluster=<cluster>, status='ACTIVE') and ecs.DescribeContainerInstances for an entry with status 'ACTIVE' and agentConnected true — observe whether any instance is ever registered.
5. ecs.RegisterTaskDefinition(family=<f>, networkMode='bridge', containerDefinitions=[{name:'app', image:'public.ecr.aws/docker/library/busybox:1.36', command:['sh','-c','sleep 300'], memory:128, essential:true}]).
6. ecs.RunTask(cluster=<cluster>, taskDefinition=<f>, count=1, capacityProviderStrategy=[{capacityProvider:<cp>, weight:1}]) and poll ecs.DescribeTasks for lastStatus 'RUNNING' with launchType 'EC2' and containerInstanceArn equal to the registered instance — observe that it never leaves PENDING.
7. Re-replay the check id in trace_ids (it currently exhausts its budget while polling).

## Resolution

NOT A DEFECT OF THIS CODE BASE, with the one leg nothing pinned now pinned.

Every observation the check waits for is produced by this code base, driven end to end:

* the CloudFormation estate itself — the published ECS-optimized AMI, the instance role and
  profile, the launch template whose user data writes `ECS_CLUSTER`, the group at desired
  capacity one, the provider over that group and the association that makes it the cluster's
  default strategy — reaching `CREATE_COMPLETE`, the group's machine registering as an
  `ACTIVE`, agent-connected container instance, `RunTask(capacityProviderStrategy)` answering
  no `failures`, the task settling at `RUNNING` with `launchType` `EC2` on that host, and the
  stack coming down again: `core/router/tests/all/ecs_capacity_provider_stack_is_usable_for_run_task.rs`
  (the built binary over its own TLS front door with verified signatures) and
  `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/ecs_capacity_provider_stack_registers_its_container_instance.rs`
  (ten rows of the same estate in process);
* the same chain from the group's own launch, including the row whose launch configures the
  agent with nothing at all:
  `services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/tests/all/asg_backed_provider_capacity_runs_a_task.rs`;
* the RELEASE half this report's step 7 asks for — the association dropped by a
  `PutClusterCapacityProviders` that omits it while the client's own task still runs on that
  capacity, the host deregistered (refused without `force` exactly while that task has not
  stopped), and the registration this service owes a RUNNING machine not bringing the
  deregistered host back — which nothing pinned before and which this change pins:
  `services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/tests/all/released_asg_provider_capacity_stays_released.rs`.

The two checks in `Issue-Trace-Ids` still end as "the check timed out: its process outlived
its 60s budget and was killed", with NOTHING graded: they report no divergent value of this
emulator, the replay places no cause and no `Issue-Key` for them, and the ECS surface has no
scaffolded operation left for either flow to reach. The same was recorded for the same pair in
`20261220T043316Z-ecs-2-net-new-causes-a-cfn-asg.md`.
