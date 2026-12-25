Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key
Issue-Finder-Service: com.amazonaws.secretsmanager#secretsmanager
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: 7fb19553161e8fe9f56d10d571a1564a26f38949

# ecs__logs__secretsmanager: a containerDefinitions secret with a Secrets Manager json-key valueFrom never yields an observable injection — neither Fargate task settles and no awslogs line arrives

> _Note: this issue was identified against the code base at commit `7fb19553161e8fe9f56d10d571a1564a26f38949`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunTask

## Description
Cause 1 of 1: a `containerDefinitions[].secrets[].valueFrom` carrying a Secrets Manager JSON-key selector (`<secret-arn>:<json-key>::`) never produces an observable per-key injection, and a selector naming a key the secret does NOT contain never produces an observable task-start failure. The replayed check is killed at its 60 s process budget with nothing graded, so none of the outcomes it distinguishes (correct key injected / selector ignored / empty value / whole document, and TaskFailedToStart for an absent key) is ever decided.

AWS: ECS resolves a container secret whose valueFrom carries a json-key suffix by fetching the Secrets Manager secret, parsing its SecretString as JSON and injecting ONLY that key's value into the named environment variable, while a bare secret ARN in the same container definition injects the whole JSON document; a suffix naming a key the secret lacks stops the task BEFORE the container runs, and DescribeTasks then reports Task.stopCode = "TaskFailedToStart", no exitCode on the container, and a Task.stoppedReason naming the secret or the missing json-key. Smithy (com.amazonaws.ecs): Secret.name and Secret.valueFrom are both required Strings; Task.lastStatus, Task.stopCode (enum TaskStopCode, which includes TaskFailedToStart) and Task.stoppedReason are the modeled carriers of the outcome. The json-key suffix semantics themselves are recorded behavior only (AWS docs: AmazonECS/latest/developerguide/secrets-envvar-secrets-manager.html). Both references must additionally round-trip byte-for-byte and remain distinct through DescribeTaskDefinition, as `<arn>` and `<arn>:<json-key>::`.

Emulator: the replay reports `Error: the check timed out: its process outlived its 60s budget and was killed`. Nothing in the task lifecycle or the awslogs pipeline resolves: neither the positive task (selector naming a key the secret HAS) nor the negative task (selector naming a key it LACKS) is ever observed with lastStatus STOPPED through DescribeTasks, and no awslogs event from the container's probe is ever readable through GetLogEvents, so exitCode, stopCode and stoppedReason are absent rather than merely wrong. Hypothesis: the json-key secret-resolution step never completes, leaving the task parked in a non-terminal lastStatus instead of either starting the container with the selected value or failing to start.

Why: a client that keeps a credential bundle in one JSON secret and injects a single field per container cannot verify the injection at all. A misresolved selector (whole document, sibling key, or empty value) would reach the application silently, and a selector naming an absent key never surfaces the TaskFailedToStart/stoppedReason signal an operator acts on; any client wait on DescribeTasks for a terminal lastStatus hangs until its own timeout.

Fix: the ECS task state machine/runtime that advances a RunTask task from PENDING through RUNNING to STOPPED, together with its secret-resolution step for containerDefinitions[].secrets carrying a Secrets Manager json-key suffix (including the pre-start refusal that sets stopCode TaskFailedToStart and a stoppedReason naming the missing key), and the awslogs delivery that makes container stdout readable through CloudWatch Logs GetLogEvents.

NOTE: open issues describe this same surface but were NOT marked by the replay report as owning this check's replay key, so this run's failure is still ungated: 20261224T204607Z-ecs-logs-secretsmanager-a-container-secret-with-a-adb0e0.md, 20261224T195059Z-ecs-logs-secretsmanager-a-containerdefinitions-secret-with-a.md, 20261224T165702Z-ecs-logs-secretsmanager-a-container-secret-with-a.md, 20261221T131953Z-ecs-logs-secretsmanager-fargate-tasks-whose-container-secrets--r2.md, 20261220T213442Z-ecs-logs-secretsmanager-fargate-tasks-whose-container-secrets-423700.md. A triager should merge this grounding into whichever of those is kept.

Traces: ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key.

## Evidence
Expected (AWS): DescribeTaskDefinition returns both secret references byte-for-byte and distinct ({WHOLE: '<secret-arn>', JUST_KEY: '<secret-arn>:PASSWORD::'}); the positive task reaches lastStatus STOPPED with container exitCode 0 after the in-container probe confirms JUST_KEY equals the value of the PASSWORD key inside WHOLE and that WHOLE is the whole JSON document; that task's awslogs stream (<stream-prefix>/app/<task-id>) carries the probe's marker line with just_key_len equal to the length of the PASSWORD value and whole_len greater than just_key_len; the negative task reaches lastStatus STOPPED with stopCode 'TaskFailedToStart', no exitCode on container 'app', and a stoppedReason naming the missing json-key or the secret.
Actual (emulator): none of that is observable — the check is killed at its process budget: 'Error: the check timed out: its process outlived its 60s budget and was killed'. Neither RunTask task is ever seen with lastStatus STOPPED by DescribeTasks (the 600 s poll in the check never satisfies its predicate), and GetLogEvents never returns the marker line (the stream is absent or empty), so stopCode, stoppedReason and exitCode are absent for both tasks.

## Steps to Reproduce
1. secretsmanager:CreateSecret with a compact two-key JSON SecretString, e.g. {"USERNAME":"<user>","PASSWORD":"<pw>"}; confirm GetSecretValue returns it byte-for-byte.
2. logs:CreateLogGroup, and create an IAM execution role trusted by ecs-tasks.amazonaws.com allowed secretsmanager:GetSecretValue on that secret plus logs:CreateLogStream/logs:PutLogEvents.
3. ecs:CreateCluster, and build an awsvpc network (VPC + public subnet + IGW + default route + default security group).
4. ecs:RegisterTaskDefinition twice (FARGATE, networkMode awsvpc, cpu 256 / memory 512, awslogs log driver) with containerDefinitions[0].secrets = [{name: 'WHOLE', valueFrom: '<secret-arn>'}, {name: 'JUST_KEY', valueFrom: '<secret-arn>:<json-key>::'}] and a shell probe comparing the two environment variables and echoing their lengths — once with a json-key the secret HAS ('PASSWORD'), once with a json-key it LACKS.
5. ecs:DescribeTaskDefinition on the first definition: both valueFrom values must come back unchanged and distinct.
6. ecs:RunTask for both definitions with launchType FARGATE and the awsvpc networkConfiguration, then poll ecs:DescribeTasks for lastStatus 'STOPPED' — neither task ever settles.
7. logs:GetLogEvents on <stream-prefix>/app/<task-id> for the positive task — the probe's marker line never appears; ecs:DescribeTasks for the negative task — no stopCode 'TaskFailedToStart' and no stoppedReason naming the missing key.
