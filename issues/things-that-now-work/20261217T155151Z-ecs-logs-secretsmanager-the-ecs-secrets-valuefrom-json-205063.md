Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key
Issue-Finder-Service: com.amazonaws.secretsmanager#secretsmanager
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: 3031902b7299a0edff30ea03fc68c40dd66a8d45

# ecs__logs__secretsmanager: the ECS secrets valueFrom json-key injection differential reaches no verdict — neither task settles and the check is killed at its 60s budget

> _Note: this issue was identified against the code base at commit `3031902b7299a0edff30ea03fc68c40dd66a8d45`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunTask

## Description
1 net-new root cause of service ecs__logs__secretsmanager, grounded in the one failing behavioral check named in trace_ids, which the replay report marks neither ALREADY FILED nor OWNED. Open issues describing this same scenario that do NOT carry this check's replay key, so they do not cover it: 20261217T140955Z-ecs-logs-secretsmanager-the-ecs-secrets-valuefrom-json.md, 20261217T063817Z-ecs-logs-secretsmanager-the-secrets-manager-json-key.md, 20261217T032104Z-ecs-logs-secretsmanager-an-ecs-secret-with-a.md and 20261216T161935Z-ecs-logs-secretsmanager-a-secrets-valuefrom-json-key.md.

Cause 1 of 1: the ECS `secrets` valueFrom json-key differential (a suffixed ARN injects ONLY that key's value, a bare ARN injects the whole JSON document, and a json-key the secret lacks stops the task before the container runs) never reaches any of its assertions — the run is killed at the harness cap with nothing graded. Failing check: ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key.

AWS: Smithy (com.amazonaws.ecs) models Secret.name and Secret.valueFrom (both required; valueFrom documented as the full ARN of the Secrets Manager secret or of the SSM parameter), plus Task.lastStatus, Task.stopCode (TaskStopCode enum, which includes TaskFailedToStart), Task.stoppedReason, Container.exitCode and Container.reason; the log destination is read with CloudWatch Logs GetLogEvents. The injection rule itself is documented rather than modelled (https://docs.aws.amazon.com/AmazonECS/latest/developerguide/secrets-envvar-secrets-manager.html): valueFrom may take the suffix form `<secret-arn>:<json-key>:<version-stage>:<version-id>`, and the agent then injects ONLY that key's value into the named environment variable while a bare secret ARN injects the whole JSON document verbatim; both references round-trip byte-for-byte through DescribeTaskDefinition and remain distinct. A secrets entry naming a json-key the secret does not contain is a start-time failure, not an empty injection: the task stops with stopCode "TaskFailedToStart", its container carries NO exitCode at all, and stoppedReason names the secret or the missing json-key (the agent's ResourceInitializationError wording is the fixed text; the secret ARN and the json-key in it are values taken from the task definition).

Emulator: no assertion and no traceback is produced — `Error: the check timed out: its process outlived its 60s budget and was killed`. Neither leg is answered: the positive task's container exitCode (which encodes selector-ignored / empty / wrong-key / correct), its awslogs marker line, and the negative task's TaskFailedToStart stopCode and stoppedReason are all unobservable. Hypothesis (the replay output names no frame): the RunTask tasks never settle into lastStatus STOPPED with per-container exit codes, so the check's bounded DescribeTasks wait spins until the process is killed.

Why: injecting a secret by reference is exactly what keeps a credential out of a task definition, and the json-key selector is what narrows that reference to one field. With neither leg observable a client cannot tell whether the selector was applied at all — the silent failure modes are a container receiving the whole JSON document (or an empty string) where it expected a single value, and a typo'd json-key yielding a running container with an empty credential instead of a task that refuses to start.

Fix: the ECS task runtime in the ecs service crate — RunTask/DescribeTasks must drive a Fargate task to STOPPED with per-container exitCode and reason, and the container start path's secret resolution must apply the valueFrom json-key suffix (selecting that key out of the Secrets Manager SecretString, leaving a bare ARN whole) and must fail task start with stopCode "TaskFailedToStart" and a stoppedReason naming the secret and the absent key instead of injecting an empty value.

Traces: ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key.

## Evidence
Replay report (suite simparity-behavioral-aws-v1), service ecs__logs__secretsmanager 1/3 (33%), 1 failed (1 unloadable):

  [mismatch] ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key
  Error: the check timed out: its process outlived its 60s budget and was killed

No Python frame and no assertion text — the process was killed while awaiting a STOPPED task, so nothing was graded.

Expected (AWS):
  - DescribeTaskDefinition round-trips the two references distinctly: {"WHOLE": <secret-arn>, "JUST_KEY": "<secret-arn>:PASSWORD::"} (the ARN is a per-run value; the suffix form and the distinctness are the requirement).
  - Positive task: STOPPED with container exitCode 0 (the in-container probe exits 3 when JUST_KEY equals WHOLE, 4 when JUST_KEY is empty, 5 when WHOLE is not a JSON object, 8 when JUST_KEY is not the value of WHOLE's "PASSWORD" key), and its awslogs stream carries a marker line whose just_key_len equals the PASSWORD value's length and whose whole_len is strictly greater.
  - Negative task (json-key absent from the secret): stopCode == "TaskFailedToStart", no container exitCode, stoppedReason naming the secret or the missing key.
Actual (emulator): none of the three observed — the run is terminated at the 60 s cap with no task settled, so no lastStatus, exitCode, stopCode or stoppedReason exists to compare.

## Steps to Reproduce
Boot the emulator from this checkout and replay ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key.

1. secretsmanager.CreateSecret with a compact JSON SecretString holding USERNAME and PASSWORD; logs.CreateLogGroup; create a task-execution role allowing secretsmanager:GetSecretValue on that secret and logs:CreateLogStream/PutLogEvents; ecs.CreateCluster; create a VPC with one public subnet, an IGW, a default route and the default security group.
2. ecs.RegisterTaskDefinition twice (awsvpc, FARGATE, cpu 256 / memory 512, awslogs logConfiguration) with secrets [{name: WHOLE, valueFrom: <secret-arn>}, {name: JUST_KEY, valueFrom: "<secret-arn>:PASSWORD::"}], and the same with "<secret-arn>:NO_SUCH_KEY_IN_THIS_SECRET::".
3. ecs.DescribeTaskDefinition on the first -> expect both valueFrom values byte-for-byte and distinct.
4. ecs.RunTask for both (launchType FARGATE, assignPublicIp ENABLED) and poll DescribeTasks until lastStatus == STOPPED.
   -> expect the positive task's container exitCode == 0 and a marker line in its log stream with just_key_len == len(PASSWORD) and whole_len > just_key_len.
   -> expect the negative task's stopCode == "TaskFailedToStart", no container exitCode, and a stoppedReason naming the secret or the missing json-key.
Observed: neither task settles into STOPPED; the run is killed at 60 s before any of this is graded.
