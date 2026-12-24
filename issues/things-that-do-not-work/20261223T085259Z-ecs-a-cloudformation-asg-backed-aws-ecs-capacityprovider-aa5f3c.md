Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task ecs.e2e-daemon-instance-join-schedules-task-consequence
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 0b816a176df30b6c3a6f0c4d2d329beb428a65da

# ecs: a CloudFormation ASG-backed AWS::ECS::CapacityProvider associated with a cluster still yields no ACTIVE container instance, so RunTask with that capacityProviderStrategy can never place a task

> _Note: this issue was identified against the code base at commit `0b816a176df30b6c3a6f0c4d2d329beb428a65da`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunTask

## Description
Cause 1 of 1: a CloudFormation-provisioned, Auto-Scaling-group-backed AWS::ECS::CapacityProvider bound to a cluster by AWS::ECS::ClusterCapacityProviderAssociations never produces a registered container instance, so the cluster has no EC2 capacity and RunTask with that capacityProviderStrategy has nothing to place on; the scenario reaches no verdict at all.
AWS:      Smithy (com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113) models RunTask with capacityProviderStrategy (CapacityProviderStrategyItem list) and returns tasks + failures; the read-backs are Task.launchType, Task.containerInstanceArn and Task.lastStatus, and the capacity is read through ListContainerInstances/DescribeContainerInstances where ContainerInstance.status 'ACTIVE' "indicates that the container instance can accept tasks" and capacityProviderName names the provider it belongs to. Recorded behavior for the end-to-end relation: a stack holding AWS::ECS::Cluster, an AWS::EC2::LaunchTemplate for the ECS-optimized AMI whose UserData writes ECS_CLUSTER, an AWS::AutoScaling::AutoScalingGroup with DesiredCapacity 1, an AWS::ECS::CapacityProvider over that ASG (ManagedScaling ENABLED, TargetCapacity 100) and AWS::ECS::ClusterCapacityProviderAssociations reaches CREATE_COMPLETE, and the instance the ASG launches registers into the cluster and is reported ACTIVE; RunTask(cluster, taskDefinition, count=1, capacityProviderStrategy=[{capacityProvider, weight 1}]) then returns failures == [] and the task settles with launchType 'EC2', containerInstanceArn equal to that instance and lastStatus 'RUNNING'.
Emulator: the check is killed — 'the check timed out: its process outlived its 60s budget and was killed' — with no assertion reached. Its waits are budget-aware (each poll clamps to the runner's remaining time so it can fail with its own message), so a kill means a wait the emulator leaves permanently unsatisfiable: no ACTIVE container instance ever appears for the ASG-backed provider, and the RunTask read-backs are unreachable. Hypothesis: the capacity provider's Auto Scaling group association does not drive container-instance registration, so the cluster stays empty. The 60 s figure is the harness budget, not a requirement.
Why:      ASG + capacity provider + cluster association declared in CloudFormation is the recommended way to give an ECS cluster EC2 capacity. It produces no capacity at all here, so a client has nothing to place on, and because the reads hang rather than refuse it cannot tell 'capacity still warming' from 'this will never happen'.
Fix:      the capacity-provider/container-instance registration path in the ecs service — an Auto Scaling group behind a capacity provider associated with a cluster must register its instances as ACTIVE container instances carrying that capacityProviderName — plus the RunTask placement path that resolves a capacityProviderStrategy onto such an instance and reports launchType 'EC2' with the placing containerInstanceArn.
Traces:   ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task.
Related OPEN issues that do not carry this check's replay key in a way the replay recognised (it was reported with neither an ALREADY FILED nor an OWNED by marker in this run) and therefore do not cover it: 20261222T001029Z-ecs-2-net-new-causes-continueservicedeployment-never-validates.md (its Cause 2 describes the same symptom), 20261218T150504Z-ecs-a-cloudformation-provisioned-asg-backed-capacity-provider.md, 20261219T150317Z-ecs-a-cloudformation-asg-backed-aws-ecs-capacityprovider.md, 20261220T084925Z-ecs-a-cloudformation-asg-backed-aws-ecs-capacityprovider-06fc9f.md, 20261220T142835Z-ecs-a-cloudformation-asg-backed-aws-ecs-capacityprovider-e1a6ba.md, 20261220T163754Z-ecs-a-cloudformation-asg-backed-aws-ecs-capacityprovider-b593dc.md, 20261221T061344Z-ecs-2-net-new-causes-a-cloudformation-asg.md, 20261221T131953Z-ecs-a-cloudformation-asg-backed-aws-ecs-capacityprovider-6f64c7.md; for the CloudFormation resource itself see 20261117T121318Z-cloudformation-ecs-an-aws-ecs-capacityprovider-cannot-be.md (different service token). The symptom is still reproducing against this checkout.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator booted from this checkout: 900/1109 passed (81.2%), 147 mismatched, 62 errored, 0 skipped, bootstrap_signal false. Heading `### ecs`: 551/636 (87%), 84 failed; of those, exactly one carried neither an ALREADY FILED nor an OWNED by marker and is the one filed here.

[mismatch] ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task
  Error: the check timed out: its process outlived its 60s budget and was killed
  expected (AWS): after the stack reaches CREATE_COMPLETE, ListContainerInstances/DescribeContainerInstances return one ACTIVE container-instance arn for the cluster; RunTask(cluster, taskDefinition, count=1, capacityProviderStrategy=[{capacityProvider: <provider>, weight: 1}]) returns failures == [] and the task reaches launchType 'EC2', containerInstanceArn == that instance arn, lastStatus 'RUNNING'.
  actual (emulator): the run never gets past the wait for an ACTIVE container instance and is killed at the harness budget; no RunTask read-back is ever reached.
  Smithy: RunTask input member capacityProviderStrategy -> CapacityProviderStrategyItem list; ContainerInstance.status ACTIVE "indicates that the container instance can accept tasks"; ContainerInstance.capacityProviderName = "The capacity provider that's associated with the container instance".

## Steps to Reproduce
Boot the emulator from this checkout.
1. ssm GetParameter('/aws/service/ecs/optimized-ami/amazon-linux-2/recommended/image_id'); pick a default subnet and security group.
2. cloudformation CreateStack with AWS::ECS::Cluster, an IAM role + instance profile for the host, AWS::EC2::LaunchTemplate (that AMI, t3.micro, UserData 'echo ECS_CLUSTER=<ClusterName> >> /etc/ecs/ecs.config'), AWS::AutoScaling::AutoScalingGroup (Min/Max/Desired 1), AWS::ECS::CapacityProvider over that ASG (ManagedScaling ENABLED, TargetCapacity 100, ManagedTerminationProtection DISABLED) and AWS::ECS::ClusterCapacityProviderAssociations binding the provider to the cluster; wait for CREATE_COMPLETE.
3. Poll ecs ListContainerInstances + DescribeContainerInstances on the cluster for an ACTIVE instance — none ever appears.
4. RegisterTaskDefinition (networkMode bridge, one small container, memory 128) and RunTask(cluster, taskDefinition, count=1, capacityProviderStrategy=[{capacityProvider: <provider name>, weight: 1}]); DescribeTasks for launchType / containerInstanceArn / lastStatus.
5. Re-replay ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task.
