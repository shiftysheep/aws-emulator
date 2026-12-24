Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key
Issue-Finder-Service: com.amazonaws.secretsmanager#secretsmanager
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: 7d4df423a1d9583c90b56f6658fd098638406a82

# ecs__logs__secretsmanager: tasks whose container secrets use a Secrets Manager json-key valueFrom never settle, so the json-key selector injection differential reaches no verdict

> _Note: this issue was identified against the code base at commit `7d4df423a1d9583c90b56f6658fd098638406a82`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunTask

## Description
Cause 1 of 1: a Fargate task whose container `secrets` reference a Secrets Manager secret with a json-key suffix never reaches a STOPPED state (and the negative twin never fails to start), so none of the injection behaviour is observable.

AWS: a container definition `secrets` entry whose valueFrom is '<secret-arn>:<json-key>:<version-stage>:<version-id>' (the last two left empty) injects ONLY that JSON key's value, while a bare '<secret-arn>' valueFrom injects the whole JSON document; a json-key the secret does not contain stops the task AT START (the task reaches STOPPED with a stoppedReason naming the secret retrieval failure and the container never runs). Recorded behavior: the positive task runs to completion and its 'app' container reports exitCode 0, and its log stream under the configured awslogs group contains the marker line whose just_key_len / whole_len fields show a genuine selection; the negative task settles as a failed start. Both valueFrom strings must also round-trip byte-for-byte through RegisterTaskDefinition/DescribeTaskDefinition and stay distinct — that part is reached and passes before the tasks are run.

Emulator: neither task settles. The check is killed at its 60 s budget inside the _await_stopped poll (its own per-task budget is 600 s and its log budget 300 s), so there is no exitCode, no stoppedReason and no awslogs marker line — the selector is never applied, the whole-document reference is never injected, and the missing-key start failure is never produced.

Why: a client that injects database credentials into a container through a json-key valueFrom gets a task that never reports a terminal state: the credential never arrives, the application never starts, and a deploy that polls DescribeTasks or waits on tasks-stopped hangs. The negative case is worse: a typo in the json key, which AWS surfaces immediately as a failed task start with a retrieval reason, produces no diagnosis at all.

Fix: the ECS task lifecycle (RunTask -> task settling into STOPPED with per-container exitCode/reason) together with the container secrets resolution path that reads Secrets Manager valueFrom references and applies the json-key selector, plus the awslogs delivery of the container's output to CloudWatch Logs.

Several open issues describe the same non-settling scenario but none carries this check's replay key and the suite does not mark it owned — e.g. 20261218T150504Z-ecs-logs-secretsmanager-fargate-tasks-whose-container-secrets.md, 20261218T143829Z-ecs-logs-secretsmanager-neither-task-of-the-secrets-9e3aa0.md and 20261217T063817Z-ecs-logs-secretsmanager-the-secrets-manager-json-key.md. Closing this one requires the two tasks to settle and the selector/whole-document distinction to be observable.

Traces: ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key.

## Evidence
Check: ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key
Result: "the check timed out: its process outlived its 60s budget and was killed" — no injection assertion was ever reached.

Setup the check performs before the timeout: CreateSecret with a JSON document containing PASSWORD and USERNAME; a CloudWatch Logs group; an execution role allowing GetSecretValue on that secret; an ECS cluster; a public subnet + security group; and two task definitions whose container 'app' declares
  secrets = [{name: "WHOLE",    valueFrom: "<secret-arn>"},
             {name: "JUST_KEY", valueFrom: "<secret-arn>:PASSWORD::"}]   (positive)
  secrets = [... valueFrom: "<secret-arn>:NO_SUCH_KEY_IN_THIS_SECRET::"] (negative)
DescribeTaskDefinition round-trip of both valueFrom strings passes.

Expected (AWS):
  - positive task: STOPPED with container 'app' exitCode 0 (exitCode 3 = selector ignored, 4 = JUST_KEY empty, 5 = WHOLE not whole, 8 = wrong key selected), and an awslogs marker line whose just_key_len is shorter than whole_len in the direction only a real selection produces.
  - negative task: a failed start (allow_failed_start), i.e. the json-key the secret lacks stops the task before the container runs.

Actual (emulator): RunTask is accepted for both, but neither task ever reaches STOPPED within the poll (per-task budget 600 s, log budget 300 s); the process is killed at the harness's 60 s cap with no exitCode, no stoppedReason and no log events at all.

## Steps to Reproduce
1. CreateSecret with SecretString = {"USERNAME": "...", "PASSWORD": "..."}; create a CloudWatch Logs group and an execution role allowed secretsmanager:GetSecretValue on that secret.
2. RegisterTaskDefinition for Fargate with a container whose secrets are WHOLE -> "<secret-arn>" and JUST_KEY -> "<secret-arn>:PASSWORD::", and a second one using "<secret-arn>:NO_SUCH_KEY_IN_THIS_SECRET::".
3. RunTask both on a cluster with awsvpcConfiguration (public subnet, assignPublicIp ENABLED).
4. Poll DescribeTasks: neither task reaches lastStatus STOPPED, so no exitCode, stoppedReason or awslogs output is ever produced.
5. Re-replay ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key to confirm.
