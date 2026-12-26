Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task ecs.e2e-daemon-instance-join-schedules-task-consequence
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: c1deafd518e1718bb4def698d22ab34c3bf670c2

# ecs: a CFN-declared ASG-backed capacity provider still never becomes usable for RunTask — the deploy-and-register path reaches no observable state and the check is killed at the harness cap (1 cause)

> _Note: this issue was identified against the code base at commit `c1deafd518e1718bb4def698d22ab34c3bf670c2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunTask

## Description
One root cause, grounded in 1 failing behavioral check the suite lists under '### ecs' and marks neither ALREADY FILED nor OWNED (a timed-out check carries no replay key, so the ownership index could not bind it).

Cause 1 of 1: a CloudFormation stack that declares AWS::ECS::Cluster + AWS::IAM::Role/InstanceProfile + AWS::EC2::LaunchTemplate + AWS::AutoScaling::AutoScalingGroup (Min/Max/Desired 1) + AWS::ECS::CapacityProvider (AutoScalingGroupProvider, ManagedScaling ENABLED, TargetCapacity 100, ManagedTerminationProtection DISABLED) + AWS::ECS::ClusterCapacityProviderAssociations produces no observable outcome at all, so the documented ASG-capacity-provider workflow (deploy the provider, let the ASG instance register as a container instance, then RunTask with that capacityProviderStrategy) reaches no verdict. Failing check id for this cause: ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task.

AWS:      recorded behavior only for the sequencing; the modelled surface the scenario drives is ECS CreateCapacityProvider (input autoScalingGroupProvider: AutoScalingGroupProvider), PutClusterCapacityProviders (cluster/capacityProviders/defaultCapacityProviderStrategy all @required) and RunTask (input capacityProviderStrategy: CapacityProviderStrategy; errors InvalidParameterException / ClientException / ClusterNotFoundException at 400, ServerException at 500). The recording shows: the stack converges to a terminal CREATE_COMPLETE; the ASG launches its one instance, which registers with the named cluster so ListContainerInstances/DescribeContainerInstances answer with one container instance at status ACTIVE; RegisterTaskDefinition of a bridge-network family succeeds; and RunTask(cluster, taskDefinition=<family>, count=1, capacityProviderStrategy=[{capacityProvider: <provider>, weight: 1}]) returns an empty failures list plus one task that settles with launchType 'EC2', containerInstanceArn equal to that ASG-registered container instance's ARN, and lastStatus 'RUNNING' (never 'STOPPED'). Cluster, provider, family and instance ARNs are values from the request and the emulator's state; the requirement is that each of those states is reached and readable.

Emulator: no observable outcome whatsoever. The replay verdict is only 'the check timed out: its process outlived its 60s budget and was killed' — no assertion in the check was ever reached, so the emulator produced neither a terminal stack state, nor an ACTIVE container instance, nor a RunTask response. Every poll inside the check is itself bounded and clamped by the runner's remaining budget (container-instance ACTIVE <=600s, task placement <=180s, all via ctx.time_left()), so each would have failed with its own message had it been the thing that ran out; the process was killed while a poll was still waiting for a state the emulator never reaches. Hypothesis: either the stack never reaches a terminal state (the AWS::ECS::CapacityProvider / AWS::ECS::ClusterCapacityProviderAssociations / AWS::AutoScaling::AutoScalingGroup provisioners leave the create unresolved), or the stack completes but no ASG-launched instance is ever registered as an ACTIVE container instance of the cluster, so the registration poll spins to the cap.

Why:      a client following AWS's ASG-capacity-provider workflow gets no status it can branch on — no terminal CloudFormation state, no registered container instance and no RunTask result — and a hang is indistinguishable from an unsupported resource type. Capacity on an EC2 capacity provider is the only way to place non-Fargate tasks declared from a stack, so every stack-driven EC2 placement scenario is blocked behind this, and nothing ever answers with the ECS refusal the model would require if the provider were genuinely unusable.

Fix:      the CloudFormation resource provisioners for AWS::ECS::CapacityProvider and AWS::ECS::ClusterCapacityProviderAssociations (and the AWS::AutoScaling::AutoScalingGroup + AWS::EC2::LaunchTemplate pair they depend on) must always drive the stack to a terminal state rather than leaving the create unresolved; and the ECS crate's container-instance state must register an instance launched by the provider's Auto Scaling group as an ACTIVE container instance of the associated cluster, so RunTask with that capacityProviderStrategy places an EC2-launchType task on it. Related open issues a fixer should read but which do not cover this check: 20261225T045644Z-ecs-a-cfn-declared-asg-backed-capacity-provider.md reports the same deploy-and-register path and names this check in its trace ids, but the suite did not bind this failure to it (a timeout carries no replay key), so this is filed to keep the failure visible rather than as a second cause — closing one should close the other; 20261028T235427Z-cloudformation-ecs-the-cdk-l2-ecs-asg-capacity.md reports the CDK-side variant under a different service token; and 20261117T121318Z-cloudformation-ecs-an-aws-ecs-capacityprovider-cannot-be.md is about in-place UpdateStack of a provider, not a create that never settles.

Traces:   ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task.

## Evidence
Failing check ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task — verdict [mismatch], detail verbatim: 'Error: the check timed out: its process outlived its 60s budget and was killed'. No assertion was reached, so the emulator produced no status code, error code or message for any step of the scenario.

Expected (AWS), in order:
  1. CreateStack of the capacity-provider template (Cluster, InstanceRole, InstanceProfile, LaunchTemplate with ECS_CLUSTER user data, Asg Min/Max/Desired 1, CapacityProvider with ManagedScaling ENABLED / TargetCapacity 100 / ManagedTerminationProtection DISABLED, ClusterCapacityProviderAssociations binding it as the cluster's default strategy) reaches a terminal CREATE_COMPLETE.
  2. ListContainerInstances/DescribeContainerInstances on the cluster answer with one ASG-launched container instance reading ACTIVE, with a non-empty containerInstanceArn.
  3. RegisterTaskDefinition(family, networkMode='bridge', one essential container with memory 128) succeeds.
  4. RunTask(cluster, taskDefinition=family, count=1, capacityProviderStrategy=[{capacityProvider: <provider>, weight: 1}]) returns failures == [] and one task.
  5. That task settles with launchType 'EC2', containerInstanceArn == the ASG-registered container instance ARN, and lastStatus 'RUNNING'.

Actual (emulator): none of the above was observed — the process was killed at the harness cap with no assertion result. Other multi-step CloudFormation deploy checks in this same replay do complete inside the same cap and fail on assertions, so the cap alone does not explain the verdict.

## Steps to Reproduce
1. git_clone this checkout and boot the emulator.
2. Resolve the shared network's VPC, a subnet and its default security group, and ssm.GetParameter('/aws/service/ecs/optimized-ami/amazon-linux-2/recommended/image_id') for an ImageId.
3. cloudformation.CreateStack with the template described above (AWS::ECS::Cluster, AWS::IAM::Role + AWS::IAM::InstanceProfile, AWS::EC2::LaunchTemplate with ECS_CLUSTER user data, AWS::AutoScaling::AutoScalingGroup Min/Max/Desired 1 in that subnet, AWS::ECS::CapacityProvider over that ASG with ManagedScaling ENABLED/TargetCapacity 100 and ManagedTerminationProtection DISABLED, AWS::ECS::ClusterCapacityProviderAssociations binding it as the cluster's default strategy) and poll DescribeStacks for a terminal status — observe whether one is ever reached.
4. Poll ecs.ListContainerInstances / ecs.DescribeContainerInstances on the cluster — expect one ASG-launched instance reading ACTIVE.
5. ecs.RegisterTaskDefinition(family, networkMode='bridge', one essential container, memory 128).
6. ecs.RunTask(cluster=<cluster>, taskDefinition=<family>, count=1, capacityProviderStrategy=[{capacityProvider: <provider>, weight: 1}]) — expect failures == [] and a task that settles RUNNING with launchType 'EC2' on that container instance ARN.
7. Re-replay the check id in trace_ids.
