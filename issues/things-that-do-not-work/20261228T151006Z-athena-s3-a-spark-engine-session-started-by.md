Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: athena__s3.enforcing-workgroup-rejects-session-s3-logging-override athena__s3.spark-session-s3-logs-are-encrypted-with-the-session-kms-key
Issue-Key: athena__s3.enforcing-workgroup-rejects-session-s3-logging-override|_session_state#31|AssertionError|raise AssertionError(f"session still {state!r} after {budget_s:.0f}s")
Issue-Key: athena__s3.spark-session-s3-logs-are-encrypted-with-the-session-kms-key|_session_state#25|AssertionError|raise AssertionError(f"session still {state!r} after {budget_s:.0f}s")
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.athena#AmazonAthena com.amazonaws.s3#AmazonS3
Issue-Commit: db54bb5d10200bec2fa98ae560bdaffc8387ba7d

# athena__s3: a Spark-engine session started by StartSession never leaves CREATING, so GetSessionStatus never reports IDLE and no Spark S3-logging behaviour is graded

> _Note: this issue was identified against the code base at commit `db54bb5d10200bec2fa98ae560bdaffc8387ba7d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartSession

## Description
Cause 1 of 1: a session created with StartSession against an Apache-Spark workgroup is reported by GetSessionStatus with Status.State 'CREATING' and never advances to IDLE, so every assertion the two spark-logging checks make after the session settles is unreachable. Failing checks: athena__s3.enforcing-workgroup-rejects-session-s3-logging-override and athena__s3.spark-session-s3-logs-are-encrypted-with-the-session-kms-key.

AWS:      Smithy (athena 2017-05-18) models StartSession -> StartSessionResponse{SessionId, State: SessionState} and GetSessionStatus -> GetSessionStatusResponse{SessionId, Status: SessionStatus}; SessionState carries the CREATING/CREATED/IDLE/BUSY/TERMINATING/TERMINATED/DEGRADED/FAILED progression, and GetSession returns the session's MonitoringConfiguration. The model expresses the state set but no timing contract, so for the settling itself this is recorded behavior only: the recording shows a Spark session started with MonitoringConfiguration.S3LoggingConfiguration{Enabled:true, KmsKey:<key arn>, LogLocation:s3://<bucket>/<prefix>} leaving CREATING and being read back IDLE, after which GetSession echoes the S3 logging configuration and, once the session is terminated, the session's log objects appear under the configured prefix encrypted with the named KMS key; in the enforcing-workgroup check the same settled session is the precondition for the refusal of a per-session S3-logging override against a workgroup with EnforceWorkGroupConfiguration.
Emulator: GetSessionStatus answers Status.State 'CREATING' on every poll for the whole life of both checks — `AssertionError: session still 'CREATING' after -340s` in both — so the session is never IDLE, GetSession's MonitoringConfiguration is never read back, no log object is ever delivered under the configured prefix, and the enforcing-workgroup refusal is never exercised.
Why:      a client that starts an Athena Spark session and waits for it (the console, `aws athena get-session-status`, every notebook driver) blocks forever: the session is announced but never becomes usable, so no calculation can be submitted into it, its monitoring configuration cannot be confirmed, and the workgroup-enforcement refusals that depend on a live session can never be observed.
Fix:      the Athena session state machine (the StartSession handler and the session state it writes, read by GetSessionStatus/GetSession) must drive a started session out of CREATING to IDLE instead of pinning it at CREATING. Open issue 20261225T023341Z-athena-a-calculation-submitted-into-an-idle-spark-966d05.md describes the next stage (a calculation inside an IDLE session never leaving RUNNING) and does not cover a session that never reaches IDLE at all; the replay report marks neither of these two checks as owned, so their replay keys are carried here.
Traces:   athena__s3.enforcing-workgroup-rejects-session-s3-logging-override, athena__s3.spark-session-s3-logs-are-encrypted-with-the-session-kms-key.

## Evidence
Check athena__s3.spark-session-s3-logs-are-encrypted-with-the-session-kms-key [mismatch]:
  File "check_athena__s3_spark_session_s3_logs_are_encrypted_with_the_session_kms_key.py", line 179, in run
    state = _session_state(athena, session_id, {"IDLE"}, min(600.0, left - 400))
  File "...", line 58, in _session_state
    raise AssertionError(f"session still {state!r} after {budget_s:.0f}s")
  AssertionError: session still 'CREATING' after -340s
  (_session_state polls athena.get_session_status(SessionId=...)["Status"]["State"] and returns early on TERMINATED/FAILED; it saw only CREATING)

Check athena__s3.enforcing-workgroup-rejects-session-s3-logging-override [mismatch]:
  File "check_athena__s3_enforcing_workgroup_rejects_session_s3_logging_override.py", line 197, in run
  AssertionError: session still 'CREATING' after -340s

Expected: after StartSession(WorkGroup=<spark workgroup>, EngineConfiguration={}, MonitoringConfiguration={S3LoggingConfiguration:{Enabled:true, KmsKey:<kms key arn>, LogLocation:s3://<bucket>/<prefix>}}, SessionIdleTimeoutInMinutes=5), GetSessionStatus reports Status.State 'IDLE', GetSession echoes MonitoringConfiguration.S3LoggingConfiguration.KmsKey as the key given at start, and after TerminateSession at least one log object exists under the configured prefix.
Actual:   GetSessionStatus reports Status.State 'CREATING' indefinitely; the session never becomes IDLE and nothing downstream of it is reachable.

## Steps to Reproduce
1. CreateWorkGroup with Configuration.EngineVersion.SelectedEngineVersion = "Apache Spark version 3.5" and an ExecutionRole that trusts Athena.
2. StartSession(WorkGroup=<that workgroup>, EngineConfiguration={}, MonitoringConfiguration={"ManagedLoggingConfiguration":{"Enabled":false},"S3LoggingConfiguration":{"Enabled":true,"KmsKey":"<kms key arn>","LogLocation":"s3://<bucket>/spark-logs/"}}, SessionIdleTimeoutInMinutes=5).
3. Poll GetSessionStatus(SessionId=<id>) and read Status.State. On the real service it leaves CREATING and reads IDLE; the emulator reports CREATING on every poll.
4. With the session IDLE, GetSession(SessionId=<id>).MonitoringConfiguration.S3LoggingConfiguration.KmsKey equals the key passed at start; TerminateSession then leaves log objects under s3://<bucket>/spark-logs/. None of this is reachable on the emulator.
