Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: glue.job-run-past-its-timeout-override-ends-in-timeout glue.test-connection-rejects-incomplete-jdbc-properties
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue.job-run-past-its-timeout-override-ends-in-timeout|_until_ended#19|AssertionError|raise AssertionError(f"run still {state!r} when the wait of {cap_s}s ran out")
Issue-Key: glue.test-connection-rejects-incomplete-jdbc-properties|run#3|AssertionError|assert code1 == "ValidationException", f"an inline JDBC TestConnectionInput gave {code1!r}"
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: f289a80ed5f039d9999a7586e109ce51ffa08f95

# glue: 2 net-new causes — a job run held past its StartJobRun Timeout never ends in TIMEOUT, and TestConnection refuses an inline JDBC input with the wrong error class

> _Note: this issue was identified against the code base at commit `f289a80ed5f039d9999a7586e109ce51ffa08f95`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartJobRun

## Description
TWO net-new root causes in the Glue (sdkId glue, com.amazonaws.glue#AWSGlue) job-run and connection surfaces. Neither failing check was marked ALREADY FILED or OWNED by the replay. Both causes must be closed before this issue is submitted.

Cause 1 of 2 — the Timeout a StartJobRun sets is recorded but never enforced: the run stays RUNNING forever instead of ending in TIMEOUT (check: glue.job-run-past-its-timeout-override-ends-in-timeout).
AWS: Smithy binds StartJobRun.Timeout to com.amazonaws.glue#Timeout, an integer @range min 1, expressed in minutes, and JobRunState enumerates STARTING, RUNNING, STOPPING, STOPPED, SUCCEEDED, FAILED, TIMEOUT, ERROR, WAITING, EXPIRED. AWS documents (https://docs.aws.amazon.com/glue/latest/dg/aws-glue-api-jobs-runs.html) that a run exceeding its timeout is terminated and enters TIMEOUT; the run-level Timeout overrides the job's own. Recorded behavior: a pythonshell run started with Timeout=1 whose script sleeps far longer reaches JobRunState TIMEOUT, GetJobRun and GetJobRuns agree on that state, the run's JobRun.Timeout reads back as the override (1) and not the job's value (10), CompletedOn - StartedOn is at least the 60 seconds the override allows, and GetJobRuns lists that run first (newest first) with the earlier released run behind it.
Emulator: the control run of the same job succeeds and carries the job's Timeout, so runs do progress; but the held run is still reported RUNNING after 480 s of polling GetJobRuns — it never transitions to TIMEOUT at all, so no terminal state, no CompletedOn and no ErrorMessage ever appear. The per-run Timeout is stored (it is echoed on the record) but nothing in the run's lifecycle consumes it.
Why: a client that starts a bounded run and waits for a terminal JobRunState — every orchestrator, every workflow step, every CI gate — blocks indefinitely instead of seeing TIMEOUT, and cannot tell a run that overran its bound from one that is legitimately still working. Retry-on-TIMEOUT and alert-on-TIMEOUT paths are unreachable.
Fix: the job-run state machine behind StartJobRun / GetJobRun / GetJobRuns — the run's effective timeout (the StartJobRun override when present, else the job's Timeout) must terminate the run into JobRunState TIMEOUT once elapsed.
Traces: glue.job-run-past-its-timeout-override-ends-in-timeout.

Cause 2 of 2 — TestConnection collapses the "connection type not supported at all" refusal onto the field-validation error class (check: glue.test-connection-rejects-incomplete-jdbc-properties).
AWS: recorded behavior only for the code — Smithy binds TestConnection to AccessDeniedException, ConflictException, EntityNotFoundException, FederationSourceException, GlueEncryptionException, InternalServiceException, InvalidInputException, OperationTimeoutException and ResourceNumberLimitExceededException, and does NOT model ValidationException; the recording nevertheless shows AWS answering an inline TestConnectionInput whose ConnectionType is JDBC with HTTP 400, code `ValidationException` and message `TestConnection is only supported for the Unified Connections` — wholly fixed text, no variable parts. The neighbouring case pins the contrast: an inline SALESFORCE TestConnectionInput with AuthenticationConfiguration.AuthenticationType=OAUTH2 and no OAuth2Properties is refused with code `InvalidInputException` and message `[AuthenticationConfiguration.OAuth2Properties is required for OAUTH2 AuthenticationType.]` (fixed bracketed form, variable part the dotted member path). The two refusals must carry DIFFERENT codes.
Emulator: the JDBC case is refused with code `InvalidInputException`, i.e. the same code as the field-level SALESFORCE refusal, so the check's "these two codes differ" contract cannot hold.
Why: a client distinguishes "TestConnection does not support this connection type, stop" from "this type is supported but your input is incomplete, fix the properties and retry" by the error code. With one code for both, the unsupported-type case is read as a fixable input error and the caller retries forever against an operation that will never accept a JDBC inline input.
Fix: the TestConnection handler's connection-type gate — the non-unified-type refusal must be raised as ValidationException with AWS's sentence, ahead of and distinct from the per-type property validation.
Related, but NOT covering this: open issues 20261230T100120Z-glue-testconnection-refuses-a-non-unified-connection-type.md and 20261222T175235Z-ec2-glue-testconnection-on-a-network-connection-placed.md describe the same refusal class, but neither carries this check's replay key (the replay did not mark this failure owned), so this failure stays broken if only those are closed.
Traces: glue.test-connection-rejects-incomplete-jdbc-properties.

(Job names, bucket names, run ids and role ARNs quoted in the evidence are this run's generated values; the requirement is the state transition and the fixed error text, not those values.)

## Evidence
Cause 1 — glue.job-run-past-its-timeout-override-ends-in-timeout, verdict=mismatch. A pythonshell job (MaxCapacity 0.0625, MaxRetries 0, job Timeout=10, MaxConcurrentRuns 3) whose script sleeps for --hold_s seconds was created; the control run with --hold_s=0 ended SUCCEEDED carrying Timeout=10 (both assertions passed). The held run was then started with Timeout=1 and --hold_s=600 and polled through GetJobRuns for 480 s: AssertionError "run still 'RUNNING' when the wait of 480.0s ran out" — the recorded run ends JobRunState 'TIMEOUT' with Timeout=1 and CompletedOn-StartedOn >= 60 s. The failure is at the terminal-state wait, after the positive control proved runs do reach SUCCEEDED on this emulator, so this is timeout enforcement specifically and not a dead run lifecycle.

Cause 2 — glue.test-connection-rejects-incomplete-jdbc-properties, verdict=mismatch. glue.test_connection(TestConnectionInput={'ConnectionType': 'JDBC', 'ConnectionProperties': {'JDBC_CONNECTION_URL': 'jdbc:mysql://198.51.100.10:3306/exampledb', 'USERNAME': 'example-user', 'PASSWORD': 'example-password'}}) was refused with code 'InvalidInputException'; the recording gives code 'ValidationException' with message 'TestConnection is only supported for the Unified Connections'. AssertionError at check line 39: "an inline JDBC TestConnectionInput gave 'InvalidInputException'". The check goes on to require the SALESFORCE/OAUTH2 refusal to be ('InvalidInputException', '[AuthenticationConfiguration.OAuth2Properties is required for OAUTH2 AuthenticationType.]') and the two codes to differ.

## Steps to Reproduce
1. Boot the emulator and replay the behavioral checks listed in trace_ids.
2. Cause 1: create an S3 bucket holding a script that sleeps for its --hold_s argument; create a Glue-assumable role that can read it; glue.create_job(Name=J, Role=..., MaxCapacity=0.0625, MaxRetries=0, Timeout=10, Command={'Name':'pythonshell','PythonVersion':'3.9','ScriptLocation':'s3://<bucket>/hold.py'}). Start a control run with Arguments={'--hold_s':'0'} and confirm it reaches SUCCEEDED with Timeout=10. Then glue.start_job_run(JobName=J, Timeout=1, Arguments={'--hold_s':'600'}) and poll glue.get_job_run / glue.get_job_runs: within a few minutes AWS reports JobRunState 'TIMEOUT' with JobRun['Timeout']==1 and CompletedOn-StartedOn >= 60 s; the emulator reports 'RUNNING' indefinitely (still RUNNING after 480 s).
3. Cause 2: glue.test_connection(TestConnectionInput={'ConnectionType':'JDBC','ConnectionProperties':{'JDBC_CONNECTION_URL':'jdbc:mysql://198.51.100.10:3306/exampledb','USERNAME':'u','PASSWORD':'p'}}) and read Error.Code/Error.Message — expect ValidationException / 'TestConnection is only supported for the Unified Connections', the emulator gives InvalidInputException.
4. Then glue.test_connection(TestConnectionInput={'ConnectionType':'SALESFORCE','ConnectionProperties':{},'AuthenticationConfiguration':{'AuthenticationType':'OAUTH2'}}) and confirm it is InvalidInputException / '[AuthenticationConfiguration.OAuth2Properties is required for OAUTH2 AuthenticationType.]' — the two codes must differ.
