Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs.express-gateway-service-defaults-to-x86-and-publishes-its-own-url ecs.express-service-without-scaling-metric-tracks-average-cpu-at-sixty ecs.express-create-task-definition-with-primary-container-rejected ecs.express-service-task-definition-without-main-container-rejected ecs.express-update-deploys-with-canary-strategy
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs.express-gateway-service-defaults-to-x86-and-publishes-its-own-url|run#33|KeyError|paths = conf["ingressPaths"]
Issue-Key: ecs.express-service-without-scaling-metric-tracks-average-cpu-at-sixty|_wait_for#31|AssertionError|raise AssertionError(f"{what} did not happen within {budget_s:.0f}s; last read {value!r}")
Issue-Key: ecs.express-create-task-definition-with-primary-container-rejected|_wait_for#23|Timeout|time.sleep(2)
Issue-Key: ecs.express-service-task-definition-without-main-container-rejected|_until#32|Timeout|time.sleep(2)
Issue-Key: ecs.express-update-deploys-with-canary-strategy|_wait_for#19|Timeout|raise AssertionError(f"{what} not reached in {budget_s:.0f}s; last read {value!r}")
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 4863fabc08be9b7a2636dc10bd065e7bf37027c2

# ecs: 5 net-new causes in the Express gateway service surface — ingressPaths never serialized, no Application Auto Scaling target/policy created, and two CreateExpressGatewayService refusals and the CANARY update rollout never happen

> _Note: this issue was identified against the code base at commit `4863fabc08be9b7a2636dc10bd065e7bf37027c2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateExpressGatewayService

## Description
Five net-new root causes on the ECS Express gateway service surface (CreateExpressGatewayService / DescribeExpressGatewayService / UpdateExpressGatewayService). All five must be closed before submitting. The open issue 20261029T220901Z-ecs-express-gateway-and-daemon-operations-skip-validation.md covers a DIFFERENT set of express-gateway causes (blank executionRoleArn, cluster resolution order, ARN target-type classification on delete/describe) and carries none of the replay keys below.

Cause 1 of 5: DescribeExpressGatewayService omits ingressPaths from each active configuration.
AWS: Smithy (ECS 2014-11-13) — ExpressGatewayServiceConfiguration.ingressPaths targets IngressPathSummaries, documented as 'The entry point into this service revision.'; each IngressPathSummary has accessType (enum AccessType, @required) and endpoint (String, @required). An Express service standing on subnets with no route to the internet publishes exactly one ingress path with accessType PRIVATE and an endpoint whose host continues '<label>.ecs.<region>...'.
Emulator: service.activeConfigurations[0] has no ingressPaths member at all — the check dies with KeyError: 'ingressPaths' when reading conf['ingressPaths'] after the configuration has otherwise been read (cpuArchitecture and taskDefinitionArn are present).
Why: a client cannot discover the URL its own Express service is published on; strongly typed SDKs get an absent list rather than the one-element list AWS always returns, and nothing in the response tells the caller whether the endpoint is PRIVATE or PUBLIC.
Fix: the ExpressGatewayServiceConfiguration serializer and the Express-service state that should record the ingress path (access type + endpoint host) when the service's load balancer is provisioned.
Traces: ecs.express-gateway-service-defaults-to-x86-and-publishes-its-own-url.

Cause 2 of 5: creating an Express service registers no Application Auto Scaling scalable target and no scaling policy.
AWS: Smithy — ExpressGatewayScalingTarget.autoScalingMetric documents 'The default metric used for an Express service is CPUUtilization' and autoScalingTargetValue 'The default value for an Express service is 60'. Creating the service makes ECS register, through the infrastructure role, an application-autoscaling scalable target on ServiceNamespace 'ecs', ScalableDimension 'ecs:service:DesiredCount', ResourceId 'service/<cluster>/<service>' with the requested min/max task counts, plus a TargetTrackingScaling policy on the predefined metric ECSServiceAverageCPUUtilization (target 60) by default, or ECSServiceAverageMemoryUtilization at the requested target value when autoScalingMetric is AVERAGE_MEMORY.
Emulator: DescribeExpressGatewayService does echo the defaulted scalingTarget, but DescribeScalableTargets and DescribeScalingPolicies for that resource id stay empty for the whole budget — 'Application Auto Scaling to hold the default service's target and policy did not happen within 30s; last read ([], [])'.
Why: the Express service is not actually scalable — nothing the service promises in scalingTarget exists in Application Auto Scaling, so a client that reads/updates/deletes the generated target or policy, or that waits for it before scaling, never sees it.
Fix: the CreateExpressGatewayService handler's provisioning step — it must register the scalable target and put the target-tracking policy in the application-autoscaling state (and deregister them on delete), not only record the scalingTarget on its own configuration.
Traces: ecs.express-service-without-scaling-metric-tracks-average-cpu-at-sixty.

Cause 3 of 5: CreateExpressGatewayService does not refuse taskDefinitionArn together with primaryContainer.
AWS: recorded behavior only — the request is refused with HTTP 400, error code InvalidParameterException and the message 'primaryContainer, executionRoleArn, taskRoleArn, cpu, memory, and cpuArchitecture cannot be specified when taskDefinitionArn is provided.' (entirely fixed text; no values come from the request), and no service is created, so ListServices on the cluster still shows nothing named after it. The same request with taskDefinitionArn alone is accepted.
Emulator: the refusal does not arrive; the check never completes and the suite reports 'Check timed out after 60.0s'. Hypothesis: the mutually-exclusive-parameter check is missing, the create is accepted, and the check then spends the rest of its budget in the teardown that waits for the wrongly created service to go INACTIVE and for its load balancer, interfaces and groups to leave the VPC.
Why: a client that sends both forms gets a service built from parameters AWS would have rejected, and every negative test of the exclusivity rule passes wrongly.
Fix: CreateExpressGatewayService's validation stage — reject primaryContainer/executionRoleArn/taskRoleArn/cpu/memory/cpuArchitecture when taskDefinitionArn is present, before any state is created.
Traces: ecs.express-create-task-definition-with-primary-container-rejected.

Cause 4 of 5: CreateExpressGatewayService does not refuse a task definition with no container named Main.
AWS: recorded behavior only — when the given taskDefinitionArn has no container named 'Main' the call is refused with HTTP 400, error code InvalidParameterException and the message 'Task definition must have a container named Main' (entirely fixed text), whether or not that container maps a port, and no service is created. The same request naming a revision whose container IS called 'Main' is accepted and becomes the active configuration.
Emulator: the refusal does not arrive; the check never completes and the suite reports 'Check timed out after 60.0s'. Hypothesis: as cause 3 — the Main-container precondition is not checked, the create is accepted and the check's budget is consumed by the teardown waits for the service to go INACTIVE and the VPC to empty.
Why: a customer-provided task definition that Express mode cannot actually run is accepted, so the failure surfaces later (or never) instead of as the documented 400 at create time.
Fix: CreateExpressGatewayService's validation stage — resolve the given task definition and require a container named 'Main'.
Traces: ecs.express-service-task-definition-without-main-container-rejected.

Cause 5 of 5: UpdateExpressGatewayService produces no CANARY deployment for the updated task definition.
AWS: recorded behavior only — UpdateExpressGatewayService with a new taskDefinitionArn starts a deployment of that revision on the underlying service whose deploymentConfiguration.strategy is 'CANARY' (while a plain, non-Express service in the same cluster stays 'ROLLING'), and the new revision then appears in the Express service's activeConfigurations.
Emulator: the check never completes and the suite reports 'Check timed out after 60.0s'. Hypothesis: no deployment naming the updated task definition ever appears, so the 180s poll for it, and then the Express/VPC teardown waits, outlive the budget.
Why: a client cannot observe or wait on an Express service's rollout, and the strategy an Express service is documented to deploy with is not reported, so release tooling that gates on CANARY never proceeds.
Fix: the UpdateExpressGatewayService handler — it must create a deployment for the new revision on the backing service with strategy CANARY and move it into activeConfigurations.
Traces: ecs.express-update-deploys-with-canary-strategy.

## Evidence
Behavioral replay of simparity-behavioral-aws-v1 (service heading '### ecs'):
- [error] ecs.express-gateway-service-defaults-to-x86-and-publishes-its-own-url — KeyError: 'ingressPaths' at `paths = conf["ingressPaths"]`, where conf = service.activeConfigurations[0] of DescribeExpressGatewayService. The same configuration's cpuArchitecture ('X86_64'/'ARM64'), taskDefinitionArn and requiresCompatibilities all read correctly, so only ingressPaths is absent.
- [mismatch] ecs.express-service-without-scaling-metric-tracks-average-cpu-at-sixty — AssertionError: "Application Auto Scaling to hold the default service's target and policy did not happen within 30s; last read ([], [])". Expected DescribeScalableTargets -> [(minCapacity 0, maxCapacity 2)] and DescribeScalingPolicies -> [('TargetTrackingScaling', 'ECSServiceAverageCPUUtilization', 60.0)] for ResourceId 'service/<cluster>/<service>', ScalableDimension 'ecs:service:DesiredCount'; got ([], []). The assertion immediately before it (the echoed scalingTarget {'minTaskCount': 0, 'maxTaskCount': 2, 'autoScalingMetric': 'AVERAGE_CPU', 'autoScalingTargetValue': 60}) passed.
- [mismatch] ecs.express-create-task-definition-with-primary-container-rejected — 'Check timed out after 60.0s'. Expected: ClientError with Code 'InvalidParameterException' and Message 'primaryContainer, executionRoleArn, taskRoleArn, cpu, memory, and cpuArchitecture cannot be specified when taskDefinitionArn is provided.' for CreateExpressGatewayService(taskDefinitionArn=..., primaryContainer=...), and no service left in the cluster.
- [mismatch] ecs.express-service-task-definition-without-main-container-rejected — 'Check timed out after 60.0s'. Expected: HTTP 400 with ('InvalidParameterException', 'Task definition must have a container named Main') for a revision whose only container is named 'app' (with and without a named TCP port mapping), and no service left in the cluster.
- [mismatch] ecs.express-update-deploys-with-canary-strategy — 'Check timed out after 60.0s'. Expected: after UpdateExpressGatewayService(serviceArn, taskDefinitionArn=<second revision>) a deployment of that revision with deploymentConfiguration.strategy == 'CANARY' (the plain service in the same cluster reading 'ROLLING'), and the second revision present in activeConfigurations.
Smithy (ECS 2014-11-13): ExpressGatewayServiceConfiguration members include ingressPaths -> IngressPathSummaries (IngressPathSummary.accessType @required enum AccessType, endpoint @required String) and scalingTarget -> ExpressGatewayScalingTarget (autoScalingMetric enum AVERAGE_CPU|AVERAGE_MEMORY|REQUEST_COUNT_PER_TARGET, documented default CPU at target 60). CreateExpressGatewayService models InvalidParameterException (400) and ClientException (400).

## Steps to Reproduce
1. Build and boot the emulator, then replay the behavioral suite.
2. Cause 1: create an Express gateway service on two private subnets, wait for status.statusCode ACTIVE, then read service.activeConfigurations[0] from DescribeExpressGatewayService — the ingressPaths member is absent (expected one entry with accessType 'PRIVATE' and an endpoint host continuing '.ecs.<region>').
3. Cause 2: create an Express service with scalingTarget {minTaskCount: 0, maxTaskCount: 2} and no autoScalingMetric; after it is ACTIVE call application-autoscaling DescribeScalableTargets / DescribeScalingPolicies for ServiceNamespace 'ecs', ResourceId 'service/<cluster>/<service>', ScalableDimension 'ecs:service:DesiredCount' — both come back empty.
4. Cause 3: call CreateExpressGatewayService with both taskDefinitionArn and primaryContainer — expect 400 InvalidParameterException 'primaryContainer, executionRoleArn, taskRoleArn, cpu, memory, and cpuArchitecture cannot be specified when taskDefinitionArn is provided.' and no service in the cluster.
5. Cause 4: register a FARGATE/awsvpc task definition whose only container is named 'app', then call CreateExpressGatewayService with that taskDefinitionArn — expect 400 InvalidParameterException 'Task definition must have a container named Main' and no service in the cluster.
6. Cause 5: create an Express service from one revision, register a second revision of the same family, call UpdateExpressGatewayService(serviceArn, taskDefinitionArn=<second>), then poll DescribeServices for a deployment of that revision — expect deploymentConfiguration.strategy 'CANARY' and the revision in activeConfigurations.
