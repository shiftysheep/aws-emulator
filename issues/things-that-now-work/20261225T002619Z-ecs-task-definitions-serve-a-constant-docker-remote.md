Issue-Source: trace-sweep-divergence
Issue-Trace: ecs-container-health-check-upper-bounds
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ecs-container-health-check-upper-bounds ecs-container-secret-base64-payload-round-trip ecs-fargate-linux-parameters-unsupported-fields ecs-ecracc-fargate-ecr-image-execution-role-vs-task-role ecs-ecracc-zero-desired-service-launch-type-for-an-ecr-image-without-execution-role ecs-fargate-awsvpc-task-definition-rendered-defaults ecs-fargate-task-definition-rejects-awslogs-without-stream-prefix ecs-fargate-task-definition-round-trips-awslogs-and-omits-entry-point ecs-register-task-definition-healthy-dependency-without-health-check-rejected
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs|RegisterTaskDefinition|2xx->2xx|$.taskDefinition.requiresAttributes[*]
Issue-Key: ecs|DescribeTaskDefinition|2xx->2xx|$.taskDefinition.requiresAttributes[*]
Issue-Key: ecs|RegisterTaskDefinition|2xx->2xx|$.taskDefinition.requiresAttributes[name="com.amazonaws.ecs.capability.docker-remote-api.1.21"]
Issue-Key: ecs|DescribeTaskDefinition|2xx->2xx|$.taskDefinition.requiresAttributes[name="com.amazonaws.ecs.capability.docker-remote-api.1.21"]
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 0a3d6a0dbc3c07e3a8806477f57d508d4b222b2b

# ECS task definitions serve a constant docker-remote-api.1.21 requiresAttributes entry instead of the derived capability set

> _Note: this issue was identified against the code base at commit `0a3d6a0dbc3c07e3a8806477f57d508d4b222b2b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RegisterTaskDefinition

## Description
NINE net-new causes, one root cause: the emulator writes a single hardcoded capability attribute, {"name": "com.amazonaws.ecs.capability.docker-remote-api.1.21"}, into every registered task definition's requiresAttributes, instead of DERIVING the attribute set (and its ORDER) from the submitted containerDefinitions/networkMode/compatibilities. Every status is 200 on both sides; the divergence is body-only, so no error code or message is in play. Nine distinct replay clusters fail on it, across RegisterTaskDefinition and the DescribeTaskDefinition read-back of the same stored revision; all nine must be closed.

Shared AWS basis (cited once, applies to every cause below): Smithy (com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113): TaskDefinition.requiresAttributes -> RequiresAttributes, a list of Attribute whose member `name` is required and documented as 'The container instance attributes required by your task ... These attributes are used when determining task placement for tasks hosted on Amazon EC2 instances', with the note 'This parameter isn't supported for tasks run on Fargate.' The model does NOT enumerate the derived names, so the concrete set and ordering are recorded behavior only: the recordings show AWS computing, per revision, the capability attributes the submitted fields actually imply -- the MINIMUM Docker Remote API version required by the fields used (prefix 'com.amazonaws.ecs.capability.docker-remote-api.' is fixed text, the trailing version is derived from the request, e.g. '1.18' for a plain definition and a higher one such as '1.29' once fields needing a newer agent API are present), plus feature attributes such as 'ecs.capability.task-eni' for awsvpc, emitted in a stable order. Version strings in the recordings are instances of that template, never literal requirements.

Shared Why: requiresAttributes is the contract a scheduler or client reads to decide which container instances can run a revision, and the contract CDK/CloudFormation drift detection and golden-response assertions diff. A constant entry makes every revision look like it needs exactly agent API 1.21 -- too high for definitions AWS derives 1.18 for (instances with an older agent are wrongly excluded), too low for definitions AWS derives 1.29 for (instances that cannot run the task are wrongly treated as candidates), present where AWS emits none at all, and it displaces the feature attribute AWS puts at that list position.

Shared Fix: the requiresAttributes derivation in the ecs crate's RegisterTaskDefinition handler -- the mapping from containerDefinitions fields / networkMode / requiresCompatibilities to capability attribute names and their order -- and the task-definition state it writes, which DescribeTaskDefinition replays unchanged.

Cause 1 of 9: RegisterTaskDefinition on a definition with container health checks -- AWS derives 'com.amazonaws.ecs.capability.docker-remote-api.1.29' at requiresAttributes[1]; the emulator serves '...docker-remote-api.1.21' there. Emulator detail verbatim: '$.taskDefinition.requiresAttributes[1]: extra (expected {\'name\': \'com.amazonaws.ecs.capability.docker-remote-api.1.29\'}, got {\'name\': \'com.amazonaws.ecs.capability.docker-remote-api.1.21\'})'. Traces: ecs-container-health-check-upper-bounds#task#1 (cluster also covers ecs-container-secret-base64-payload-round-trip#task#3, ecs-fargate-linux-parameters-unsupported-fields#task#1, ecs-fargate-linux-parameters-unsupported-fields#task#7).

Cause 2 of 9: DescribeTaskDefinition replays the same wrong entry for the stored revision, confirming the gap is in derivation/state and not only in the register-time serializer. Same detail, on $.taskDefinition.requiresAttributes[1]. Traces: ecs-container-health-check-upper-bounds#task#6 (cluster also covers ecs-container-secret-base64-payload-round-trip#task#4, ecs-fargate-linux-parameters-unsupported-fields#task#8).

Cause 3 of 9: RegisterTaskDefinition for a Fargate/ECR-image definition -- AWS emits NO docker-remote-api attribute (the member is not supported for Fargate tasks), the emulator adds one. Detail verbatim: '$.taskDefinition.requiresAttributes[name="com.amazonaws.ecs.capability.docker-remote-api.1.21"]: extra (expected None, got {\'name\': \'com.amazonaws.ecs.capability.docker-remote-api.1.21\'})'. Traces: ecs-ecracc-fargate-ecr-image-execution-role-vs-task-role#task#6.

Cause 4 of 9: DescribeTaskDefinition read-back of that Fargate revision carries the same extra entry. Traces: ecs-ecracc-fargate-ecr-image-execution-role-vs-task-role#task#7 (cluster also covers ecs-ecracc-zero-desired-service-launch-type-for-an-ecr-image-without-execution-role#task#8).

Cause 5 of 9: RegisterTaskDefinition for an awsvpc Fargate definition with rendered defaults -- AWS derives 'com.amazonaws.ecs.capability.docker-remote-api.1.18' as the FIRST attribute; the emulator serves the 1.21 constant there. Detail verbatim: '$.taskDefinition.requiresAttributes[0]: extra (expected {\'name\': \'com.amazonaws.ecs.capability.docker-remote-api.1.18\'}, got {\'name\': \'com.amazonaws.ecs.capability.docker-remote-api.1.21\'})'. Traces: ecs-fargate-awsvpc-task-definition-rendered-defaults#task#2.

Cause 6 of 9: DescribeTaskDefinition read-back of that revision, same first-element divergence. Traces: ecs-fargate-awsvpc-task-definition-rendered-defaults#task#3.

Cause 7 of 9: RegisterTaskDefinition for an awsvpc definition with awslogs -- AWS places the feature attribute 'ecs.capability.task-eni' at requiresAttributes[4]; the emulator puts its docker-remote-api constant at that position instead, so the awsvpc ENI capability never appears. Detail verbatim: '$.taskDefinition.requiresAttributes[4]: extra (expected {\'name\': \'ecs.capability.task-eni\'}, got {\'name\': \'com.amazonaws.ecs.capability.docker-remote-api.1.21\'})'. Traces: ecs-fargate-task-definition-rejects-awslogs-without-stream-prefix#task#3.

Cause 8 of 9: DescribeTaskDefinition shows the same missing 'ecs.capability.task-eni' at index 4 for a stored awslogs/awsvpc revision. Traces: ecs-fargate-task-definition-round-trips-awslogs-and-omits-entry-point#task#4.

Cause 9 of 9: RegisterTaskDefinition for a definition using container dependency (dependsOn HEALTHY) -- AWS derives 'com.amazonaws.ecs.capability.docker-remote-api.1.18' at requiresAttributes[2]; the emulator serves the 1.21 constant. Detail verbatim: '$.taskDefinition.requiresAttributes[2]: extra (expected {\'name\': \'com.amazonaws.ecs.capability.docker-remote-api.1.18\'}, got {\'name\': \'com.amazonaws.ecs.capability.docker-remote-api.1.21\'})'. Traces: ecs-register-task-definition-healthy-dependency-without-health-check-rejected#task#3.

NOTE on the nearest open issue: 20261221T070049Z-ecs-registertaskdefinition-omits-the-derived-docker-remote-api.md reports the OMISSION direction (requiresAttributes absent entirely) on fixture pipes-ecs-target-placement-expression-length-bound#setup#5. Replay reports owned_by EMPTY for all nine clusters here, so that issue carries none of their replay keys and closing it will not exercise any of these fixture steps; the emulator now emits a constant entry rather than nothing, which is the over/mis-emission direction filed here.

## Evidence
Replay of trace set simparity-wire-aws-v1 (score 97.2%, 60 mismatched steps). Nine ecs clusters, all status 200 expected and 200 actual, all on $.taskDefinition.requiresAttributes, none marked stub_path and all with owned_by EMPTY:

1. ecs-container-health-check-upper-bounds#task#1 RegisterTaskDefinition -- '$.taskDefinition.requiresAttributes[1]: extra (expected {'name': 'com.amazonaws.ecs.capability.docker-remote-api.1.29'}, got {'name': 'com.amazonaws.ecs.capability.docker-remote-api.1.21'})'; affected_count 4.
2. ecs-container-health-check-upper-bounds#task#6 DescribeTaskDefinition -- same detail; affected_count 3.
3. ecs-ecracc-fargate-ecr-image-execution-role-vs-task-role#task#6 RegisterTaskDefinition -- '$.taskDefinition.requiresAttributes[name="com.amazonaws.ecs.capability.docker-remote-api.1.21"]: extra (expected None, got {'name': 'com.amazonaws.ecs.capability.docker-remote-api.1.21'})'; affected_count 1.
4. ecs-ecracc-fargate-ecr-image-execution-role-vs-task-role#task#7 DescribeTaskDefinition -- same detail; affected_count 2.
5. ecs-fargate-awsvpc-task-definition-rendered-defaults#task#2 RegisterTaskDefinition -- '$.taskDefinition.requiresAttributes[0]: extra (expected {'name': 'com.amazonaws.ecs.capability.docker-remote-api.1.18'}, got {'name': 'com.amazonaws.ecs.capability.docker-remote-api.1.21'})'.
6. ecs-fargate-awsvpc-task-definition-rendered-defaults#task#3 DescribeTaskDefinition -- same detail.
7. ecs-fargate-task-definition-rejects-awslogs-without-stream-prefix#task#3 RegisterTaskDefinition -- '$.taskDefinition.requiresAttributes[4]: extra (expected {'name': 'ecs.capability.task-eni'}, got {'name': 'com.amazonaws.ecs.capability.docker-remote-api.1.21'})'.
8. ecs-fargate-task-definition-round-trips-awslogs-and-omits-entry-point#task#4 DescribeTaskDefinition -- same detail at index 4.
9. ecs-register-task-definition-healthy-dependency-without-health-check-rejected#task#3 RegisterTaskDefinition -- '$.taskDefinition.requiresAttributes[2]: extra (expected {'name': 'com.amazonaws.ecs.capability.docker-remote-api.1.18'}, got {'name': 'com.amazonaws.ecs.capability.docker-remote-api.1.21'})'.

Expected (AWS): requiresAttributes derived per revision from the submitted fields -- the minimum required Docker Remote API version (prefix fixed, version derived), the feature attributes the definition implies (e.g. ecs.capability.task-eni for awsvpc), in a stable order, and NO docker-remote-api attribute for a task definition AWS records without one.
Actual (emulator): one constant attribute 'com.amazonaws.ecs.capability.docker-remote-api.1.21' regardless of the request, occupying whatever list position AWS fills with the correct derived or feature attribute.
Fixed vs variable: 'com.amazonaws.ecs.capability.docker-remote-api.' and 'ecs.capability.task-eni' are fixed text; the trailing API version is a function of the submitted containerDefinitions, so the recorded 1.18/1.21/1.29 values are instances of the rule, not the requirement itself.

## Steps to Reproduce
1. git_clone the repo and boot the emulator built from that checkout.
2. replay_wire_corpus() for trace set simparity-wire-aws-v1.
3. Open fixture ecs-container-health-check-upper-bounds, step task#1 (RegisterTaskDefinition with container health checks) and read taskDefinition.requiresAttributes in the 200 response: AWS's second entry is the derived docker-remote-api version implied by the health-check fields; the emulator serves its constant 1.21 entry.
4. Call DescribeTaskDefinition on the returned revision (same fixture, step task#6) and confirm the stored revision replays the same wrong list -- the derivation/state is wrong, not just the register-time response.
5. Repeat for the other eight clusters listed in Issue-Trace-Ids: the awsvpc rendered-defaults revisions (expected first entry docker-remote-api.1.18), the awslogs/awsvpc revisions (expected ecs.capability.task-eni at index 4), the dependsOn-HEALTHY revision (expected docker-remote-api.1.18 at index 2) and the Fargate ECR-image revisions (expected no docker-remote-api entry at all).
6. After fixing, re-replay all nine fixture#step bindings; closing only the representative leaves eight clusters unexercised.
