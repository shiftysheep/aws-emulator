Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task ecs.e2e-daemon-instance-join-schedules-task-consequence
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: ce106bb55456b0c72a5a64790e412387dd156bf3

# ecs: a CloudFormation-provisioned ASG-backed AWS::ECS::CapacityProvider still yields no ACTIVE container instance, so RunTask with its capacityProviderStrategy can never place a task

> _Note: this issue was identified against the code base at commit `ce106bb55456b0c72a5a64790e412387dd156bf3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunTask

## Description
One net-new root cause under the `### ecs` heading of this replay. The failing check carries neither an ALREADY FILED nor an OWNED by marker, so the replay did not place it on any existing issue; it is the only ecs failure in this replay that is not already owned.

Cause 1 of 1: a CloudFormation stack that provisions the recommended EC2-capacity estate — AWS::ECS::Cluster + AWS::EC2::LaunchTemplate (ECS-optimized AMI, UserData setting ECS_CLUSTER) + AWS::AutoScaling::AutoScalingGroup + AWS::ECS::CapacityProvider over that ASG + AWS::ECS::ClusterCapacityProviderAssociations — never produces an ACTIVE, agent-connected container instance in the cluster, so RunTask with that capacityProviderStrategy has nothing to place on and the whole scenario reaches no verdict.

AWS:      Smithy (com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113) models RunTask with input members taskDefinition (String, required), cluster, count (BoxedInteger) and capacityProviderStrategy (list of CapacityProviderStrategyItem), and output members tasks (Tasks) and failures (Failures); its modelled client errors are ClusterNotFoundException, InvalidParameterException, ClientException, ConflictException, UnsupportedFeatureException and others, all httpError 400 (AccessDeniedException 403, ServerException 500). The end-to-end relation itself is recorded behavior only: after the stack reaches CREATE_COMPLETE, the instance the ASG launches registers into the cluster, so ListContainerInstances(cluster, status='ACTIVE') returns one arn and DescribeContainerInstances reports it with status 'ACTIVE' and agentConnected true. RunTask(cluster, taskDefinition, count=1, capacityProviderStrategy=[{capacityProvider: <provider>, weight: 1}]) then returns HTTP 200 with failures == [] and one task, and that task settles with launchType 'EC2', containerInstanceArn equal to the registered instance's arn and lastStatus 'RUNNING' (never STOPPED with a stoppedReason).

Emulator: the check reaches no assertion at all — it is reported as 'the check timed out: its process outlived its 60s budget and was killed'. Every wait in this scenario is budget-aware (each poll clamps its deadline to the runner's remaining time so it can fail with its own message), so a hard kill means a wait the emulator leaves permanently unsatisfiable rather than a slow-but-progressing one: the run never gets past the poll for an ACTIVE, agent-connected container instance, whose own failure text is 'no ACTIVE, agent-connected container instance registered to <cluster> within <timeout>s' / 'no ACTIVE container instance arn returned for the ASG-backed capacity provider'. The RunTask read-backs (failures, launchType, containerInstanceArn, lastStatus) are therefore never exercised. Hypothesis: associating an Auto Scaling group behind an AWS::ECS::CapacityProvider with a cluster does not drive container-instance registration, so the cluster stays empty forever and nothing in the capacity-provider placement path can run. The 60 s figure is the harness budget, not a requirement, and no status or error code is observable because nothing is refused — the reads simply never become true.

Why:      the documented, recommended way to give an ECS cluster EC2 capacity (ASG + capacity provider + cluster association, declared in CloudFormation) delivers no capacity. A client that follows it has nothing to place tasks on, and because the capacity reads hang rather than refuse, it cannot distinguish 'capacity still warming up' from 'this will never happen': there is no failure, no refusal and no stopped task to key a retry or an alarm off. Every workload that provisions EC2 capacity this way — the standard CDK/CloudFormation ECS-on-EC2 pattern — stalls indefinitely instead of either working or failing fast.

Fix:      the capacity-provider / container-instance registration path in the ecs service's state — an Auto Scaling group behind a capacity provider that is associated with a cluster must register its launched instances as ACTIVE, agent-connected container instances visible to ListContainerInstances/DescribeContainerInstances — and then the RunTask placement path that resolves a capacityProviderStrategy onto such an instance and reports the task with launchType 'EC2', the placing containerInstanceArn and lastStatus progressing to RUNNING.

Traces:   ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task.

Related OPEN issues that describe the same symptom but do NOT carry this check's replay key, and therefore do not cover it: 20261218T150504Z-ecs-a-cloudformation-provisioned-asg-backed-capacity-provider.md, 20261219T150317Z-ecs-a-cloudformation-asg-backed-aws-ecs-capacityprovider.md, 20261220T084925Z-ecs-a-cloudformation-asg-backed-aws-ecs-capacityprovider-06fc9f.md, 20261220T163754Z-ecs-a-cloudformation-asg-backed-aws-ecs-capacityprovider-b593dc.md, 20261220T043316Z-ecs-2-net-new-causes-a-cfn-asg.md, 20261221T061344Z-ecs-2-net-new-causes-a-cloudformation-asg.md, 20261222T001029Z-ecs-2-net-new-causes-continueservicedeployment-never-validates.md (its Cause 2) and, for the CloudFormation resource itself under a different service token, 20261117T121318Z-cloudformation-ecs-an-aws-ecs-capacityprovider-cannot-be.md and 20261028T235427Z-cloudformation-ecs-the-cdk-l2-ecs-asg-capacity.md. The symptom is still reproducing on this commit and the replay left this check unowned.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator booted from this checkout: 899/1109 passed (81.1%), 148 mismatched, 62 errored, 0 skipped, bootstrap_signal false. Heading `### ecs`: 549/636 (86%), 86 failed; 85 of those carry an OWNED by marker and are skipped, leaving exactly one net-new failure, clustered here.

[mismatch] ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task
  Error: the check timed out: its process outlived its 60s budget and was killed (no assertion reached).
  expected (AWS): after the CFN stack reaches CREATE_COMPLETE —
    * ListContainerInstances(cluster=<ClusterName>, status='ACTIVE') returns one containerInstanceArn, and DescribeContainerInstances reports it with status == 'ACTIVE' and agentConnected == true;
    * RunTask(cluster=<ClusterName>, taskDefinition=<family>, count=1, capacityProviderStrategy=[{capacityProvider: <provider name>, weight: 1}]) -> HTTP 200, failures == [], one task returned;
    * DescribeTasks on that taskArn settles with launchType == 'EC2', containerInstanceArn == the ASG-registered instance arn, lastStatus == 'RUNNING' (not 'STOPPED' with a stoppedReason).
  actual (emulator): the wait for an ACTIVE, agent-connected container instance never becomes true; the process is killed at the harness budget before the assertion 'no ACTIVE container instance arn returned for the ASG-backed capacity provider' can even be raised, so no RunTask response, status code or error code is ever produced. Nothing is refused — the capacity simply never appears.
  Smithy (services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/smithy-model/com-amazonaws-ecs-amazonec2containerservicev20141113.json): RunTask input {taskDefinition: String required, cluster: String, count: BoxedInteger, capacityProviderStrategy: CapacityProviderStrategy, launchType: LaunchType, tags: Tags @length(0..50), ...}; output {tasks: Tasks, failures: Failures}; errors include ClusterNotFoundException / InvalidParameterException / ClientException / ConflictException / UnsupportedFeatureException (client, httpError 400), AccessDeniedException (403), ServerException (500).

## Steps to Reproduce
Boot the emulator from this checkout.

1. ssm GetParameter(Name='/aws/service/ecs/optimized-ami/amazon-linux-2/recommended/image_id') for the ECS-optimized AMI id; pick a subnet and the default security group of the shared VPC.
2. cloudformation CreateStack(Capabilities=['CAPABILITY_IAM'], OnFailure='DELETE') with: AWS::ECS::Cluster (ClusterName); AWS::IAM::Role for ec2.amazonaws.com with AmazonEC2ContainerServiceforEC2Role + AWS::IAM::InstanceProfile; AWS::EC2::LaunchTemplate (that AMI, t3.micro, the instance profile, UserData base64 of '#!/bin/bash\necho ECS_CLUSTER=<ClusterName> >> /etc/ecs/ecs.config\n'); AWS::AutoScaling::AutoScalingGroup over that launch template with Min/Max/DesiredCapacity 1 in the subnet; AWS::ECS::CapacityProvider with AutoScalingGroupProvider {AutoScalingGroupArn: <the ASG>, ManagedScaling {Status: ENABLED, TargetCapacity: 100}, ManagedTerminationProtection: DISABLED}; AWS::ECS::ClusterCapacityProviderAssociations binding that provider to the cluster with DefaultCapacityProviderStrategy [{CapacityProvider: <provider>, Weight: 1}]. Wait for CREATE_COMPLETE.
3. Poll ecs ListContainerInstances(cluster, status='ACTIVE') and DescribeContainerInstances for an instance with status 'ACTIVE' and agentConnected true — observed: none ever appears, the poll never terminates with a true result.
4. RegisterTaskDefinition(family=<f>, networkMode='bridge', containerDefinitions=[{name:'app', image:'public.ecr.aws/docker/library/busybox:1.36', command:['sh','-c','sleep 300'], memory:128, essential:true}]).
5. RunTask(cluster=<ClusterName>, taskDefinition=<f>, count=1, capacityProviderStrategy=[{capacityProvider: <provider name>, weight: 1}]) and DescribeTasks on the returned taskArn; check failures == [], launchType == 'EC2', containerInstanceArn == the instance arn from step 3 and lastStatus == 'RUNNING'.
6. Re-replay ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task.
