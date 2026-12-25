Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: 129d6a06bf6e85c35ddd8abd673a368617c1a816

# ecs__logs__secretsmanager: the Secrets Manager json-key valueFrom injection differential still reaches no verdict — neither Fargate task settles and the check is killed at its 60 s budget

> _Note: this issue was identified against the code base at commit `129d6a06bf6e85c35ddd8abd673a368617c1a816`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunTask

## Description
Cause 1 of 1: two Fargate tasks whose container `secrets` reference a Secrets Manager secret both bare and with a json-key suffix never settle, so neither half of the json-key selector contract (the positive injection differential and the negative missing-key refusal) is ever observable; the scenario is killed at the runner's 60 s wall clock with no assertion reached.
  AWS: recorded behavior only for the end-to-end injection; the reference shape is modelled. Smithy: ecs Secret{name (required), valueFrom (required)} — valueFrom's own documentation names the full ARN of a Secrets Manager secret or an SSM parameter, and the developer guide (secrets-envvar-secrets-manager) defines the suffix form `<secret-arn>:<json-key>:<version-stage>:<version-id>` with the trailing two segments left empty. Recorded AWS behavior: (a) DescribeTaskDefinition round-trips both references byte-for-byte and distinctly — the bare ARN and `<arn>:<json-key>::`; (b) the task with a json-key the secret contains starts and the container sees ONLY that key's value in the selected variable while the bare reference receives the whole JSON document, so the task reaches STOPPED with the probe's exit code 0 and its awslogs stream carries the marker line, with the selected value's length equal to the key's value length and strictly shorter than the whole document; (c) the task naming a json-key the secret does not contain is stopped before its container runs — `stopCode` is `TaskFailedToStart`, the container has no `exitCode`, and `stoppedReason` names the secret or the missing key so an operator can act on it.
  Emulator: nothing in that sequence completes — the replay reports `the check timed out: its process outlived its 60s budget and was killed`. Each internal wait (180 s RunTask retry while the execution role propagates, 600 s for each task to reach STOPPED, 300 s for the marker line to reach CloudWatch Logs) raises its own AssertionError quoting its last read when exceeded, so a kill shows the emulator was still blocked: neither task reached STOPPED and no awslogs event was ever produced.
  Why: a client using the standard json-key selector to inject a single field of a JSON secret can observe nothing at all — it cannot confirm the selector was applied rather than the whole document injected, and it never gets the TaskFailedToStart refusal that tells it a referenced json-key is absent from the secret, so a misconfigured secret reference fails silently instead of stopping the task.
  Fix: the ECS task lifecycle / container runtime that resolves container `secrets` (the RunTask + task state path that must fetch the Secrets Manager value, apply the valueFrom json-key suffix to the selected variable only, leave the bare reference as the whole document, drive the task to STOPPED and emit the container's stdout to the configured awslogs group), plus the start-time refusal that must set stopCode TaskFailedToStart with a stoppedReason naming the secret or the missing key when the json-key is absent.
  Traces: ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key.

Related open issues describing the same check that the suite did not mark as owning its replay key in this run: 20261218T181405Z-ecs-logs-secretsmanager-tasks-whose-container-secrets-use.md, 20261219T084254Z-ecs-logs-secretsmanager-the-secrets-manager-json-key-4d3bf0.md, 20261219T103423Z-ecs-logs-secretsmanager-tasks-whose-container-secrets-use-3c7f9f.md, 20261219T120003Z-ecs-logs-secretsmanager-tasks-whose-container-secrets-use-d658df.md. The fixed issues 20261217T032104Z-ecs-logs-secretsmanager-an-ecs-secret-with-a.md and 20261218T071440Z-ecs-logs-secretsmanager-ecs-tasks-with-a-secrets.md claimed this scenario; it still reaches no verdict.

## Evidence
Check ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key.
Expected (AWS): DescribeTaskDefinition returns secrets {WHOLE: <secret-arn>, JUST_KEY: <secret-arn>:PASSWORD::} byte-for-byte; the positive Fargate task reaches STOPPED with container exitCode 0 (its probe exits 3 if the selector was ignored, 4 if nothing was injected, 5 if the bare reference was not the whole JSON document, 8 if the wrong key was selected); the awslogs stream <prefix>/app/<task-id> carries the marker line whose just_key_len equals the PASSWORD value length and whose whole_len is strictly greater; the negative task (json-key absent from the secret) reaches STOPPED with stopCode `TaskFailedToStart`, no container exitCode, and a stoppedReason naming the missing key or the secret.
Actual (emulator): `the check timed out: its process outlived its 60s budget and was killed`. All internal polls raise their own quoted AssertionError on timeout, so the kill shows neither task reached STOPPED and no log event was produced — no exit code, no marker line, no stopCode and no stoppedReason was ever observable.

## Steps to Reproduce
1. secretsmanager CreateSecret with a compact two-key JSON SecretString ({"USERNAME":"...","PASSWORD":"<value>"}).
2. logs CreateLogGroup; iam CreateRole for ecs-tasks.amazonaws.com with AmazonECSTaskExecutionRolePolicy plus an inline grant of secretsmanager:GetSecretValue on that secret and logs:CreateLogStream/PutLogEvents.
3. ecs RegisterTaskDefinition twice (networkMode awsvpc, requiresCompatibilities FARGATE, cpu 256, memory 512, awslogs logConfiguration) with container secrets [{name: WHOLE, valueFrom: <arn>}, {name: JUST_KEY, valueFrom: <arn>:PASSWORD::}] and, for the negative revision, a json-key the secret does not contain.
4. DescribeTaskDefinition and confirm both references round-trip distinctly.
5. ecs CreateCluster and RunTask (launchType FARGATE, awsvpcConfiguration with a public subnet, assignPublicIp ENABLED) for each revision.
6. Poll DescribeTasks for lastStatus STOPPED on both tasks; read the container's exitCode and the awslogs marker line; read stopCode/stoppedReason on the negative task.
7. Observe that neither task settles and the check is killed at the runner's 60 s budget.
8. Replay: ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key.
