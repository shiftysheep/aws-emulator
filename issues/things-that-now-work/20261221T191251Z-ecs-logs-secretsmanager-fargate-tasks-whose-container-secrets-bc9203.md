Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key
Issue-Finder-Service: com.amazonaws.secretsmanager#secretsmanager
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: e52417933115e9659641bf93714c255710e22523

# ecs__logs__secretsmanager: Fargate tasks whose container secrets use a Secrets Manager json-key valueFrom never settle, so the selector-injection differential reaches no verdict

> _Note: this issue was identified against the code base at commit `e52417933115e9659641bf93714c255710e22523`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunTask

## Description
Cause 1 of 1: a task whose container definition carries a `secrets` entry with a Secrets Manager json-key valueFrom never reaches a terminal state — neither the positive task (json key present in the secret) nor the negative task (json key absent) — so none of the injection observables is ever produced and the check is killed with no assertion graded.

AWS: ECS supports the suffixed secret reference form <secret-arn>:<json-key>:<version-stage>:<version-id> (the last two components may be left empty). For the suffixed reference AWS injects ONLY that json key's value into the named environment variable; for the bare ARN it injects the whole SecretString document. Both valueFrom strings round-trip byte-for-byte through DescribeTaskDefinition (Smithy: ecs ContainerDefinition.secrets -> Secret{name, valueFrom}; Task.lastStatus/stopCode/stoppedReason and Container.exitCode are the modelled read-backs). A `secrets` entry naming a json key the secret does not contain fails the task BEFORE the container runs: DescribeTasks reports stopCode 'TaskFailedToStart', the container carries no exitCode, and stoppedReason names the secret or the missing key (AWS documents this in 'Specifying sensitive data using Secrets Manager' / secrets-envvar-secrets-manager). Recorded behaviour otherwise: the positive task runs its container to completion (exitCode 0) and its stdout reaches the configured awslogs group under the declared stream prefix.

Emulator: the check is killed — 'the check timed out: its process outlived its 60s budget and was killed' — before any assertion is reached. Neither RunTask-ed task settles: the positive task never produces a terminal lastStatus/exitCode and never emits its marker line to the awslogs destination, and the negative task never reaches stopCode 'TaskFailedToStart' with a stoppedReason naming the key, so every bounded wait in the scenario (DescribeTasks until STOPPED, GetLogEvents until the marker line) is unsatisfiable. Hypothesis: the task data plane never executes the container and never classifies a secret-resolution failure as a start failure.

Why: a client cannot observe the central guarantee of Secrets Manager injection — that a json-key selector narrows the injected value and that a bad selector fails the task loudly instead of injecting an empty string. The happy path (an application reading one key out of a credentials document) and the guard rail (a typo in the key stopping the deployment) are both unavailable, and because the task hangs rather than fails, a deployment pipeline waits indefinitely instead of rolling back.

Fix: the ECS task data plane / RunTask state machine — drive tasks to a terminal state, resolve and inject `secrets` (suffixed reference selecting one json key, bare ARN injecting the whole document), deliver container stdout to the awslogs destination, and add the secret-resolution failure path that stops the task before the container runs with stopCode 'TaskFailedToStart' and a stoppedReason naming the secret/key.

Many OPEN issues describe this same scenario but none carries this check's replay key, so none covers it (the suite marked the check neither ALREADY FILED nor OWNED) — most recently 20261221T131953Z-ecs-logs-secretsmanager-fargate-tasks-whose-container-secrets--r2.md, and earlier 20261220T222511Z, 20261220T213442Z, 20261220T202924Z, 20261220T101317Z, 20261220T084925Z, 20261219T120003Z, 20261219T084254Z, 20261218T181405Z, 20261218T040451Z, 20261217T155151Z, 20261217T140955Z and 20261217T063817Z (all '…ecs-logs-secretsmanager…' files).

Traces: ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key.

## Evidence
Suite report, '### ecs__logs__secretsmanager' 1/3 (33%), 1 failed; the check is marked neither ALREADY FILED nor OWNED:

[mismatch] ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key
  Error: the check timed out: its process outlived its 60s budget and was killed

Expected (AWS):
- DescribeTaskDefinition returns the two secret references unchanged: {'WHOLE': '<secret-arn>', 'JUST_KEY': '<secret-arn>:<json-key>::'}.
- the positive task reaches lastStatus 'STOPPED' with containers[app].exitCode 0, and its awslogs stream ('<streamPrefix>/<container>/<task-id>') holds the probe's marker line whose just_key_len equals the length of the selected key's value and whose whole_len is strictly greater.
- the negative task (json key absent from the secret) reaches lastStatus 'STOPPED' with stopCode 'TaskFailedToStart', NO exitCode on the container, and a stoppedReason naming the missing key or the secret.

Actual (emulator): none of these reads ever returns the expected state; the check process is killed at its budget with neither task settled. The 60 s figure is the harness budget and the secret name/password/lengths are per-run values — the requirements asserted here are the json-key selector semantics, the byte-for-byte valueFrom round-trip, and the 'TaskFailedToStart' classification with a stoppedReason naming the secret/key.

## Steps to Reproduce
1. git_clone the checkout and boot the emulator.
2. secretsmanager CreateSecret with SecretString = compact JSON {"USERNAME":"…","PASSWORD":"<pw>"}; logs CreateLogGroup; create an ECS task execution role allowed secretsmanager:GetSecretValue on that secret and logs:CreateLogStream/PutLogEvents.
3. ecs RegisterTaskDefinition twice (requiresCompatibilities FARGATE, networkMode awsvpc, awslogs logConfiguration with a stream prefix), each with secrets [{name:'WHOLE', valueFrom:'<arn>'}, {name:'JUST_KEY', valueFrom:'<arn>:PASSWORD::'}] for the positive and ':NO_SUCH_KEY_IN_THIS_SECRET::' for the negative.
4. DescribeTaskDefinition on both and confirm each valueFrom round-trips byte-for-byte.
5. ecs CreateCluster and RunTask each definition with a public awsvpcConfiguration; poll DescribeTasks until each task reaches lastStatus 'STOPPED'.
6. Read the positive task's container exitCode and its log stream's marker line; read the negative task's stopCode, stoppedReason and container exitCode.
7. Re-replay check ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key.
