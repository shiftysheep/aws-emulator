Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: 2a78a6ee4b3272216e7cacb71e88ada7e802e35e

# ecs__logs__secretsmanager: tasks with a Secrets Manager json-key valueFrom never settle, so the json-key injection differential reaches no verdict

> _Note: this issue was identified against the code base at commit `2a78a6ee4b3272216e7cacb71e88ada7e802e35e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunTask

## Description
Cause 1 of 1: an ECS task definition whose container `secrets` reference a Secrets Manager secret both bare and with a json-key suffix never settles to STOPPED after RunTask, so the selector differential (json-key injects only that key, bare ARN injects the whole document, an absent json-key stops the task at start) is never graded and the check is killed at its budget. Failing check: ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key.

AWS: ECS RunTask (Smithy: input `taskDefinition` required, `networkConfiguration`, `launchType`; output `tasks` and `failures`; errors AccessDeniedException 403, ClientException/ClusterNotFoundException/ConflictException/InvalidParameterException/PlatformTaskDefinitionIncompatibilityException/PlatformUnknownException/UnsupportedFeatureException 400, ServerException 500) starts the task, and DescribeTasks (output `tasks`/`failures`) advances it to `lastStatus` STOPPED with the container's `exitCode` populated; a container whose `secrets` valueFrom names a json-key the secret does not contain fails to start and the task stops with a stopped reason instead of running. DescribeTaskDefinition round-trips the two references distinctly: the bare `<secret-arn>` and the suffixed `<secret-arn>:<json-key>::` (the suffix form is `<arn>:<json-key>:<version-stage>:<version-id>` with the last two empty) — the fixed text here is the colon-delimited suffix shape, the arn and key name come from the request. Per the referenced AWS documentation (secrets-envvar-secrets-manager), the json-key suffix injects only that key's value while the bare reference injects the whole JSON document; the per-run arn, key values and exit codes are request/state values, not part of the requirement.

Emulator: the replay never reaches any of those assertions. The check is killed at its 60s budget — reported verdict `mismatch`, detail `the check timed out: its process outlived its 60s budget and was killed`. The check waits up to 600s for each task to reach STOPPED and up to 300s for the awslogs delivery; neither the positive task (json-key PASSWORD) nor the negative task (absent json-key) ever settles, so the injected values are never observed and no exit code is ever compared.

Why: a client that runs a task and polls DescribeTasks for a terminal lastStatus never gets one, so it cannot tell whether a secret was injected at all, whether a json-key selector was honoured, or whether a bad selector correctly stopped the container. Secret-injection behaviour — the whole point of `secrets` valueFrom — is unobservable, and both the success and the documented failure mode read identically (as a task that never finishes).

Fix: the ECS task lifecycle — the RunTask handler and the task state DescribeTasks reads must advance a started task to STOPPED with container exitCode/stopped reason, and the container secret-injection path must resolve a Secrets Manager valueFrom with and without a json-key suffix (and fail the start when the named json-key is absent).

Note: open issues 20261216T161935Z-ecs-logs-secretsmanager-a-secrets-valuefrom-json-key.md, 20261217T032104Z-ecs-logs-secretsmanager-an-ecs-secret-with-a.md, 20261217T063817Z-ecs-logs-secretsmanager-the-secrets-manager-json-key.md, 20261217T140955Z-ecs-logs-secretsmanager-the-ecs-secrets-valuefrom-json.md and 20261217T155151Z-ecs-logs-secretsmanager-the-ecs-secrets-valuefrom-json-205063.md describe the same scenario reaching no verdict, but none carries this check's replay key and the suite did not mark this failure owned or already filed, so it is filed here and those issues are named rather than assumed to cover it.

Traces: ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key.

## Evidence
Expected: DescribeTaskDefinition returns the two secret references distinctly (`WHOLE` = the bare secret ARN, `JUST_KEY` = `<secret-arn>:<json-key>::`); RunTask starts both tasks; DescribeTasks reports the positive task STOPPED with container `app` exitCode 0 (json-key injected only the PASSWORD value, bare reference injected the whole JSON document) and the negative task stopped at start because the named json-key is absent from the secret.

Actual: verdict `mismatch` with detail `the check timed out: its process outlived its 60s budget and was killed`. Neither task reaches a terminal lastStatus within the check's 600s poll, no exitCode is ever read, and the whole injection differential is left ungraded.

## Steps to Reproduce
1. Replay the behavioral suite check ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key against the emulator.
2. It creates a Secrets Manager secret holding a JSON document with PASSWORD and USERNAME keys, a log group, an execution role granting secret read and log write, a cluster and awsvpc networking.
3. It registers two task definitions whose container `secrets` carry `WHOLE` = the bare secret ARN and `JUST_KEY` = `<arn>:PASSWORD::` (one task definition uses an absent json-key instead), then calls RunTask for both.
4. Poll DescribeTasks for each task to reach lastStatus STOPPED and read the container exitCode.
5. Observe neither task ever reaches STOPPED and the check is killed at its 60s budget with no verdict.
