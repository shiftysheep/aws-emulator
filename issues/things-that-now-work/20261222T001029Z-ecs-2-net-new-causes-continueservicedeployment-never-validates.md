Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs.continue-service-deployment-rejects-non-waiting-state ecs.service-deployment-blue-green-sequential-progress ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task ecs.e2e-daemon-instance-join-schedules-task-consequence ecs.exec-disabled-task-session-rejected-while-enabled-streams
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs|ContinueServiceDeployment|InvalidParameterException
Issue-Key: ecs.service-deployment-blue-green-sequential-progress|run#23|AssertionError|assert bad_message == "Invalid hookId: hookId must follow the format: ecs-{hookType}-{id}", f"unexpected message for a bogus hookId: {bad_message!r}"
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 7a312b5afb995269d6ffdc14076b60f8394fffbc

# ecs: 2 net-new causes — ContinueServiceDeployment never validates the hookId format (wrong InvalidParameterException message), and a CloudFormation ASG-backed capacity provider never yields a usable container instance for RunTask

> _Note: this issue was identified against the code base at commit `7a312b5afb995269d6ffdc14076b60f8394fffbc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ContinueServiceDeployment

## Description
Two net-new root causes under the `### ecs` heading of this replay (3 failing checks). None of the three carried an ALREADY FILED or an OWNED by marker, so the replay did not place them on an existing issue.

Cause 1 of 2: ContinueServiceDeployment accepts any hookId shape and answers the wrong InvalidParameterException message — it reports the hook as not associated/already spent instead of refusing the hookId for not matching the hookId format.
AWS:      Smithy (com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113) models ContinueServiceDeployment with required members serviceDeploymentArn and hookId (both String, no pattern constraint in the model) and binds InvalidParameterException (errorKind client, httpError 400) plus ServiceDeploymentNotFoundException; the hookId format rule itself is recorded behavior only. Recorded behavior: a hookId that does not match the hook-id format is refused BEFORE any lookup of the deployment's hooks, with HTTP 400, error code InvalidParameterException and the message `Invalid hookId: hookId must follow the format: ecs-{hookType}-{id}` — that text is entirely fixed, it interpolates nothing from the request (the literal braces around hookType and id are part of the wording). The recording shows this for a hookId with no `ecs-` prefix at all (`not-a-paused-hook`, on a plain rolling-update deployment with no lifecycle hook) and equally for a hookId that merely looks plausible (`ecs-pause-not-a-real-hook-id`, on a BLUE_GREEN deployment genuinely held AWAITING_ACTION at PRE_SCALE_UP), so the format check precedes both the 'is there a paused hook' and the 'is this hook mine' questions. A separate message, `Provided hookId is either completed, unavailable, or not associated with the given Resource ARN`, is what AWS returns for a correctly formatted hookId that is spent, unavailable or belongs to another resource.
Emulator: both calls are refused with the right code (InvalidParameterException) but with the association message — `Provided hookId is either completed, unavailable, or not associated with the given Resource ARN` — in place of `Invalid hookId: hookId must follow the format: ecs-{hookType}-{id}`. The emulator therefore has no hookId format validation at all and routes every unrecognised hookId through the association branch.
Why:      the two messages mean different things to an operator and to retry logic: the format message says the client built the id wrongly and retrying is pointless, while the association message says the hook was valid but has already been consumed or belongs elsewhere, which a deployment driver treats as a benign race (the hook already continued) and may swallow. A client that mis-renders a hookId gets told its deployment moved on instead of being told its request is malformed, and tooling that matches on the message text to distinguish the two cases takes the wrong branch.
Fix:      the ContinueServiceDeployment handler's input validation in the ecs service — add the hookId format check ahead of the hook lookup and have it raise InvalidParameterException with the format message, leaving the existing association message for well-formed but unknown/spent hook ids. No deployment state may change on either refusal.
Traces:   ecs.continue-service-deployment-rejects-non-waiting-state (hookId `not-a-paused-hook`, deployment IN_PROGRESS with no hooks), ecs.service-deployment-blue-green-sequential-progress (hookId `ecs-pause-not-a-real-hook-id`, deployment paused with a real AWAITING_ACTION hook; the preceding BLUE_GREEN setup, the deployment listing and the AWAITING_ACTION hook all pass, so only the message diverges).

Cause 2 of 2: a CloudFormation-provisioned, ASG-backed AWS::ECS::CapacityProvider associated with a cluster never yields an ACTIVE container instance, so RunTask with that capacityProviderStrategy can never place a task and the scenario reaches no verdict.
AWS:      Smithy models RunTask with capacityProviderStrategy (CapacityProviderStrategyItem) and returns tasks/failures; Task.launchType, Task.containerInstanceArn and Task.lastStatus are the modelled read-backs. Recorded behavior for the end-to-end relation: a stack holding AWS::ECS::Cluster, an AWS::EC2::LaunchTemplate for the ECS-optimized AMI whose UserData sets ECS_CLUSTER, an AWS::AutoScaling::AutoScalingGroup with DesiredCapacity 1, an AWS::ECS::CapacityProvider over that ASG (ManagedScaling ENABLED, TargetCapacity 100, ManagedTerminationProtection DISABLED) and AWS::ECS::ClusterCapacityProviderAssociations reaches CREATE_COMPLETE, and the instance the ASG launches registers into the cluster: ListContainerInstances/DescribeContainerInstances report it ACTIVE. RunTask(cluster, taskDefinition, count=1, capacityProviderStrategy=[{capacityProvider, weight 1}]) then returns failures == [] and the task settles with launchType 'EC2', containerInstanceArn equal to that instance and lastStatus 'RUNNING'.
Emulator: the check is killed — 'the check timed out: its process outlived its 60s budget and was killed' — with no assertion reached. The scenario's waits are budget-aware (each poll clamps itself to the runner's remaining time so it can fail with its own message), so a kill means a wait the emulator leaves permanently unsatisfiable: no ACTIVE container instance ever appears for the ASG-backed provider, so the RunTask read-backs are unreachable. Hypothesis: the capacity provider's Auto Scaling group association does not drive container-instance registration, so the cluster stays empty. The 60 s figure is the harness budget, not a requirement.
Why:      the recommended way to give an ECS cluster EC2 capacity — ASG + capacity provider + cluster association, declared in CloudFormation — produces no capacity at all. A client then has nothing to place on, and because the reads hang rather than refuse it cannot distinguish 'capacity still warming' from 'this will never happen'.
Fix:      the capacity-provider/container-instance registration path in the ecs service — an Auto Scaling group behind a capacity provider associated with a cluster must register its instances as ACTIVE container instances — and the RunTask placement path that resolves a capacityProviderStrategy onto such an instance and reports launchType 'EC2' with the placing containerInstanceArn.
Traces:   ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task.
Related OPEN issues that do NOT carry this check's replay key and therefore do not cover it: 20261218T150504Z-ecs-a-cloudformation-provisioned-asg-backed-capacity-provider.md, 20261219T084254Z-ecs-2-net-new-causes-listgatewayclusterassociations-never-validates.md, 20261219T150317Z-ecs-a-cloudformation-asg-backed-aws-ecs-capacityprovider.md, 20261220T084925Z-ecs-a-cloudformation-asg-backed-aws-ecs-capacityprovider-06fc9f.md, 20261220T142835Z-ecs-a-cloudformation-asg-backed-aws-ecs-capacityprovider-e1a6ba.md, 20261220T163754Z-ecs-a-cloudformation-asg-backed-aws-ecs-capacityprovider-b593dc.md, 20261221T061344Z-ecs-2-net-new-causes-a-cloudformation-asg.md and 20261221T131953Z-ecs-a-cloudformation-asg-backed-aws-ecs-capacityprovider-6f64c7.md — the same symptom has been reported repeatedly and is still reproducing; for the CloudFormation resource itself see 20261117T121318Z-cloudformation-ecs-an-aws-ecs-capacityprovider-cannot-be.md (different service token).

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator booted from this checkout: 897/1109 passed (80.9%), 150 mismatched, 62 errored, 0 skipped, bootstrap_signal false. Heading `### ecs`: 548/636 (86%), 87 failed; of those, three carry neither an ALREADY FILED nor an OWNED by marker and are the three clustered here.

Cause 1:
[mismatch] ecs.continue-service-deployment-rejects-non-waiting-state
  Call: ContinueServiceDeployment(serviceDeploymentArn=<the service's IN_PROGRESS deployment, lifecycleHookDetails empty>, hookId='not-a-paused-hook', action='CONTINUE').
  expected: HTTP 400 InvalidParameterException, Message == 'Invalid hookId: hookId must follow the format: ecs-{hookType}-{id}' (fixed text, no request values).
  actual:   HTTP 400 InvalidParameterException, Message == 'Provided hookId is either completed, unavailable, or not associated with the given Resource ARN'.
  AssertionError: unexpected message: 'Provided hookId is either completed, unavailable, or not associated with the given Resource ARN'
[mismatch] ecs.service-deployment-blue-green-sequential-progress
  Setup that passes: CreateService with deploymentConfiguration {strategy: BLUE_GREEN, lifecycleHooks: [PAUSE@PRE_SCALE_UP, PAUSE@POST_SCALE_UP]}; ListServiceDeployments returns the deployment; DescribeServiceDeployments shows a hook with status AWAITING_ACTION.
  Call: ContinueServiceDeployment(serviceDeploymentArn=<that deployment>, hookId='ecs-pause-not-a-real-hook-id', action='CONTINUE').
  expected: HTTP 400 InvalidParameterException, Message == 'Invalid hookId: hookId must follow the format: ecs-{hookType}-{id}'.
  actual:   HTTP 400 InvalidParameterException, Message == 'Provided hookId is either completed, unavailable, or not associated with the given Resource ARN'.
  AssertionError: unexpected message for a bogus hookId: 'Provided hookId is either completed, unavailable, or not associated with the given Resource ARN'
  Smithy: ContinueServiceDeployment input {serviceDeploymentArn: String required, hookId: String required, action: DeploymentLifecycleHookAction}; errors include InvalidParameterException (client, httpError 400) and ServiceDeploymentNotFoundException.

Cause 2:
[mismatch] ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task
  Error: the check timed out: its process outlived its 60s budget and was killed.
  expected (AWS): after the stack reaches CREATE_COMPLETE, ListContainerInstances/DescribeContainerInstances return one ACTIVE container-instance arn for the cluster; RunTask(cluster, taskDefinition, count=1, capacityProviderStrategy=[{capacityProvider: <provider>, weight: 1}]) returns failures == [] and the task reaches launchType 'EC2', containerInstanceArn == that instance arn, lastStatus 'RUNNING'.
  actual (emulator): the run never gets past the wait for an ACTIVE container instance (the assertion it is blocked before reaching is 'no ACTIVE container instance arn returned for the ASG-backed capacity provider') and is killed at the harness budget.

## Steps to Reproduce
Boot the emulator from this checkout.

Cause 1:
1. CreateCluster; RegisterTaskDefinition with one busybox container; CreateService(desiredCount=1, launchType='EC2', schedulingStrategy='REPLICA') in that empty cluster so its deployment stays IN_PROGRESS with no lifecycle hooks.
2. ListServiceDeployments(cluster, service) to get the serviceDeploymentArn; DescribeServiceDeployments confirms status PENDING/IN_PROGRESS and no lifecycleHookDetails.
3. ContinueServiceDeployment(serviceDeploymentArn=<that arn>, hookId='not-a-paused-hook', action='CONTINUE') — observed: InvalidParameterException with message 'Provided hookId is either completed, unavailable, or not associated with the given Resource ARN'; AWS answers InvalidParameterException with 'Invalid hookId: hookId must follow the format: ecs-{hookType}-{id}'.
4. Repeat on a deployment that really is paused: CreateService (FARGATE/awsvpc) with deploymentConfiguration {strategy: 'BLUE_GREEN', lifecycleHooks: [{targetType:'PAUSE', lifecycleStages:['PRE_SCALE_UP'], timeoutConfiguration:{timeoutInMinutes:10, action:'ROLLBACK'}}, {same for 'POST_SCALE_UP'}]}, wait for a hook with status AWAITING_ACTION, then call ContinueServiceDeployment(hookId='ecs-pause-not-a-real-hook-id', action='CONTINUE') — same wrong message; AWS still answers the format message, and the real hook must stay AWAITING_ACTION.
5. Re-replay ecs.continue-service-deployment-rejects-non-waiting-state and ecs.service-deployment-blue-green-sequential-progress.

Cause 2:
1. ssm GetParameter('/aws/service/ecs/optimized-ami/amazon-linux-2/recommended/image_id'); pick a default subnet and security group.
2. cloudformation CreateStack with AWS::ECS::Cluster, an IAM role + instance profile for the host, AWS::EC2::LaunchTemplate (that AMI, t3.micro, UserData 'echo ECS_CLUSTER=<ClusterName> >> /etc/ecs/ecs.config'), AWS::AutoScaling::AutoScalingGroup (Min/Max/Desired 1), AWS::ECS::CapacityProvider over that ASG (ManagedScaling ENABLED, TargetCapacity 100, ManagedTerminationProtection DISABLED) and AWS::ECS::ClusterCapacityProviderAssociations binding the provider to the cluster; wait for CREATE_COMPLETE.
3. Poll ecs ListContainerInstances + DescribeContainerInstances on the cluster for an ACTIVE instance — none ever appears.
4. RegisterTaskDefinition (networkMode bridge, one busybox container, memory 128) and RunTask(cluster, taskDefinition, count=1, capacityProviderStrategy=[{capacityProvider: <provider name>, weight: 1}]); DescribeTasks for launchType / containerInstanceArn / lastStatus.
5. Re-replay ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task.
