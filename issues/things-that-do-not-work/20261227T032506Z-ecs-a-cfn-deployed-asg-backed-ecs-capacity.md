Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task ecs.e2e-daemon-instance-join-schedules-task-consequence
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 17e8f7ca475d3f02dc2be8f5e9136b692dd81587

# ecs: a CFN-deployed ASG-backed ECS capacity provider never becomes usable for RunTask — the scenario never converges and is killed at its time budget

> _Note: this issue was identified against the code base at commit `17e8f7ca475d3f02dc2be8f5e9136b692dd81587`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunTask

## Description
Cause 1 of 1: the end-to-end path "CloudFormation stack with an ASG-backed AWS::ECS::CapacityProvider + AWS::ECS::ClusterCapacityProviderAssociations -> an ACTIVE, agent-connected container instance in the cluster -> RunTask with that capacityProviderStrategy placing a task on it" never reaches a terminal outcome against the emulator: the scenario's process outlived its time budget and was killed, so the emulator produced neither the success AWS produces nor any refusal.

AWS: a stack that creates an ECS cluster, a launch template whose UserData writes ECS_CLUSTER=<cluster> into /etc/ecs/ecs.config, an Auto Scaling group of DesiredCapacity 1 over it, an AWS::ECS::CapacityProvider naming that ASG (ManagedScaling ENABLED, TargetCapacity 100, ManagedTerminationProtection DISABLED) and a ClusterCapacityProviderAssociations binding them reaches CREATE_COMPLETE; the ASG's instance then registers into the cluster, so ListContainerInstances(status=ACTIVE) returns it and DescribeContainerInstances reports status ACTIVE with agentConnected true. RunTask against that cluster with capacityProviderStrategy=[{capacityProvider: <name>, weight: 1}] then returns a task with no `failures`, which reaches lastStatus RUNNING with launchType EC2 and containerInstanceArn equal to that instance. Smithy: ECS RunTask takes `capacityProviderStrategy`; Task carries `launchType` and `containerInstanceArn`; ListContainerInstances/DescribeContainerInstances expose `status` and `agentConnected`. Recorded behavior only for the convergence timing.

Emulator: the scenario does not finish — the suite reports "the check timed out: its process outlived its 60s budget and was killed", with no status, error code or response to compare. Other CloudFormation deploy scenarios in this same suite run complete inside that same budget, so this is a convergence failure of this path rather than a runner budget that is too small in general. Hypothesis (neither the Smithy model nor the recording states where it stalls): the emulator never registers the Auto Scaling group's instance into the ECS cluster as an ACTIVE, agent-connected container instance, so the check's bounded poll for such an instance spins until the process is killed; the check's own teardown comment also records that the ClusterCapacityProviderAssociations delete handler does not reliably clear the association.

Why: a client that provisions EC2 capacity the supported way — an ASG behind an ECS capacity provider declared in CloudFormation — gets a cluster that never acquires capacity, so every RunTask against that capacity provider either hangs in PENDING or fails placement. Worse than a wrong answer: the caller gets no answer at all and the whole deploy-then-run workflow stalls.

Fix: ECS container-instance registration from an ASG-backed capacity provider — the capacity-provider/ASG wiring in the ECS crate's cluster state (an ASG instance launched under an associated provider must appear through ListContainerInstances/DescribeContainerInstances as ACTIVE + agentConnected), and the AWS::ECS::CapacityProvider / AWS::ECS::ClusterCapacityProviderAssociations resource providers in the CloudFormation crate that must drive and tear down that association. This is distinct from open issue 20261117T121318Z-cloudformation-ecs-an-aws-ecs-capacityprovider-cannot-be.md, which covers in-place UpdateStack of a capacity provider, ManagedTerminationProtection validation and an Fn::If message, not the capacity ever arriving in the cluster.

Traces: ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task.

## Evidence
Behavioral replay of simparity-behavioral-aws-v1, check listed under '### ecs', not marked ALREADY FILED or OWNED.

[mismatch] ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task
Error: the check timed out: its process outlived its 60s budget and was killed

Expected (AWS): the stack reaches CREATE_COMPLETE, ListContainerInstances(cluster, status='ACTIVE') returns one ARN whose DescribeContainerInstances entry has status 'ACTIVE' and agentConnected true, and RunTask with capacityProviderStrategy returns tasks[0] with no failures that reaches lastStatus 'RUNNING', launchType 'EC2' and containerInstanceArn equal to that instance.
Actual (emulator): no terminal result — the scenario never satisfied its first convergence wait and was killed at its budget; the emulator never answered this sequence at all.

The check's waits are themselves bounded and budget-aware (_wait_container_instance_active raises 'no ACTIVE, agent-connected container instance registered to <cluster>'), so the kill means the polled condition never became true.

## Steps to Reproduce
1. git_clone this checkout and boot the emulator.
2. CreateStack (Capabilities=['CAPABILITY_IAM'], OnFailure=DELETE) with: AWS::ECS::Cluster; AWS::IAM::Role + AWS::IAM::InstanceProfile for the instance; AWS::EC2::LaunchTemplate (ImageId from SSM /aws/service/ecs/optimized-ami/amazon-linux-2/recommended/image_id, t3.micro, UserData writing ECS_CLUSTER=<cluster> to /etc/ecs/ecs.config); AWS::AutoScaling::AutoScalingGroup Min/Max/Desired 1 over that template; AWS::ECS::CapacityProvider naming the ASG with ManagedScaling ENABLED/TargetCapacity 100 and ManagedTerminationProtection DISABLED; AWS::ECS::ClusterCapacityProviderAssociations binding them with a default strategy.
3. Wait for CREATE_COMPLETE, then poll ListContainerInstances(cluster=<cluster>, status='ACTIVE') and DescribeContainerInstances for an entry with status ACTIVE and agentConnected true.
4. RegisterTaskDefinition (networkMode bridge, one 128 MiB busybox container) and RunTask(cluster=<cluster>, count=1, capacityProviderStrategy=[{capacityProvider: <name>, weight: 1}]).
5. Observe that step 3 never yields an instance, so step 4 is never reached and the scenario is killed at its time budget.
6. Re-replay the check id in trace_ids to confirm the fix.
