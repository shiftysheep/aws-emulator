Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: athena__kms__logs.spark-session-driver-logs-reach-cmk-encrypted-log-group
Issue-Key: athena__kms__logs.spark-session-driver-logs-reach-cmk-encrypted-log-group|_wait_for#35|AssertionError|raise AssertionError(f"{what}: still {value!r} when the wait ran out")
Issue-Finder-Service: com.amazonaws.kms#TrentService
Issue-Trace-Services: com.amazonaws.athena#AmazonAthena com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.kms#TrentService
Issue-Commit: 97aa4c0809c183c2dbcae0e0960eadc5c76c4aa7

# athena__kms__logs: an Athena Spark session's SPARK_DRIVER log stream carries only three synthetic emulator lines and no Apache Spark framework logging, so no driver output from org.apache.spark ever reaches the CMK-encrypted log group

> _Note: this issue was identified against the code base at commit `97aa4c0809c183c2dbcae0e0960eadc5c76c4aa7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartSession

## Description
Cause 1 of 1: the driver log corpus the emulator writes for a Spark session contains no Apache Spark framework log line (1 check).

AWS: Smithy (com.amazonaws.athena) models StartSession{WorkGroup @required, EngineConfiguration @required, SessionIdleTimeoutInMinutes, NotebookVersion, ClientRequestToken} -> {SessionId, State} and GetSession -> ...{MonitoringConfiguration: SessionMonitoringConfigurationType{CloudWatchLoggingConfiguration{Enabled, LogGroup, LogStreamNamePrefix}}}; the log CONTENT is not a modelled shape, so recorded behavior only (documented at https://docs.aws.amazon.com/athena/latest/ug/notebooks-spark-logging-monitoring.html): with CloudWatch logging enabled, the session's driver writes to streams `<prefix>/workgroups/<workgroup>/sessions/<session-id>/SPARK_DRIVER/stdout` and `.../stderr` in the named log group, each event's `message` being a JSON envelope {"log": <the driver's own line>, "stream": "stdout"|"stderr", "time": <RFC3339>}, and the driver's output is Apache Spark's own logging — the lines a Spark 3.5 driver emits as it starts, naming Spark's loggers (`org.apache.spark.SparkContext`, `org.apache.spark.scheduler.*`, `org.apache.spark.sql.*`, ...). A consumer reading that group therefore sees `org.apache.spark`-qualified lines within the session's start-up window.

Emulator: the group, the streams and the envelope are all correct — the stream names carry the prefix, workgroup, session id and SPARK_DRIVER, the group still reports its kmsKeyId, and the events parse — but the `log` payloads are three fixed, emulator-authored sentences that name no Spark logger: "Starting the Spark driver of session <session-id> in workgroup <workgroup>", "Engine version: Apache Spark version 3.5" and "Registered COORDINATOR executor <uuid> with 1 DPU". No line contains `org.apache.spark`, and no further lines arrive, so a read that waits for Spark framework output exhausts its budget: `AssertionError: Spark driver log lines: still [...] when the wait ran out` (the session ids, workgroup names, executor uuids and timestamps in that payload are per-run values and are not the requirement — the absence of any Apache Spark logger line is).

Why: a client that monitors a Spark session the documented way — tail the driver streams and key on Spark's own logger output to find the engine's progress, warnings and stack traces — finds an empty result set against the emulator even though the session is IDLE and logging is reported as enabled. Dashboards, metric filters and log-based alarms built on Spark driver logging match nothing, and a failing session cannot be diagnosed from its logs at all.

Fix: the Athena service crate's Spark-session driver-log emitter (the component that composes the SPARK_DRIVER stdout/stderr events a session publishes to the configured CloudWatch log group) — the driver corpus must be Apache Spark's own start-up logging, including lines naming org.apache.spark loggers, not three fixed emulator sentences. Related OPEN issues concern other parts of this surface and carry none of this check's key: 20261220T100226Z-athena-s3-a-spark-session-never-leaves-creating.md (the session never reaching a running state), 20261217T112306Z-athena-spark-session-responses-diverge-sessionid-is-minted.md (SessionId format / GetSessionStatus fields), 20261217T065940Z-athena-a-calculation-started-in-an-idle-spark.md (calculations never terminating).

Traces: athena__kms__logs.spark-session-driver-logs-reach-cmk-encrypted-log-group.

## Evidence
```
File "check_athena__kms__logs_spark_session_driver_logs_reach_cmk_encrypted_log_group.py", line 226, in run
  lines = _wait_for(ctx, events, lambda b: bool(spark_lines(b)), "Spark driver log lines", 300)
AssertionError: Spark driver log lines: still [{'logStreamName': 'drv-/workgroups/<wg>/sessions/<session-id>/SPARK_DRIVER/stderr', 'timestamp': ..., 'message': '{"log":"<ts> INFO Starting the Spark driver of session <session-id> in workgroup <wg>","stream":"stderr","time":"..."}', ...}, {... '{"log":"<ts> INFO Engine version: Apache Spark version 3.5",...}'}, {... '{"log":"<ts> INFO Registered COORDINATOR executor <uuid> with 1 DPU",...}'}] when the wait ran out
```
(the session id, workgroup name, executor uuid and timestamps shown are per-run values)
Expected: within the session's start-up window, FilterLogEvents on logStreamNamePrefix `drv-/workgroups/<wg>/sessions/<session-id>/SPARK_DRIVER/` returns at least one event whose decoded `log` field contains `org.apache.spark` (Spark 3.5's own driver logging), all such events coming from the `.../SPARK_DRIVER/stdout` or `.../SPARK_DRIVER/stderr` streams, with the log group still reporting the customer kmsKeyId afterwards.
Actual: only the three fixed emulator-authored lines above are ever written; none names a Spark logger, so the filtered result stays empty for the whole 300 s budget. Everything else the check grades passed: CreateWorkGroup, StartSession (SessionId matched `s-[0-9a-z]{16}`), the session reached a running state, GetSession echoed CloudWatchLoggingConfiguration {Enabled:true, LogGroup:<group>}, the streams appeared under the prefix and carried the session id, and DescribeLogGroups reported the key.

## Steps to Reproduce
1. kms:CreateKey with a policy allowing the account root kms:* and logs.<region>.amazonaws.com the Encrypt/Decrypt/ReEncrypt/GenerateDataKey/Describe actions conditioned on kms:EncryptionContext:aws:logs:arn = the log group ARN.
2. logs:CreateLogGroup(logGroupName='/aws/athena/sessions/<name>', kmsKeyId=<key arn>) and confirm DescribeLogGroups reports the key.
3. iam:CreateRole trusted by athena.amazonaws.com with logs:CreateLogStream/PutLogEvents/DescribeLogStreams on that group.
4. athena:CreateWorkGroup(Configuration={EngineVersion:{SelectedEngineVersion:'Apache Spark version 3.5'}, ExecutionRole:<role>, EnforceWorkGroupConfiguration:false}).
5. athena:StartSession(WorkGroup=<wg>, EngineConfiguration={}, MonitoringConfiguration={CloudWatchLoggingConfiguration:{Enabled:true, LogGroup:<group>, LogStreamNamePrefix:'drv-'}}, SessionIdleTimeoutInMinutes=15); wait until GetSessionStatus reports IDLE or BUSY.
6. logs:FilterLogEvents(logGroupName=<group>, logStreamNamePrefix='drv-/workgroups/<wg>/sessions/<session-id>/SPARK_DRIVER/') and JSON-decode each event's message, then look at the `log` field.
   Expect: at least one line containing `org.apache.spark`.
   Observe: only the three fixed emulator sentences; no Spark logger line ever appears.
7. Replay the check id in trace_ids to confirm a fix.
