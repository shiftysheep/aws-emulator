Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task ecs.e2e-daemon-instance-join-schedules-task-consequence ecs.exec-disabled-task-session-rejected-while-enabled-streams
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 29362664935adf2aa519680a64fad689be3968a2

# ecs: a CloudFormation-provisioned ASG-backed capacity provider never yields an agent-connected container instance, so RunTask with its capacityProviderStrategy never places a task

> _Note: this issue was identified against the code base at commit `29362664935adf2aa519680a64fad689be3968a2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunTask

## Description
Cause 1 of 1: an ASG-backed AWS::ECS::CapacityProvider provisioned by CloudFormation and associated to a cluster never becomes usable capacity — no container instance ever registers ACTIVE/agentConnected, and RunTask with that capacityProviderStrategy never resolves to a placed task. The check is killed at its 60 s budget with nothing graded.

AWS:      Smithy (com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113). CapacityProviderStrategyItem documents that "Only capacity providers that are already associated with a cluster and have an ACTIVE or UPDATING status can be used in a capacity provider strategy" and that "If specifying a capacity provider that uses an Auto Scaling group, the capacity provider must already be created". ContainerInstance.status documents ACTIVE as "the container instance can accept tasks" and ContainerInstance.agentConnected documents "Only instances connected to an agent can accept task placement requests"; ContainerInstance.capacityProviderName is "The capacity provider that's associated with the container instance". Recorded behavior for the rest: after CreateStack reaches CREATE_COMPLETE for a stack holding AWS::ECS::Cluster, an AWS::EC2::LaunchTemplate over the ECS-optimized AMI, an AWS::AutoScaling::AutoScalingGroup (Min/Max/Desired 1), an AWS::ECS::CapacityProvider (AutoScalingGroupProvider, ManagedScaling ENABLED/TargetCapacity 100, ManagedTerminationProtection DISABLED) and AWS::ECS::ClusterCapacityProviderAssociations, ListContainerInstances(cluster, status='ACTIVE') returns one ARN, DescribeContainerInstances reports status 'ACTIVE' with agentConnected true, and RunTask(taskDefinition=<bridge revision>, count=1, capacityProviderStrategy=[{capacityProvider: <provider name from the request>, weight: 1}]) returns a task with no `failures` that leaves PENDING and reads lastStatus 'RUNNING', launchType 'EC2' and containerInstanceArn equal to that registered instance's ARN.
Emulator: nothing is served for any of those observables. The replay reports "Error: the check timed out: its process outlived its 60s budget and was killed": the poll for an ACTIVE, agent-connected container instance (600 s cap, itself bounded by the runner's remaining budget) never sees one, so the task-placement poll (180 s cap) is never satisfied either and the process is killed before the check can report its own, self-authored timeout message. No status code and no error code are returned at all — the calls succeed and simply keep answering an empty container-instance list.
Why:      a client that provisions EC2 capacity through a capacity provider has nothing to wait on and no error to act on. ListContainerInstances stays empty forever, so every bootstrap script that blocks on capacity hangs; RunTask against the provider returns a task that never leaves PENDING, so EC2-launch-type workloads stall silently instead of failing. A client cannot distinguish "capacity is still coming" from "capacity will never come".
Fix:      the ASG-backed capacity-provider reconciliation path — the capacity-provider/Auto Scaling group association must register container instances into the associated cluster (reaching ContainerInstance.status 'ACTIVE' with agentConnected true and capacityProviderName set to the provider), and RunTask's capacityProviderStrategy resolution must place tasks onto those instances with launchType 'EC2' and the placing instance's containerInstanceArn. This spans the CreateCapacityProvider/PutClusterCapacityProviders state and the RunTask placement handler.
Traces:   failing check ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task. The suite marked this check neither ALREADY FILED nor OWNED, so it carries no current replay key. Open issues describing neighbouring but different causes, which do NOT carry this check's key, and which a triager should merge with this filing: 20261218T111255Z-ecs-3-net-new-causes-updategateway-answers-accessdeniedexception.md, 20261028T235427Z-cloudformation-ecs-the-cdk-l2-ecs-asg-capacity.md (the CDK L2 variant of the deploy-and-register path), 20261207T081619Z-ecs-a-service-whose-capacity-provider-strategy-can.md (CreateService, not RunTask) and 20261208T131502Z-cloudwatch-ec2-ecs-a-managed-scaling-capacity-provider.md (the managed-scaling alarms, not instance registration).

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator booted from this checkout: 876/1109 passed (79.0%), 171 mismatched, 62 errored, 0 skipped, bootstrap_signal false. Service heading `### ecs`: 548/636 (86%), 87 failed — 86 of them marked OWNED by an existing issue and skipped; the one below carries no ALREADY FILED / OWNED marker.

[mismatch] ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task
  Error: the check timed out: its process outlived its 60s budget and was killed

  Expected (AWS):
    - ListContainerInstances(cluster=<stack cluster>, status='ACTIVE') -> one containerInstanceArn
    - DescribeContainerInstances(...) -> containerInstances[0].status == 'ACTIVE' and agentConnected == true
    - RunTask(cluster, taskDefinition=<family>, count=1, capacityProviderStrategy=[{capacityProvider: <cp name>, weight: 1}]) -> tasks[0] with empty `failures`
    - DescribeTasks(tasks=[<taskArn>]) -> lastStatus 'RUNNING', launchType 'EC2', containerInstanceArn == the ASG-registered instance ARN

  Actual (emulator): nothing graded. `_wait_container_instance_active` (600 s cap, reduced to the runner's remaining budget) polls ListContainerInstances/DescribeContainerInstances every 2 s and never observes an ACTIVE, agent-connected instance; because that wait never returns, `_wait_task_placed` (180 s cap) is never reached and the task never leaves PENDING. The runner kills the process at the 60 s budget before the check's own AssertionError ("no ACTIVE, agent-connected container instance registered to <cluster> within <N>s") can be emitted. Neither an HTTP error status nor an error code is produced — the calls return successfully with an empty containerInstanceArns list.

  Note on grading: the check deliberately caps each wait at the runner's remaining time minus 5 s and self-reports a non-graded TimeoutError when the budget, rather than the condition, ended the wait. The process being killed outright means the hang outlived even that bounded path.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. CreateStack with Capabilities=['CAPABILITY_IAM'] and a template containing:
   - AWS::ECS::Cluster (ClusterName=<cluster>)
   - AWS::IAM::Role + AWS::IAM::InstanceProfile for the EC2 container agent
   - AWS::EC2::LaunchTemplate with the ECS-optimized AMI id from SSM parameter /aws/service/ecs/optimized-ami/amazon-linux-2/recommended/image_id, InstanceType t3.micro, and UserData writing ECS_CLUSTER=<cluster> to /etc/ecs/ecs.config
   - AWS::AutoScaling::AutoScalingGroup over that launch template with MinSize/MaxSize/DesiredCapacity 1 in a public subnet
   - AWS::ECS::CapacityProvider (Name=<cp>, AutoScalingGroupProvider with AutoScalingGroupArn = Ref of the ASG, ManagedScaling Status ENABLED / TargetCapacity 100, ManagedTerminationProtection DISABLED)
   - AWS::ECS::ClusterCapacityProviderAssociations binding <cluster> to [<cp>] with DefaultCapacityProviderStrategy [{CapacityProvider: <cp>, Weight: 1}]
   Wait for CREATE_COMPLETE.
3. Poll ListContainerInstances(cluster=<cluster>, status='ACTIVE') and DescribeContainerInstances for an instance with status 'ACTIVE' and agentConnected true. Observed: containerInstanceArns stays empty indefinitely.
4. RegisterTaskDefinition(family=<family>, networkMode='bridge', containerDefinitions=[{name:'app', image:'public.ecr.aws/docker/library/busybox:1.36', command:['sh','-c','sleep 300'], memory:128, essential:true}]).
5. RunTask(cluster=<cluster>, taskDefinition=<family>, count=1, capacityProviderStrategy=[{capacityProvider: <cp>, weight: 1}]) and poll DescribeTasks for lastStatus in ('RUNNING','STOPPED'). Observed: the task never leaves PENDING, never acquires a containerInstanceArn, and the scenario is killed at its 60 s budget.
