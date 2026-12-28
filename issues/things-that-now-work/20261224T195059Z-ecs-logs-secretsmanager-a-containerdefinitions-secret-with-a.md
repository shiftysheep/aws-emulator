Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key
Issue-Finder-Service: com.amazonaws.secretsmanager#secretsmanager
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: a4e97a6f9e2e357936e98724d615d362bd29cf91

# ecs__logs__secretsmanager: a containerDefinitions secret with a Secrets Manager json-key selector produces no observable injection — the task never settles and its awslogs output never arrives

> _Note: this issue was identified against the code base at commit `a4e97a6f9e2e357936e98724d615d362bd29cf91`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunTask

## Description
Cause 1 of 1: a container secret whose `valueFrom` carries a Secrets Manager JSON-key selector (`<secret-arn>:<json-key>::`) never produces an observable per-key injection, and a selector naming a key the secret does not contain never produces a task start failure. The replayed check is killed at its 60 s process budget with nothing graded, so none of the four outcomes the check distinguishes (correct key injected, selector ignored, empty value, whole document) is ever decided.

AWS: ECS resolves a `containerDefinitions[].secrets[].valueFrom` that carries a JSON-key suffix by fetching the secret, parsing its SecretString as JSON and injecting ONLY the named key's value into that environment variable, while a bare ARN in the same task definition injects the whole document; a suffix naming a key the secret does not contain stops the task before the container runs, with DescribeTasks reporting stopCode `TaskFailedToStart`, no container exitCode, and a stoppedReason that names the secret or the missing key. (Smithy: ECS `Secret.name`/`Secret.valueFrom` are both required Strings and the model constrains only the ARN form — the json-key suffix semantics and the TaskFailedToStart outcome are recorded behavior only, documented at AmazonECS/latest/developerguide/secrets-envvar-secrets-manager.html.) The suffix form itself must round-trip byte-for-byte through DescribeTaskDefinition as `<arn>:<key>::`.

Emulator: the replay reports `Error: the check timed out: its process outlived its 60s budget and was killed`. Nothing in the task lifecycle or the log pipeline resolves inside the budget: the two RunTask tasks (the positive json-key task and the negative missing-key task) are never observed reaching a terminal state through DescribeTasks, and no awslogs stream line from the container's probe ever arrives, so the emulator never reports an exitCode, a stopCode, or a stoppedReason for either task. Hypothesis: the json-key secret resolution path never completes, so the task is left in a non-terminal state instead of either running the container with the selected value or failing to start.

Why: a client that keeps a credential bundle in a single secret and injects one field per container cannot verify the injection at all — a misresolved selector (whole document, sibling key, or empty value) would reach the application unnoticed, and a selector naming an absent key never surfaces the TaskFailedToStart signal an operator acts on.

Fix: the ECS secret-resolution path for `containerDefinitions[].secrets` with a Secrets Manager json-key suffix in the task runtime/state machine that advances a task to RUNNING/STOPPED, and the awslogs delivery that makes the container's own stdout readable via CloudWatch Logs.

Related-but-not-covering open issues (they describe the same surface but do not carry this check's replay key): 20261224T165702Z-ecs-logs-secretsmanager-a-container-secret-with-a.md, 20261221T131953Z-ecs-logs-secretsmanager-fargate-tasks-whose-container-secrets--r2.md, 20261220T222511Z-ecs-logs-secretsmanager-fargate-tasks-whose-container-secrets-829266.md.

Traces: ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key.

## Evidence
Expected (AWS): DescribeTaskDefinition returns both secret references byte-for-byte and distinct ({WHOLE: '<secret-arn>', JUST_KEY: '<secret-arn>:PASSWORD::'}); the positive task reaches STOPPED with container exitCode 0 after its probe confirms JUST_KEY equals the PASSWORD value inside WHOLE and that WHOLE is the whole JSON document; its awslogs stream carries the marker line with just_key_len == len(password) and whole_len > just_key_len; the negative task reaches STOPPED with stopCode 'TaskFailedToStart', no container exitCode, and a stoppedReason naming the missing json-key or the secret.
Actual (emulator): no part of that is observable — the check is killed at its budget with 'Error: the check timed out: its process outlived its 60s budget and was killed'. Neither RunTask task is seen in a terminal state and no log line from the container is ever delivered, so exitCode, stopCode and stoppedReason are all absent rather than wrong.

## Steps to Reproduce
1. secretsmanager:CreateSecret with a compact two-key JSON SecretString (e.g. {"USERNAME":"...","PASSWORD":"<pw>"}).
2. logs:CreateLogGroup and create an execution role allowed secretsmanager:GetSecretValue on that secret.
3. ecs:RegisterTaskDefinition (Fargate, awsvpc, awslogs driver) with containerDefinitions[0].secrets = [{name: 'WHOLE', valueFrom: '<secret-arn>'}, {name: 'JUST_KEY', valueFrom: '<secret-arn>:PASSWORD::'}] and a probe command that compares the two environment variables; register a second revision whose selector names a key absent from the secret.
4. ecs:DescribeTaskDefinition and check both valueFrom values round-trip unchanged and distinct.
5. ecs:RunTask for both definitions in a public awsvpc configuration, then poll ecs:DescribeTasks for lastStatus STOPPED — neither task ever settles.
6. Read the awslogs stream for the positive task — the probe's marker line never appears; read DescribeTasks for the negative task — no stopCode 'TaskFailedToStart' and no stoppedReason naming the missing key.
