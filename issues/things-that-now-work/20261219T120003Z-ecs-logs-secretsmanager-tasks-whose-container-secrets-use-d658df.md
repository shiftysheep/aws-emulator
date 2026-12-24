Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: 07c13c5943612b24c69b3be7b6932560e3f4fb1a

# ecs__logs__secretsmanager: tasks whose container secrets use a Secrets Manager json-key valueFrom never settle, so the selector-injection differential reaches no verdict

> _Note: this issue was identified against the code base at commit `07c13c5943612b24c69b3be7b6932560e3f4fb1a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeTasks

## Description
Cause 1 of 1: the Fargate tasks that prove how a container `secrets` valueFrom json-key selector is injected never reach a terminal state, so the whole differential — a bare secret ARN injecting the entire JSON document, a '<arn>:<key>::' reference injecting only that key's value, and a reference naming a key the secret lacks stopping the task before it runs — reaches no verdict inside the replay budget.

AWS:      Smithy: ecs#Secret has required members name and valueFrom, documented as 'either the full ARN of the Secrets Manager secret or the full ARN of the parameter in the SSM Parameter Store'; ecs#TaskStopCode values are TaskFailedToStart, EssentialContainerExited, UserInitiated, ServiceSchedulerInitiated, SpotInterruption, TerminationNotice, InfrastructureHealth. The json-key suffix form '<arn>:<json-key>:<version-stage>:<version-id>' is documented (AmazonECS developer guide, secrets-envvar-secrets-manager) but its injection semantics are recorded behavior only. The recording shows both references round-tripping byte-for-byte and distinctly through DescribeTaskDefinition ({'WHOLE': <secret arn>, 'JUST_KEY': '<secret arn>:PASSWORD::'}); the positive task reaching lastStatus STOPPED with container exitCode 0 after its probe writes a marker line to its awslogs stream whose just_key_len equals the length of the secret's PASSWORD value and whose whole_len is strictly greater (the whole document); and the negative task — a valueFrom naming a key absent from the secret — reaching STOPPED with stopCode 'TaskFailedToStart', NO container exitCode at all (the container never runs) and a stoppedReason naming the secret or the missing key.

Emulator: replay reports 'Error: the check timed out: its process outlived its 60s budget and was killed' — none of that is served. The scenario's graded waits are a DescribeTasks poll per task (predicate lastStatus == 'STOPPED') and, for the positive task, a FilterLogEvents/GetLogEvents poll for the marker line in its awslogs stream; the budget is consumed with the tasks un-terminal, so neither the injected values nor the negative task's TaskFailedToStart classification and stoppedReason are ever read. Hypothesis (neither the model nor the recording states it): a task whose container secrets carry a json-key valueFrom never leaves its pre-RUNNING state, so no STOPPED record and no log output ever appear. The successive open issues 20261219T103423Z-ecs-logs-secretsmanager-tasks-whose-container-secrets-use-3c7f9f.md, 20261219T084254Z-ecs-logs-secretsmanager-the-secrets-manager-json-key-4d3bf0.md and 20261216T161935Z-ecs-logs-secretsmanager-a-secrets-valuefrom-json-key.md describe this same scenario but do not carry this check's current replay key (the suite marked it neither OWNED nor ALREADY FILED); a triager may merge this with them.

Why:      a client cannot use Secrets Manager json-key references at all: a task configured this way neither runs with the selected value nor reports a start failure, so the difference between 'the selector worked', 'the whole document was injected' and 'the key does not exist' is unobservable, and a deployment that depends on a single key of a secret hangs with no diagnosis.

Fix:      the ECS task-start secret-resolution path — resolving containerDefinitions[].secrets[].valueFrom (bare ARN vs '<arn>:<json-key>::') into the container environment and settling the task either to a running container that exits with a code, or, for a key the secret lacks, to STOPPED with stopCode 'TaskFailedToStart', no container exitCode and a stoppedReason naming the secret/key.

Traces:   failing check ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key (verdict mismatch, process killed at the 60 s budget).

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator booted from this checkout: 1376/1613 passed (85.3%), 191 mismatched, 46 errored, bootstrap_signal false. Service heading `### ecs__logs__secretsmanager`: 1/3 (33%), 1 failed (1 unloadable); this check carries no OWNED / ALREADY FILED marker.

[mismatch] ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key
  Expected (AWS): DescribeTaskDefinition echoes {'WHOLE': <arn>, 'JUST_KEY': '<arn>:PASSWORD::'}; the positive task reaches STOPPED with container exitCode 0 and a marker line whose just_key_len equals len(PASSWORD) and whose whole_len is greater; the negative task reaches STOPPED with stopCode 'TaskFailedToStart', no exitCode, and a stoppedReason naming the secret or the missing key.
  Actual (emulator): 'Error: the check timed out: its process outlived its 60s budget and was killed' — the per-task DescribeTasks polls (predicate lastStatus == 'STOPPED') never complete, so no assertion past the task launches is evaluated.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. CreateSecret with a JSON document containing PASSWORD and USERNAME; create a log group and an execution role granted read on the secret and write on the log group.
3. RegisterTaskDefinition whose container has secrets [{name: 'WHOLE', valueFrom: <secret arn>}, {name: 'JUST_KEY', valueFrom: '<secret arn>:PASSWORD::'}], an awslogs logConfiguration, and a probe command printing both lengths; register a second revision whose JUST_KEY valueFrom names a key the secret does not contain.
4. RunTask both with an awsvpcConfiguration and poll DescribeTasks until lastStatus 'STOPPED'. Observed: neither task reaches STOPPED; the run is killed at its 60 s budget.
5. (Never reached) assert the positive container's exitCode is 0 and its marker line's just_key_len == len(PASSWORD) < whole_len, and that the negative task has stopCode 'TaskFailedToStart', no exitCode, and a stoppedReason naming the secret or the missing key.
