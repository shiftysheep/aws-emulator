Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task ecs.e2e-daemon-instance-join-schedules-task-consequence
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: a0fdc479953f2b6d341c73eebb74c85f99153116

# ecs: a CloudFormation-declared ASG-backed AWS::ECS::CapacityProvider still yields no agent-connected container instance, so RunTask with its capacityProviderStrategy reaches no terminal outcome

> _Note: this issue was identified against the code base at commit `a0fdc479953f2b6d341c73eebb74c85f99153116`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunTask

## Description
Cause 1 of 1: the end-to-end path "CloudFormation stack containing AWS::ECS::Cluster + AWS::EC2::LaunchTemplate + AWS::AutoScaling::AutoScalingGroup + AWS::ECS::CapacityProvider naming that ASG + AWS::ECS::ClusterCapacityProviderAssociations -> an ACTIVE, agent-connected container instance in that cluster -> RunTask with that capacityProviderStrategy placing a task on it" never reaches a terminal outcome against the emulator. The check's process outlived its 60 s budget and was killed, so the emulator produced neither the success AWS produces nor any modeled refusal.

AWS: the stack reaches CREATE_COMPLETE; the ASG instance (whose UserData writes ECS_CLUSTER=<cluster> into /etc/ecs/ecs.config) registers into the named cluster, so ListContainerInstances(cluster=<cluster>, status='ACTIVE') returns its ARN and DescribeContainerInstances reports that entry with status 'ACTIVE' and agentConnected true. RunTask(cluster=<cluster>, taskDefinition=<family>, count=1, capacityProviderStrategy=[{capacityProvider: <name>, weight: 1}]) then answers HTTP 200 with failures == [] and a task that reaches lastStatus 'RUNNING' with launchType 'EC2' and containerInstanceArn equal to that registered instance. Smithy (services/service-com-amazonaws-ecs-amazonec2containerservicev20141113): RunTask input carries capacityProviderStrategy (list CapacityProviderStrategy) and launchType; RunTaskResponse carries tasks + failures; its modeled refusals are ClusterNotFoundException / InvalidParameterException / ClientException / ConflictException / UnsupportedFeatureException (HTTP 400), AccessDeniedException (403), ServerException (500). ListContainerInstances takes status (ContainerInstanceStatus enum) and returns containerInstanceArns. None of those refusals is produced here. The convergence timing itself is recorded behavior only.

Emulator: the scenario produces no response to compare — the suite reports "the check timed out: its process outlived its 60s budget and was killed". No HTTP status, no error code, no error message. Other CloudFormation deploy scenarios in this same replay complete inside the same 60 s budget and ecs as a whole scored 574/636 (90%), so the emulator is serving and this is a convergence failure of this one path, not an undersized runner budget. Hypothesis (neither the Smithy model nor the recording pins the stall point): the emulator never registers the Auto Scaling group's instance into the ECS cluster as an ACTIVE, agentConnected container instance, so the check's bounded poll for such an instance — which would otherwise fail with its own message 'no ACTIVE, agent-connected container instance registered to <cluster> within <N>s' — spins until the process is killed and RunTask is never reached. The check's own teardown additionally records that the AWS::ECS::ClusterCapacityProviderAssociations delete handler does not reliably clear the association, leaving the capacity provider undeletable (DELETE_FAILED).

Why: a client that provisions EC2 capacity the supported way — an ASG behind an ECS capacity provider declared in CloudFormation — gets a cluster that never acquires capacity. Every RunTask naming that capacity provider then stays in PENDING instead of returning a RUNNING task on an EC2 container instance, and the caller gets no answer at all rather than a wrong one, so the whole deploy-then-run workflow stalls.

Fix: ECS container-instance registration driven by an ASG-backed capacity provider — the capacity-provider/ASG wiring in the ECS crate's cluster state, so an instance launched by an ASG under an associated provider appears through ListContainerInstances/DescribeContainerInstances as ACTIVE + agentConnected and becomes an eligible placement target for RunTask's capacityProviderStrategy — together with the AWS::ECS::CapacityProvider and AWS::ECS::ClusterCapacityProviderAssociations resource providers in the CloudFormation crate that must create, drive and tear that association down.

De-duplication note: the replay report marks this check neither ALREADY FILED nor OWNED, so no filed issue carries its replay key, but several open issues describe the same area and should be merged with this one rather than fixed separately: 20261228T084526Z-ecs-a-cloudformation-asg-backed-aws-ecs-capacityprovider--r3.md, 20261227T032506Z-ecs-a-cfn-deployed-asg-backed-ecs-capacity.md, 20261226T034355Z-ecs-a-cloudformation-declared-asg-backed-capacity-provider.md, 20261226T022111Z-ecs-a-cfn-declared-asg-backed-capacity-provider-125e88.md, 20261225T231530Z-ecs-a-cloudformation-declared-asg-backed-aws-ecs.md, 20261225T045644Z-ecs-a-cfn-declared-asg-backed-capacity-provider.md, 20261224T204232Z-ecs-runtask-with-a-capacityproviderstrategy-naming-a-cloudformation.md and 20261223T181125Z-ecs-a-cloudformation-asg-backed-aws-ecs-capacityprovider-a53672.md. Distinct: 20261117T121318Z-cloudformation-ecs-an-aws-ecs-capacityprovider-cannot-be.md (in-place UpdateStack of a capacity provider, ManagedTerminationProtection validation, Fn::If message) and 20261114T034444Z-cloudformation-ecs-a-cloudformation-created-aws-ecs-capacityprovider-7961a4.md (DescribeCapacityProviders visibility), neither of which is about capacity ever arriving in the cluster.

Traces: ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task.

## Evidence
Behavioral replay of simparity-behavioral-aws-v1 (934/1109 passed). Check listed under the '### ecs' heading, marked neither ALREADY FILED nor OWNED by any open issue:

[mismatch] ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task
Error: the check timed out: its process outlived its 60s budget and was killed

Expected (AWS): CreateStack reaches CREATE_COMPLETE; ListContainerInstances(cluster=<cluster>, status='ACTIVE') returns one ARN whose DescribeContainerInstances entry has status 'ACTIVE' and agentConnected true; RunTask with capacityProviderStrategy=[{capacityProvider: <name>, weight: 1}] answers 200 with failures == [] and tasks[0] reaching lastStatus 'RUNNING', launchType 'EC2' and containerInstanceArn equal to that instance's ARN.

Actual (emulator): no terminal result at all — the first convergence wait (an ACTIVE, agent-connected container instance in the cluster) never became true and the scenario was killed at its budget. No status code, no error code and no message were produced, so nothing of RunTask's modeled contract (tasks/failures, or a 400 ClusterNotFoundException/InvalidParameterException/ClientException refusal) could be compared.

The check's waits are themselves bounded and budget-aware — _wait_container_instance_active would otherwise raise 'no ACTIVE, agent-connected container instance registered to <cluster> within <N>s' and _wait_task_placed 'task <arn> never left PENDING within <N>s' — so the hard kill means the polled condition never became true, not that the check lacked a guard.

In the same replay the ecs service scored 574/636 (90%), so the ECS emulator is serving; this ASG-backed capacity-provider path is the one that does not converge.

## Steps to Reproduce
1. git_clone the checkout and boot the emulator (run_behavioral_suite does both).
2. Resolve a VPC subnet and its default security group, and read the ECS-optimized AMI id from SSM parameter /aws/service/ecs/optimized-ami/amazon-linux-2/recommended/image_id.
3. CreateStack (Capabilities=['CAPABILITY_IAM'], OnFailure=DELETE) with: AWS::ECS::Cluster; AWS::IAM::Role + AWS::IAM::InstanceProfile for the instance; AWS::EC2::LaunchTemplate (that ImageId, t3.micro, UserData writing ECS_CLUSTER=<cluster> to /etc/ecs/ecs.config); AWS::AutoScaling::AutoScalingGroup with Min/Max/DesiredCapacity 1 over that launch template; AWS::ECS::CapacityProvider naming the ASG with ManagedScaling ENABLED / TargetCapacity 100 and ManagedTerminationProtection DISABLED; AWS::ECS::ClusterCapacityProviderAssociations binding the cluster and provider with a default strategy of weight 1.
4. Wait for CREATE_COMPLETE, then poll ListContainerInstances(cluster=<cluster>, status='ACTIVE') and DescribeContainerInstances for an entry with status 'ACTIVE' and agentConnected true.
5. RegisterTaskDefinition (networkMode 'bridge', one 128 MiB busybox container running 'sleep 300'), then RunTask(cluster=<cluster>, taskDefinition=<family>, count=1, capacityProviderStrategy=[{capacityProvider: <name>, weight: 1}]).
6. Observe that step 4 never yields an instance, so step 5 is never reached and the scenario is killed at its time budget with no emulator answer.
7. Re-replay ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task to confirm the fix; also confirm the stack deletes to DELETE_COMPLETE (the ClusterCapacityProviderAssociations delete handler currently leaves the association in place, making the provider undeletable).
