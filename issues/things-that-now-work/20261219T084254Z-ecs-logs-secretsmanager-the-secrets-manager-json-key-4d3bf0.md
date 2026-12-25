Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: 7c08729e3dca9dde43489c6d64b6509d8ab77f7e

# ecs__logs__secretsmanager: the Secrets Manager json-key valueFrom injection differential still reaches no verdict — the tasks never settle inside the budget

> _Note: this issue was identified against the code base at commit `7c08729e3dca9dde43489c6d64b6509d8ab77f7e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunTask

## Description
Cause 1 of 1: the ECS container-secret injection differential never produces a verdict — the launched tasks never reach a terminal state, so neither the positive nor the negative half of the scenario is ever observed.
AWS:      recorded behavior only for the data-plane half (AWS documents the suffix form of a Secrets Manager `valueFrom` as <secret-arn>:<json-key>:<version-stage>:<version-id> — https://docs.aws.amazon.com/AmazonECS/latest/developerguide/secrets-envvar-secrets-manager.html). The recording registers two awsvpc/Fargate revisions whose container declares two `secrets` entries — WHOLE with the bare secret ARN and JUST_KEY with the json-key suffix form — runs both, and each task reaches lastStatus STOPPED: the good task's container exit code reports that the json-key selector injected ONLY that key's value while the bare ARN injected the whole JSON document, and the task whose selector names a key the secret lacks fails at container start. DescribeTaskDefinition round-trips both references byte-for-byte and keeps them distinct.
Emulator: the check is killed at its budget — `the check timed out: its process outlived its 60s budget and was killed` — with nothing graded. Its waits (the task-settled wait, cap 600 s, and the log-readback wait, cap 300 s) never see their condition, i.e. the launched tasks never reach STOPPED and the containers' output never appears in the log group.
Why:      a client cannot tell whether a json-key selector is honoured at all. Secret material injection is unverifiable: a task definition whose selector names an absent key is accepted with no signal, and a client that relies on a selector scoping injection to one key has no way to observe that only that key reached the container.
Fix:      the Fargate task lifecycle (RunTask -> container execution -> STOPPED with per-container exitCode and awslogs delivery) and the `secrets` valueFrom resolution path that must apply the json-key suffix and fail container start when the selector names a key the secret does not hold.
Traces:   ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key.
Related but not covering: this scenario has repeatedly been filed from earlier replays — the most recent open issues naming it are 20261218T181405Z-ecs-logs-secretsmanager-tasks-whose-container-secrets-use.md, 20261218T150504Z-ecs-logs-secretsmanager-fargate-tasks-whose-container-secrets.md and 20261218T143829Z-ecs-logs-secretsmanager-neither-task-of-the-secrets-9e3aa0.md. None of them carries this run's replay key (the replay marked this check with no ALREADY FILED and no OWNED by), so it is reported again here; a fixer closing any one of them should re-replay this check id and can close the rest with it, as all of them are the same unsettled-task cause.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator booted from this checkout: 875/1109 passed (78.9%), bootstrap_signal false. Heading `### ecs__logs__secretsmanager`: 1/3 (33%), 1 failed (1 unloadable), with no ALREADY FILED or OWNED marker on the failure.

[mismatch] ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key
  Error: the check timed out: its process outlived its 60s budget and was killed.
  Expected (recording): DescribeTaskDefinition round-trips the two secret references as {WHOLE: <secret-arn>, JUST_KEY: '<secret-arn>:PASSWORD::'}; both RunTask calls (awsvpc, assignPublicIp ENABLED) yield tasks reaching lastStatus STOPPED, the good task's container exit code signalling that JUST_KEY held only the selected key's value while WHOLE held the whole JSON document, and the task whose selector names a key absent from the secret failing at start.
  Actual (emulator): nothing graded — the 600 s task-settled wait never completes, so the per-container exit codes and the log readback are never produced. The check's budget is consumed before any assertion past the task-definition round-trip is reached.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. CreateSecret with a JSON document holding at least the keys USERNAME and PASSWORD; create a log group and an execution role permitting secretsmanager:GetSecretValue on that secret and logs writes.
3. RegisterTaskDefinition: awsvpc, requiresCompatibilities [FARGATE], one container with awslogs logging under a stream prefix and two `secrets` entries — one WHOLE with the bare secret ARN, one JUST_KEY with '<secret-arn>:PASSWORD::'. Register a second revision whose selector names a key the secret does not hold.
4. RunTask both revisions (assignPublicIp ENABLED) and poll DescribeTasks for lastStatus STOPPED. Observed: STOPPED is never reached for either task, so the container exit codes and the awslogs output are never produced and the check is killed at its budget.
5. Re-replay ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key.
