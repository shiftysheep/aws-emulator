Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task ecs.e2e-daemon-instance-join-schedules-task-consequence
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: beeda9e629e675849079de25a6a017abd1f02b7d

# ecs: a CloudFormation-declared ASG-backed AWS::ECS::CapacityProvider never becomes usable for RunTask — the deploy → container-instance-registration → placement path reaches no observable state and the check is killed at the harness cap

> _Note: this issue was identified against the code base at commit `beeda9e629e675849079de25a6a017abd1f02b7d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunTask

## Description
One root cause, grounded in the single failing behavioral check the suite lists under '### ecs' that it marks neither ALREADY FILED nor OWNED (a timed-out check produces no replay key, so the ownership index cannot bind it to any open issue — every other failure in this replay was already owned or filed).

Cause 1 of 1: a CloudFormation stack declaring AWS::ECS::Cluster + AWS::IAM::Role/AWS::IAM::InstanceProfile + AWS::EC2::LaunchTemplate (ECS_CLUSTER user data) + AWS::AutoScaling::AutoScalingGroup (Min/Max/Desired 1) + AWS::ECS::CapacityProvider (AutoScalingGroupProvider, ManagedScaling ENABLED, TargetCapacity 100, ManagedTerminationProtection DISABLED) + AWS::ECS::ClusterCapacityProviderAssociations produces no observable outcome at all, so the documented ASG-capacity-provider workflow (deploy the provider, let the ASG instance register as an ACTIVE agent-connected container instance, then RunTask with that capacityProviderStrategy) reaches no verdict. Failing check id for this cause: ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task.

AWS:      recorded behavior only for the sequencing; the modelled surface driven here is ECS PutClusterCapacityProviders (Smithy: cluster, capacityProviders and defaultCapacityProviderStrategy all @required; errors ClientException/ClusterNotFoundException/InvalidParameterException/ResourceInUseException/UpdateInProgressException at 400, ServerException at 500), DescribeContainerInstances (containerInstances @required; output containerInstances + failures) and RunTask (input capacityProviderStrategy: CapacityProviderStrategy, taskDefinition @required, tags @length max 50; output tasks + failures; errors ClientException/ClusterNotFoundException/InvalidParameterException/UnsupportedFeatureException at 400, AccessDeniedException 403, ServerException 500). The recording shows, in order: the stack converges to terminal CREATE_COMPLETE; the ASG launches its one instance, which registers with the named cluster so ListContainerInstances(status='ACTIVE')/DescribeContainerInstances answer with one container instance whose status is 'ACTIVE' and agentConnected is true; RegisterTaskDefinition of a bridge-network family succeeds; RunTask(cluster, taskDefinition=<family>, count=1, capacityProviderStrategy=[{capacityProvider: <provider>, weight: 1}]) returns failures == [] plus one task; and that task settles with launchType 'EC2', containerInstanceArn equal to the ASG-registered container instance's ARN, and lastStatus 'RUNNING' (never 'STOPPED'). The cluster name, provider name, family and the instance/task ARNs are values taken from the request and the emulator's state; the requirement is that each of those states is reached and readable, not any particular id.

Emulator: no observable outcome whatsoever. The replay verdict is only 'the check timed out: its process outlived its 60s budget and was killed' — no assertion in the check was ever reached, so the emulator produced neither a terminal stack status, nor an ACTIVE agent-connected container instance, nor a RunTask response, nor any status code / error code / message for any step. Every poll inside the check is itself bounded and clamped against the runner's remaining budget (container instance ACTIVE <= 600s, stack create <= 900s, task placement <= 180s), so whichever poll was still spinning would have raised its own message had the emulator ever answered; the process was killed while waiting on a state the emulator never reaches. Hypothesis: either the AWS::ECS::CapacityProvider / AWS::ECS::ClusterCapacityProviderAssociations / AWS::AutoScaling::AutoScalingGroup provisioners leave the create unresolved (no terminal stack state), or the stack completes but no ASG-launched instance is ever registered as an ACTIVE, agent-connected container instance of the cluster, so the registration poll spins to the cap.

Why:      a client following AWS's ASG-capacity-provider workflow gets no status it can branch on — no terminal CloudFormation state, no registered container instance and no RunTask result — and an indefinite hang is indistinguishable from an unsupported resource type. An EC2 capacity provider is the only way to place non-Fargate tasks declared from a stack, so every stack-driven EC2 placement scenario is blocked behind this, and nothing ever answers with the ECS refusal (ClientException / InvalidParameterException at 400) the model would require if the provider were genuinely unusable.

Fix:      the CloudFormation resource provisioners for AWS::ECS::CapacityProvider and AWS::ECS::ClusterCapacityProviderAssociations (with the AWS::AutoScaling::AutoScalingGroup + AWS::EC2::LaunchTemplate pair they depend on) must always drive the stack create to a terminal state instead of leaving it unresolved, and the ECS crate's container-instance state must register an instance launched by the provider's Auto Scaling group as an ACTIVE, agentConnected container instance of the associated cluster, so RunTask's handler can place an EC2-launchType task on it. Related open issues a fixer should read but which do NOT carry this check's replay key (the suite bound nothing to them, so this is filed to keep the failure visible rather than as a second cause — closing one should close the others): 20261225T073319Z-ecs-a-cfn-declared-asg-backed-capacity-provider-91b87a.md, 20261225T045644Z-ecs-a-cfn-declared-asg-backed-capacity-provider.md, 20261224T204232Z-ecs-runtask-with-a-capacityproviderstrategy-naming-a-cloudformation.md and 20261219T084254Z-ecs-2-net-new-causes-listgatewayclusterassociations-never-validates.md all report this same deploy-and-register path; 20261028T235427Z-cloudformation-ecs-the-cdk-l2-ecs-asg-capacity.md is the CDK-side variant under a different service token; 20261117T121318Z-cloudformation-ecs-an-aws-ecs-capacityprovider-cannot-be.md is about in-place UpdateStack of a provider, not a create that never settles.

Traces:   ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task.

## Evidence
Failing check ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task — verdict [mismatch], detail verbatim: 'Error: the check timed out: its process outlived its 60s budget and was killed'. No assertion was reached, so the emulator produced no status code, error code or error message for any step of the scenario.

Expected (AWS), in order:
  1. CreateStack of the capacity-provider template (Cluster, InstanceRole, InstanceProfile, LaunchTemplate with ECS_CLUSTER user data, Asg Min/Max/Desired 1, CapacityProvider with ManagedScaling ENABLED / TargetCapacity 100 / ManagedTerminationProtection DISABLED, ClusterCapacityProviderAssociations binding it as the cluster's default strategy) reaches terminal CREATE_COMPLETE.
  2. ListContainerInstances(cluster, status='ACTIVE') returns one ARN and DescribeContainerInstances reports it with status 'ACTIVE' and agentConnected true.
  3. RegisterTaskDefinition(family, networkMode='bridge', one essential container with memory 128) succeeds.
  4. RunTask(cluster, taskDefinition=family, count=1, capacityProviderStrategy=[{capacityProvider: <provider>, weight: 1}]) returns failures == [] and one task.
  5. That task settles with launchType 'EC2', containerInstanceArn == the ASG-registered container instance ARN, and lastStatus 'RUNNING'.

Actual (emulator): none of the above was observed — the process was killed at the harness cap with no assertion result. Other multi-step CloudFormation deploy checks in this same replay (for example under cloudformation__ec2__ecs, 2/2 passed) do complete inside the same cap, so the cap alone does not explain the verdict.

## Steps to Reproduce
1. git_clone this checkout and boot the emulator.
2. Resolve the shared network's VPC, a subnet and its default security group, and ssm.GetParameter('/aws/service/ecs/optimized-ami/amazon-linux-2/recommended/image_id') for an ImageId.
3. cloudformation.CreateStack with a template containing AWS::ECS::Cluster, AWS::IAM::Role + AWS::IAM::InstanceProfile, AWS::EC2::LaunchTemplate with ECS_CLUSTER user data, AWS::AutoScaling::AutoScalingGroup Min/Max/Desired 1 in that subnet, AWS::ECS::CapacityProvider over that ASG (ManagedScaling ENABLED, TargetCapacity 100, ManagedTerminationProtection DISABLED) and AWS::ECS::ClusterCapacityProviderAssociations binding it as the cluster's default strategy; poll DescribeStacks for a terminal status and observe whether one is ever reached.
4. Poll ecs.ListContainerInstances(cluster, status='ACTIVE') / ecs.DescribeContainerInstances — expect one ASG-launched instance reading status 'ACTIVE' with agentConnected true.
5. ecs.RegisterTaskDefinition(family, networkMode='bridge', one essential container, memory 128).
6. ecs.RunTask(cluster=<cluster>, taskDefinition=<family>, count=1, capacityProviderStrategy=[{capacityProvider: <provider>, weight: 1}]) — expect failures == [] and a task that settles lastStatus 'RUNNING' with launchType 'EC2' on that container instance ARN.
7. Re-replay the check id in trace_ids.
