Issue-Source: trace-sweep-divergence
Issue-Trace: pipes-ecs-target-placement-expression-length-bound
Issue-Step: setup#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: pipes-ecs-target-placement-expression-length-bound
Issue-Shape-Id: com.amazonaws.pipes#Pipes
Issue-Key: ecs|RegisterTaskDefinition|2xx->2xx|$.taskDefinition.requiresAttributes[*]
Issue-Finder-Service: com.amazonaws.pipes#Pipes
Issue-Trace-Services: com.amazonaws.pipes#Pipes
Issue-Commit: e93b2fbe652c22db6c6861b1d10559dcccb68c97

# ecs: RegisterTaskDefinition omits the derived requiresAttributes list

> _Note: this issue was identified against the code base at commit `e93b2fbe652c22db6c6861b1d10559dcccb68c97`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RegisterTaskDefinition

## Description
Cause 1 of 1: the TaskDefinition returned by RegisterTaskDefinition carries no requiresAttributes member, so the container-instance attributes ECS derives from the submitted container definitions are absent.
AWS: Smithy com.amazonaws.ecs#RegisterTaskDefinition returns RegisterTaskDefinitionResponse.taskDefinition (shape TaskDefinition), whose requiresAttributes member is documented as "The container instance attributes required by your task... These attributes are used when determining task placement for tasks hosted on Amazon EC2 instances." The member is not supplied by the request: ECS DERIVES it at registration time from the features the container definitions use and returns it on the registration response (and on every later DescribeTaskDefinition). Every registration whose container definitions imply a minimum Docker remote API level therefore comes back with at least the corresponding `com.amazonaws.ecs.capability.docker-remote-api.<version>` attribute — the recorded response's first entry is {"name": "com.amazonaws.ecs.capability.docker-remote-api.1.21"}; the attribute NAMES are fixed strings from ECS's capability vocabulary and which ones appear is a function of the request's container definitions, not of the account or the run.
Emulator: returns HTTP 200 with an otherwise well-formed taskDefinition in which $.taskDefinition.requiresAttributes[0] is missing — the list is absent/empty, so no derived capability attributes are reported at all.
Why: a client that reads requiresAttributes to decide whether a cluster's container instances can host the task — the documented task-placement use — sees a task definition with no requirements and concludes any instance qualifies. Tooling that round-trips a registered definition also loses the member, and placement-constraint logic keyed on the docker-remote-api capability has nothing to match.
Fix: the RegisterTaskDefinition handler's response construction (and the stored task-definition revision it reads back) — requiresAttributes must be computed from the submitted containerDefinitions and persisted with the revision rather than left unset.
Traces: pipes-ecs-target-placement-expression-length-bound#setup#5.

## Evidence
RegisterTaskDefinition (fixture pipes-ecs-target-placement-expression-length-bound, step setup#5): status 200 matched, but $.taskDefinition.requiresAttributes[0] was missing — expected {'name': 'com.amazonaws.ecs.capability.docker-remote-api.1.21'}, got None. Cluster divergence_key service=ecs|RegisterTaskDefinition|status=200->200|keys=$.taskDefinition.requiresAttributes[0], affected_count 1.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Call RegisterTaskDefinition with a family and container definitions that imply a Docker remote API level (the fixture's setup payload).
3. Inspect taskDefinition.requiresAttributes on the 200 response: expect the derived com.amazonaws.ecs.capability.docker-remote-api.<version> attribute, observe the member absent.
4. Re-replay fixture pipes-ecs-target-placement-expression-length-bound step setup#5.
