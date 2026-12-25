Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: 9f4367b367b4d8809ae584763be906c4102ad9b1

# ecs__logs__secretsmanager: a task whose container secrets use a json-key valueFrom never runs — Secrets Manager json-key injection reaches no verdict

> _Note: this issue was identified against the code base at commit `9f4367b367b4d8809ae584763be906c4102ad9b1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunTask

## Description
Cause 1 of 1: tasks registered with a `secrets` valueFrom carrying a json-key suffix never reach an observable state, so neither the selective injection nor the missing-key refusal can be observed; the check is killed at its budget.

AWS: a container definition's secrets[].valueFrom may be a bare Secrets Manager secret ARN or the suffix form <arn>:<json-key>:<version-stage>:<version-id> with the last two left empty. DescribeTaskDefinition echoes the valueFrom exactly as registered. At task start the ECS agent, using the execution role's secretsmanager:GetSecretValue, injects ONLY the named key's value into the environment variable when a json-key is given, and the whole JSON document when the bare ARN is given. A json-key the secret does not contain stops the task at start — it never reaches RUNNING and its stoppedReason names the unresolvable secret — rather than injecting an empty value. (Docs: secrets-envvar-secrets-manager.)

Emulator: the whole budget is consumed in the task/log waits, so no task launched from either the good (existing json-key) or bad (missing json-key) task definition reaches a terminal state the check can read, and no awslogs output appears under the configured stream prefix. The emulator therefore does not run the task or resolve the secret reference; CreateSecret, CreateLogGroup, the execution role, CreateCluster, both RegisterTaskDefinition calls and DescribeTaskDefinition are accepted.

Why: injecting configuration from Secrets Manager is the standard way containers receive credentials. A client gets a container with no injected value at all, cannot tell selective key injection from whole-document injection, and — worst — cannot rely on AWS's fail-closed behavior for a missing json-key: a task that should refuse to start gives no signal, so a deployment that would have been caught at start looks the same as a healthy one.

Fix: the ecs task-start path — resolving container secrets[].valueFrom must parse the <arn>:<json-key>:<stage>:<id> suffix form, fetch the secret with the execution role, inject only the selected key (or the whole document for a bare ARN), fail the task at start with a stoppedReason naming the unresolvable secret when the json-key is absent, and let the container's stdout reach the awslogs stream.

Traces: ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key.

## Evidence
Check ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key: 'the check timed out: its process outlived its 60s budget and was killed' (suite verdict: mismatch). The check registers two task definitions (json-key PASSWORD vs a key the secret lacks), asserts DescribeTaskDefinition echoes the suffix valueFrom, then runs both tasks waiting up to _TASK_TIMEOUT_S=600 for a terminal state and _LOG_TIMEOUT_S=300 for the awslogs output that reports which exit code (_OK / _SELECTOR_IGNORED / _JUST_KEY_EMPTY / _WHOLE_NOT_JSON / _MISMATCH) the container observed. No task state or log event was observed before the budget expired.

## Steps to Reproduce
1. secretsmanager.create_secret with a JSON document containing keys USERNAME and PASSWORD.
2. Create a log group and an execution role allowing secretsmanager:GetSecretValue on the secret plus logs writes; ecs.create_cluster.
3. ecs.register_task_definition twice with containerDefinitions[0].secrets valueFrom '<secret-arn>:PASSWORD::' and '<secret-arn>:NO_SUCH_KEY_IN_THIS_SECRET::', both with an awslogs log configuration.
4. ecs.describe_task_definition -> the valueFrom strings are echoed as registered.
5. ecs.run_task for each; poll describe_tasks for lastStatus and read the awslogs stream. AWS: the good task runs and reports only the PASSWORD value injected; the bad task stops at start naming the unresolvable secret. Emulator: neither task reaches a terminal state and no log events appear within the budget.
