Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs.linear-service-without-load-balancer-advanced-configuration-rejected ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task ecs.e2e-daemon-instance-join-schedules-task-consequence ecs.agent-endpoint-refuses-protection-over-2880-minutes-and-accepts-2880
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs.linear-service-without-load-balancer-advanced-configuration-rejected|run#35|AssertionError|assert got == ("ClientException", "advancedConfiguration field is required for all "
Issue-Key: ecs.agent-endpoint-refuses-protection-over-2880-minutes-and-accepts-2880|_wait_for#24|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 4863fabc08be9b7a2636dc10bd065e7bf37027c2

# ecs: 3 net-new causes — the LINEAR-strategy advancedConfiguration refusal is emulator-worded, an ASG-backed capacity provider never registers a container instance, and the task-protection 2880-minute boundary never resolves

> _Note: this issue was identified against the code base at commit `4863fabc08be9b7a2636dc10bd065e7bf37027c2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateService

## Description
Three net-new root causes in the ECS service/capacity-provider/task-protection surface. All three must be closed before submitting.

Cause 1 of 3: CreateService's refusal of a LINEAR deployment whose load balancer carries no advancedConfiguration uses emulator wording.
AWS: Smithy (ECS 2014-11-13) — LoadBalancer.advancedConfiguration is documented as 'The advanced settings for the load balancer used in blue/green deployments. Specify the alternate target group, listener rules, and IAM role required for traffic shifting'. A CreateService with deploymentConfiguration.strategy 'LINEAR' and a loadBalancers entry that omits advancedConfiguration is refused with HTTP 400, error code ClientException and the message 'advancedConfiguration field is required for all loadBalancers when using the linear deployment strategy' — entirely fixed text; nothing in it comes from the request or state. The same request with advancedConfiguration (alternateTargetGroupArn + productionListenerRule + roleArn) is accepted and DescribeServices echoes it back on loadBalancers[0].advancedConfiguration.
Emulator: the code is right but the message is 'advancedConfiguration field is required for all load balancers.' — 'load balancers.' (two words, trailing period) instead of 'loadBalancers', and the clause 'when using the linear deployment strategy' is dropped entirely.
Why: the message names no strategy, so a caller cannot tell which deployment strategy imposed the requirement; a client (or test) matching AWS's refusal text does not recognize the failure.
Fix: the refusal message in CreateService's deployment-strategy validation.
Traces: ecs.linear-service-without-load-balancer-advanced-configuration-rejected.

Cause 2 of 3: an ASG-backed ECS capacity provider never produces an ACTIVE, agent-connected container instance, so RunTask against it cannot be placed.
AWS: recorded behavior only — after a capacity provider backed by an Auto Scaling group is created (here through a CloudFormation stack) and associated with the cluster, the group's instance registers with the cluster and ListContainerInstances/DescribeContainerInstances report it with status 'ACTIVE' and agentConnected true. RunTask with capacityProviderStrategy [{capacityProvider: <name>, weight: 1}] then returns no failures and the task reaches lastStatus 'RUNNING' with launchType 'EC2' on exactly that containerInstanceArn.
Emulator: the check never completes and the suite reports 'the check timed out: its process outlived its 60s budget and was killed'. Hypothesis: no ACTIVE, agent-connected container instance ever appears for the ASG-backed provider, so the 600s wait for one (and then the stack teardown) outlives the budget.
Why: a client that provisions EC2 capacity through a capacity provider and then runs tasks on it is stuck forever — the cluster reports no capacity and RunTask has nowhere to place the task.
Fix: the capacity-provider/container-instance state — an ASG-backed capacity provider associated with a cluster must register its instances as ACTIVE and agent-connected, and RunTask's capacityProviderStrategy path must place onto them.
Traces: ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task.

Cause 3 of 3: the task-protection 2880-minute boundary is never resolved through the task agent endpoint or the API.
AWS: Smithy — UpdateTaskProtection.expiresInMinutes is a BoxedInteger and the operation models InvalidParameterException (400). Recorded behavior: expiresInMinutes 2880 is accepted (protection expires about 2880 minutes out, both through the in-task agent endpoint and the API), while 2881 is refused with error code InvalidParameterException and the message 'expiresInMinutes must be at most 2880' (fixed text, with the limit 2880 being the modeled bound), and the refused call leaves protectionEnabled and expirationDate unchanged. Clearing protection (protectionEnabled false) reports no failures and leaves no expirationDate.
Emulator: the check never completes and the suite reports 'Check timed out after 60.0s'. Hypothesis: the protected task or the in-task agent protection endpoint never reaches the state the check polls for, so the boundary (2880 accepted / 2881 refused) is never exercised.
Why: a client cannot discover the protection ceiling, and a task it believes protected for 2880 minutes may not be.
Fix: the UpdateTaskProtection handler's bound validation and the task agent protection endpoint that serves the same request in-task.
Traces: ecs.agent-endpoint-refuses-protection-over-2880-minutes-and-accepts-2880.

## Evidence
Behavioral replay of simparity-behavioral-aws-v1 (service heading '### ecs'):
- [mismatch] ecs.linear-service-without-load-balancer-advanced-configuration-rejected — AssertionError: "a LINEAR service whose load balancer has no advancedConfiguration was refused with ('ClientException', 'advancedConfiguration field is required for all load balancers.')". Expected ('ClientException', 'advancedConfiguration field is required for all loadBalancers when using the linear deployment strategy'). Request: CreateService(launchType FARGATE, deploymentController {type: ECS}, deploymentConfiguration {strategy: 'LINEAR', linearConfiguration {stepPercent: 50.0, stepBakeTimeInMinutes: 0}}, loadBalancers [{targetGroupArn, containerName 'web', containerPort 80}]).
- [mismatch] ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task — 'the check timed out: its process outlived its 60s budget and was killed'. The check waits up to 600s for `DescribeContainerInstances` to show an entry with status 'ACTIVE' and agentConnected true in the cluster the CFN-created ASG capacity provider is attached to, then asserts RunTask places onto it with launchType 'EC2' and lastStatus 'RUNNING'.
- [mismatch] ecs.agent-endpoint-refuses-protection-over-2880-minutes-and-accepts-2880 — 'Check timed out after 60.0s'. Expected: 2880 accepted (expirationDate ~2870-2881 minutes out) and UpdateTaskProtection(expiresInMinutes=2881) refused with ('InvalidParameterException', 'expiresInMinutes must be at most 2880') leaving the earlier protectionEnabled/expirationDate untouched.
Smithy (ECS 2014-11-13): LoadBalancer.advancedConfiguration (blue/green traffic-shifting settings); UpdateTaskProtection input cluster @required, tasks @required, protectionEnabled @required default false, expiresInMinutes BoxedInteger; errors include InvalidParameterException (400) and ClientException (400).

## Steps to Reproduce
1. Build and boot the emulator, then replay the behavioral suite.
2. Cause 1: CreateService with deploymentConfiguration {strategy: 'LINEAR', linearConfiguration {...}} and a loadBalancers entry without advancedConfiguration — the refusal is ClientException 'advancedConfiguration field is required for all load balancers.' instead of 'advancedConfiguration field is required for all loadBalancers when using the linear deployment strategy'.
3. Cause 2: deploy a CloudFormation stack that creates an Auto Scaling group plus an AWS::ECS::CapacityProvider attached to a cluster, then poll ListContainerInstances/DescribeContainerInstances for an ACTIVE, agentConnected instance; none appears. RunTask with capacityProviderStrategy on that provider then never places a task.
4. Cause 3: run a task, call UpdateTaskProtection(protectionEnabled=true, expiresInMinutes=2880) through the in-task agent endpoint and via the API, then UpdateTaskProtection(expiresInMinutes=2881) — the 2881 call must be refused with InvalidParameterException 'expiresInMinutes must be at most 2880' and must not change the existing protection.
