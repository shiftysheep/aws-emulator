Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task ecs.e2e-daemon-instance-join-schedules-task-consequence
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: d9ab3b52461ec6d36b7ee1a66c1ae0c00b949b18

# ecs: a CloudFormation-provisioned ASG-backed AWS::ECS::CapacityProvider estate never becomes usable for RunTask — no ACTIVE container instance / RUNNING task ever appears and the scenario is killed at its budget

> _Note: this issue was identified against the code base at commit `d9ab3b52461ec6d36b7ee1a66c1ae0c00b949b18`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunTask

## Description
Cause 1 of 1: an ECS cluster whose capacity comes from a CloudFormation-deployed ASG-backed AWS::ECS::CapacityProvider plus ClusterCapacityProviderAssociations never reaches the state in which a capacityProviderStrategy RunTask can be served, so the whole happy path is unobservable.

AWS: recorded behavior only (no single modeled member states the lifecycle). After a stack containing AWS::ECS::Cluster, an Auto Scaling group built from an ECS-optimized AMI, AWS::ECS::CapacityProvider over that ASG and AWS::ECS::ClusterCapacityProviderAssociations reaches CREATE_COMPLETE, the ASG's instance registers with the cluster and ListContainerInstances/DescribeContainerInstances report it with status ACTIVE and its agent connected. RunTask(cluster=<cluster>, taskDefinition=<family>, count=1, capacityProviderStrategy=[{capacityProvider:<cp>, weight:1}]) then returns a task with no `failures`, and DescribeTasks reports that task with launchType `EC2`, containerInstanceArn equal to the ASG-registered container instance, and lastStatus progressing to `RUNNING`.

Emulator: the scenario never produces any of those observables inside its budget — the replay is killed with `the check timed out: its process outlived its 60s budget and was killed`, so nothing downstream of the stack deploy (the ACTIVE container instance from the ASG, the capacityProviderStrategy RunTask, the EC2 launchType and the RUNNING placement on that instance) is ever answered. The emulator is the thing being waited on: the check only polls ECS describe/list calls against it.

Why: a client that provisions ECS capacity the standard CloudFormation way (ASG -> capacity provider -> cluster association) gets a cluster that can never place a task. Every capacityProviderStrategy RunTask against such a cluster hangs or reports failures, and the launchType/containerInstanceArn a caller uses to confirm the placement never appears — the whole EC2 capacity-provider path is unusable rather than merely imprecise.

Fix: the ECS container-instance registration/placement state behind an ASG-backed capacity provider — the capacity provider's Auto Scaling group must register a container instance into the associated cluster and mark it ACTIVE, and RunTask's capacityProviderStrategy path must then place the task on it (launchType EC2, containerInstanceArn = that instance) and drive it to RUNNING.

Related (not covering this cause): open issues 20261218T150504Z-ecs-a-cloudformation-provisioned-asg-backed-capacity-provider.md and 20261219T150317Z-ecs-a-cloudformation-asg-backed-aws-ecs-capacityprovider.md describe the same estate; 20261028T235427Z-cloudformation-ecs-the-cdk-l2-ecs-asg-capacity.md covers the CDK L2 variant and 20261207T081619Z-ecs-a-service-whose-capacity-provider-strategy-can.md the service-side variant. None of them carried this check's replay key, so it is filed here with that key.

Traces: ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task.

## Evidence
Check: ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task
Verdict: mismatch
Error: the check timed out: its process outlived its 60s budget and was killed

Expected (AWS), after the capacity-provider stack reaches CREATE_COMPLETE:
  - ListContainerInstances(cluster)/DescribeContainerInstances report one instance with status ACTIVE (a non-empty containerInstanceArn)
  - RunTask(cluster, taskDefinition=<family>, count=1, capacityProviderStrategy=[{capacityProvider: <cp>, weight: 1}]) -> no 'failures', one task returned
  - DescribeTasks on that task: launchType == 'EC2', containerInstanceArn == the ASG-registered container instance, lastStatus reaching 'RUNNING' (not 'STOPPED')

Actual (emulator): none of the above is ever observed — the run is killed at its 60s budget while polling for the ACTIVE container instance / the task's placement, so the capacityProviderStrategy RunTask path reaches no verdict at all.

## Steps to Reproduce
1. Read the ECS-optimized AMI id from SSM parameter /aws/service/ecs/optimized-ami/amazon-linux-2/recommended/image_id and pick a default subnet + security group.
2. CreateStack with a template containing: AWS::ECS::Cluster (ClusterName), an IAM instance role/profile with AmazonEC2ContainerServiceforEC2Role, an AWS::AutoScaling::LaunchConfiguration/LaunchTemplate using that AMI and an ECS_CLUSTER user-data, an AWS::AutoScaling::AutoScalingGroup over the subnet, AWS::ECS::CapacityProvider (AutoScalingGroupProvider over that ASG) and AWS::ECS::ClusterCapacityProviderAssociations binding the provider to the cluster. Wait for CREATE_COMPLETE.
3. Poll ListContainerInstances/DescribeContainerInstances on the cluster for an instance with status ACTIVE.
4. RegisterTaskDefinition with networkMode 'bridge' and one busybox container (memory 128).
5. RunTask(cluster=<cluster>, taskDefinition=<family>, count=1, capacityProviderStrategy=[{capacityProvider: <cp-name>, weight: 1}]).
6. DescribeTasks and wait for lastStatus RUNNING; assert launchType == 'EC2' and containerInstanceArn == the ASG-registered instance.
7. Observe that step 3 (and therefore 5-6) never completes: no ACTIVE container instance is ever produced for the ASG-backed capacity provider and the run is killed at its budget.
