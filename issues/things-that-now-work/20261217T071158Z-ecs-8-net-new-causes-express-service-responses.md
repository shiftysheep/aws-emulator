Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs.express-gateway-service-defaults-to-x86-and-publishes-its-own-url ecs.express-service-without-scaling-metric-tracks-average-cpu-at-sixty ecs.express-service-task-definition-without-main-container-rejected ecs.express-create-task-definition-with-primary-container-rejected ecs.express-update-deploys-with-canary-strategy ecs.describe-services-primary-task-set-matches-describe-task-sets ecs.linear-service-keeps-its-load-balancer-advanced-configuration ecs.linear-service-without-load-balancer-advanced-configuration-rejected ecs.update-task-protection-extends-existing-expiration ecs.agent-endpoint-refuses-protection-over-2880-minutes-and-accepts-2880 ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task ecs.e2e-daemon-instance-join-schedules-task-consequence
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs.express-gateway-service-defaults-to-x86-and-publishes-its-own-url|run#33|KeyError|generated[kind].append(conf["taskDefinitionArn"])
Issue-Key: ecs.express-service-without-scaling-metric-tracks-average-cpu-at-sixty|run#25|KeyError|families.append(config["taskDefinitionArn"])
Issue-Key: ecs.express-service-task-definition-without-main-container-rejected|_assert_refused#26|AssertionError|assert isinstance(answer, ClientError), f"{what} was accepted: {answer!r}"
Issue-Key: ecs.express-create-task-definition-with-primary-container-rejected|run#18|AssertionError|assert (code, message) == (
Issue-Key: ecs.express-update-deploys-with-canary-strategy|_wait_for#19|Timeout|raise AssertionError(f"{what} not reached in {budget_s:.0f}s; last read {value!r}")
Issue-Key: ecs.describe-services-primary-task-set-matches-describe-task-sets|run#29|AssertionError|assert seen == want, f"the primary task set reads {seen!r}, expected {want!r}"
Issue-Key: iam|AttachRolePolicy|NoSuchEntity
Issue-Key: ecs.update-task-protection-extends-existing-expiration|run#16|Timeout|time.sleep(2)
Issue-Key: ecs.agent-endpoint-refuses-protection-over-2880-minutes-and-accepts-2880|_wait_for#24|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 1455b922fb81630a3eef9b5c72434e78f6fde40f

# ecs: 8 net-new causes — express-service responses omit taskDefinitionArn and skip validation, task sets publish a cluster-less service ARN, and the ECS load-balancer infrastructure managed policy is missing

> _Note: this issue was identified against the code base at commit `1455b922fb81630a3eef9b5c72434e78f6fde40f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateExpressGatewayService

## Description
Eight net-new root causes on the ECS express-service surface, task-set views, task protection and the IAM managed policy ECS requires for load-balancer infrastructure roles.

Cause 1 of 8: an express service's `activeConfigurations` entries omit `taskDefinitionArn`.
AWS: each active configuration of an express service reports the `taskDefinitionArn` of the revision it is serving, so a client can tell which generated revision (x86 default, per-update revision) each configuration runs.
Emulator: the key is absent from the configuration object — the checks raise `KeyError: 'taskDefinitionArn'` while reading it.
Why: a client cannot learn which task definition an express service is actually running; nothing downstream (describe, rollback, scale) can be keyed to a revision.
Fix: the express-service describe/serializer (activeConfigurations member population) and the express-service state that records the generated revision.
Traces: ecs.express-gateway-service-defaults-to-x86-and-publishes-its-own-url, ecs.express-service-without-scaling-metric-tracks-average-cpu-at-sixty.

Cause 2 of 8: an express service is created from a task definition that has no main container.
AWS: an express service requires a container that publishes the service port; a revision whose only container declares no port mapping is refused with a 400 naming the missing main container, and no service is created.
Emulator: HTTP 200 with an ACTIVE express service whose activeConfigurations name the revision.
Why: a client gets an express service with nothing to route to, and learns only when traffic fails.
Fix: express CreateService validation of the referenced task definition.
Traces: ecs.express-service-task-definition-without-main-container-rejected.

Cause 3 of 8: the express refusal for `taskDefinitionArn` together with `primaryContainer` carries the wrong message.
AWS: `InvalidParameterException` with "primaryContainer, executionRoleArn, taskRoleArn, cpu, memory, and cpuArchitecture cannot be specified when taskDefinitionArn is provided." (fixed text).
Emulator: `InvalidParameterException` with "taskDefinitionArn can not be specified with primaryContainer" — an emulator-authored sentence naming only one of the mutually exclusive members.
Why: the message does not tell the client which other members are excluded, and does not match what AWS emits.
Fix: the express create handler's mutual-exclusion message.
Traces: ecs.express-create-task-definition-with-primary-container-rejected.

Cause 4 of 8: an express update with the canary strategy never completes.
AWS: UpdateExpressService with a canary deployment strategy drives the deployment to a terminal status.
Emulator: the check is killed at its 60 s budget with nothing graded.
Why: express deployments are unobservable; a client polling for completion hangs.
Fix: the express-service deployment state machine.
Traces: ecs.express-update-deploys-with-canary-strategy.

Cause 5 of 8: a task set's `serviceArn` omits the cluster segment.
AWS: the service ARN is `arn:aws:ecs:<region>:<account>:service/<cluster-name>/<service-name>`, and DescribeTaskSets / DescribeServices report that same long form so a client can resolve the owning cluster from the ARN.
Emulator: the task set reports `arn:aws:ecs:us-west-2:<account>:service/<service-name>` — the old short form with the cluster segment missing — while the cluster ARN alongside it is correct.
Why: a client that parses the cluster out of the service ARN (or compares ARNs between DescribeServices and DescribeTaskSets) gets a mismatch and cannot address the service.
Fix: the service-ARN construction used by the task-set serializer/state.
Traces: ecs.describe-services-primary-task-set-matches-describe-task-sets.

Cause 6 of 8: the AWS-managed policy `AmazonECSInfrastructureRolePolicyForLoadBalancers` does not exist, so the ECS infrastructure role for load balancers cannot be built.
AWS: `arn:aws:iam::aws:policy/AmazonECSInfrastructureRolePolicyForLoadBalancers` is an attachable AWS-managed policy; AttachRolePolicy with it succeeds.
Emulator: `NoSuchEntity: Policy arn:aws:iam::aws:policy/AmazonECSInfrastructureRolePolicyForLoadBalancers does not exist or is not attachable.` — the checks abort before touching ECS.
Why: every ECS feature that requires the load-balancer infrastructure role (linear/blue-green advanced load-balancer configuration) cannot be set up at all.
Fix: the AWS-managed policy catalogue the IAM surface serves (AttachRolePolicy's policy lookup).
Traces: ecs.linear-service-keeps-its-load-balancer-advanced-configuration, ecs.linear-service-without-load-balancer-advanced-configuration-rejected.

Cause 7 of 8: task protection never reaches a verdict.
AWS: UpdateTaskProtection extends the expiration of an already-protected task, and the agent endpoint refuses `expiresInMinutes` over 2880 while accepting exactly 2880.
Emulator: both checks are killed at their 60 s budget with nothing graded — the protected task and/or the agent endpoint never answer.
Why: scale-in protection cannot be exercised; a client cannot tell whether its task is protected.
Fix: the UpdateTaskProtection handler / the task-protection state and the agent endpoint that serves it.
Traces: ecs.update-task-protection-extends-existing-expiration, ecs.agent-endpoint-refuses-protection-over-2880-minutes-and-accepts-2880.

Cause 8 of 8: a CloudFormation-deployed capacity provider is never usable for RunTask.
AWS: a capacity provider created by a stack is associated with its cluster and a RunTask capacityProviderStrategy naming it places a task.
Emulator: the check outlives its 60 s budget and is killed — the provider never becomes usable.
Why: stack-provisioned capacity cannot run anything, so a whole class of deployments cannot be validated.
Fix: capacity-provider association/state as read by RunTask's capacityProviderStrategy resolution.
Traces: ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task.

## Evidence
1: `KeyError: 'taskDefinitionArn'` at `generated[kind].append(conf["taskDefinitionArn"])` while reading the express service's activeConfigurations.
2: expected a 400; actual HTTP 200 with `{'service': {... 'activeConfigurations': [{'taskDefinitionArn': ..., 'healthCheckPath': '/ping', ...}], 'status': {'statusCode': 'ACTIVE'}}}`.
3: expected ('InvalidParameterException', 'primaryContainer, executionRoleArn, taskRoleArn, cpu, memory, and cpuArchitecture cannot be specified when taskDefinitionArn is provided.'); actual ('InvalidParameterException', 'taskDefinitionArn can not be specified with primaryContainer').
4/7/8: "Error: Check timed out after 60.0s" / "the check timed out: its process outlived its 60s budget and was killed".
5: expected serviceArn 'arn:aws:ecs:us-west-2:000000000000:service/<cluster>/<service>'; actual 'arn:aws:ecs:us-west-2:000000000000:service/<service>'.
6: `botocore.errorfactory.NoSuchEntityException: An error occurred (NoSuchEntity) when calling the AttachRolePolicy operation: Policy arn:aws:iam::aws:policy/AmazonECSInfrastructureRolePolicyForLoadBalancers does not exist or is not attachable.`

## Steps to Reproduce
1. Create an express gateway service and read its activeConfigurations (cause 1); create one from a revision whose only container has no portMappings (cause 2); send taskDefinitionArn together with primaryContainer (cause 3); update it with a canary strategy (cause 4).
2. CreateService with EXTERNAL/task sets, then compare DescribeServices' primary taskSet serviceArn with DescribeTaskSets (cause 5).
3. AttachRolePolicy arn:aws:iam::aws:policy/AmazonECSInfrastructureRolePolicyForLoadBalancers to a role (cause 6).
4. UpdateTaskProtection twice on one task to extend the expiration, and drive the agent endpoint with expiresInMinutes 2880/2881 (cause 7).
5. Deploy a capacity provider through CloudFormation and RunTask with a capacityProviderStrategy naming it (cause 8).
