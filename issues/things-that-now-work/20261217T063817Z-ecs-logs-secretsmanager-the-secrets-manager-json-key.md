Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: c5e27df55e9d73157e80501985ef2547d59981df

# ecs__logs__secretsmanager: the Secrets Manager json-key selector injection differential reaches no verdict — the check is killed at its 60s budget

> _Note: this issue was identified against the code base at commit `c5e27df55e9d73157e80501985ef2547d59981df`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunTask

## Description
One net-new root cause, grounded in a failing behavioral check the replay report marks neither ALREADY FILED nor OWNED.

Cause 1 of 1: the ECS `secrets` valueFrom json-key differential (suffixed ARN injects ONLY that key, bare ARN injects the whole document, an absent json-key stops the task before it runs) never reaches any of its assertions — the run is killed at the harness cap with nothing graded.
Failing check: ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key

AWS: Smithy (com-amazonaws-ecs) models ContainerDefinition.secrets[].valueFrom and Task.containers[].exitCode / Task.stopCode / Task.stoppedReason. AWS's documented rule (specifying-sensitive-data secrets-envvar-secrets-manager) is that valueFrom may carry the suffix form <secret-arn>:<json-key>:<version-stage>:<version-id>; the agent then injects ONLY the named key's value for that env var, while a bare secret ARN injects the whole JSON document verbatim — both references round-trip byte-for-byte through DescribeTaskDefinition and remain distinct. A secrets entry naming a json-key the secret does not contain is a start-time failure, not an empty injection: the task stops with stopCode "TaskFailedToStart", its container has NO exitCode at all, and stoppedReason names the secret or the missing key (fixed text is the agent's ResourceInitializationError wording; the variable parts are the secret ARN and the json-key taken from the task definition).
Emulator: no assertion and no traceback is produced — `Error: the check timed out: its process outlived its 60s budget and was killed`. Neither leg is answered: the positive task's container exit code (which encodes whether the selector was ignored, empty, mis-selected, or correct) and its awslogs marker line, and the negative task's TaskFailedToStart stopCode/stoppedReason, are all unobservable. Hypothesis (the replay output names no frame): the RunTask tasks never settle into STOPPED with container exit codes, so `_await_stopped` spins until the process is killed.
Why: secret injection is the contract a client depends on to keep a credential out of its task definition. If neither the positive nor the negative leg can be observed, a user cannot tell that the selector was applied at all — the silent failure mode is a container that receives the entire JSON document (or an empty string) where it expected one value, and a typo'd json-key that yields a running container with an empty credential instead of a task that refuses to start.
Fix: the ECS task runtime in the ecs crate — RunTask/DescribeTasks must settle a Fargate task into STOPPED with per-container exitCode, and the secret-resolution step of the container start path must apply the valueFrom json-key suffix (resolving the key out of the Secrets Manager SecretString) and must fail task start with stopCode "TaskFailedToStart" and a stoppedReason naming the secret/key when the json-key is absent, rather than injecting an empty value. Related OPEN issues describing this same scenario that do NOT carry this check's replay key, so they do not cover it: 20261217T032104Z-ecs-logs-secretsmanager-an-ecs-secret-with-a.md and 20261216T161935Z-ecs-logs-secretsmanager-a-secrets-valuefrom-json-key.md.
Traces: ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key.

## Evidence
Replay report (suite simparity-behavioral-aws-v1), service ecs__logs__secretsmanager 1/3 (33%), 1 failed (1 unloadable):

  [mismatch] ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key
  Error: the check timed out: its process outlived its 60s budget and was killed

No Python frame and no assertion text — the process was killed while awaiting a stopped task, so nothing was graded.

Expected (AWS):
  - DescribeTaskDefinition round-trips the two references distinctly: {"WHOLE": <secret-arn>, "JUST_KEY": "<secret-arn>:PASSWORD::"}.
  - Positive task: stops with container exitCode 0 (the in-container probe exits 3 if JUST_KEY equals WHOLE, 4 if JUST_KEY is empty, 5 if WHOLE is not a JSON object, 8 if JUST_KEY is not the value WHOLE's "PASSWORD" key holds), and its awslogs stream carries a marker line whose just_key_len equals the PASSWORD value's length and whose whole_len is strictly greater.
  - Negative task (json-key absent from the secret): stopCode == "TaskFailedToStart", the container has no exitCode, and stoppedReason names the secret or the missing key.
Actual:   none of the three observed — the run is terminated at the 60s cap with no task settled.

## Steps to Reproduce
Boot the emulator from this checkout and replay ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key.

1. secretsmanager.CreateSecret with a JSON SecretString containing keys USERNAME and PASSWORD; create a log group; create a task-execution role allowing secretsmanager:GetSecretValue on that secret and logs:CreateLogStream/PutLogEvents on the group; create an ECS cluster and a public subnet + SG.
2. RegisterTaskDefinition twice, both with secrets [{name: WHOLE, valueFrom: <secret-arn>}, {name: JUST_KEY, valueFrom: "<secret-arn>:PASSWORD::"}] and [... "<secret-arn>:NO_SUCH_KEY_IN_THIS_SECRET::"] respectively, each with an awslogs logConfiguration.
3. DescribeTaskDefinition on the first -> expect the two valueFrom values to round-trip byte-for-byte and stay distinct.
4. RunTask both with awsvpc/assignPublicIp ENABLED and poll DescribeTasks for lastStatus STOPPED.
   -> expect the positive task's container exitCode == 0 and a marker line in its log stream with just_key_len == len(PASSWORD) and whole_len > just_key_len.
   -> expect the negative task's stopCode == "TaskFailedToStart", no container exitCode, and a stoppedReason naming the secret or the missing json-key.
Observed: the tasks never settle; the run is killed at 60s before any of this is graded.
