Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: glue.python-shell-job-python-version-3-runs-on-python-3-9 glue.pinning-glue-version-stops-auto-upgrade-analysis glue.start-job-run-standard-worker-with-auto-scaling-rejected glue.job-run-past-its-timeout-override-ends-in-timeout
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue.python-shell-job-python-version-3-runs-on-python-3-9|_until#21|AssertionError|raise AssertionError(f"{what}: not reached within {budget_s:.0f}s, last {value!r}")
Issue-Key: glue.pinning-glue-version-stops-auto-upgrade-analysis|_poll#25|AssertionError|raise AssertionError(f"{what} not reached in {budget_s:.0f}s; last read {value!r}")
Issue-Key: glue.start-job-run-standard-worker-with-auto-scaling-rejected|_await_run#27|AssertionError|raise AssertionError(f"job run still {jr['JobRunState']!r} after {budget_s:.0f}s")
Issue-Key: glue.job-run-past-its-timeout-override-ends-in-timeout|_until_ended#19|AssertionError|raise AssertionError(f"run still {state!r} when the wait of {cap_s}s ran out")
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 48afc4ef46e72fbc4a97164c08eb596420982905

# Glue job runs never advance: a started run stays STARTING forever, and a run held past its Timeout override never ends in TIMEOUT (2 causes)

> _Note: this issue was identified against the code base at commit `48afc4ef46e72fbc4a97164c08eb596420982905`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartJobRun

## Description
Two net-new causes in the Glue job-run execution/state machine. The resolved issue 20261224T212911Z-glue-job-runs-never-reach-a-terminal-jobrunstate.md named these same four checks as its Cause 1 and is marked fixed, but the behaviour is unchanged in this replay, so the fix did not land for this surface; a resolved issue does not cover a failing check, which is why this is filed again. The still-open issues 20261029T185330Z-glue-job-runs-are-recorded-but-never-executed-e42472.md, 20261030T000623Z-glue-job-runs-never-execute-so-a-role.md, 20261209T082855Z-glue-4-net-new-causes-spark-job-runs.md and 20261225T184525Z-ec2-glue-glue-job-runs-started-with-a-network-connection.md describe the same engine gap for OTHER entry points (CloudFormation-deployed jobs, materialized-view flows, network-connection runs) and name none of the checks below, so those flows stay broken when those issues are closed.

Cause 1 of 2: a started job run never leaves JobRunState 'STARTING'. Failing check ids: glue.python-shell-job-python-version-3-runs-on-python-3-9, glue.pinning-glue-version-stops-auto-upgrade-analysis, glue.start-job-run-standard-worker-with-auto-scaling-rejected.
AWS: Smithy (services/service-com-amazonaws-glue-awsglue/smithy-model/com-amazonaws-glue-awsglue.json) binds StartJobRun (JobName @required NameString 1..255; WorkerType the WorkerType enum; NumberOfWorkers; Timeout @range min 1) returning JobRunId, and GetJobRun reports JobRun.JobRunState over the JobRunState enum [STARTING, RUNNING, STOPPING, STOPPED, SUCCEEDED, FAILED, TIMEOUT, ERROR, WAITING, EXPIRED]. Recorded behavior: a run that is admitted advances STARTING -> RUNNING -> a terminal member of that enum — a glueetl run whose script succeeds ends SUCCEEDED and reports back the WorkerType it was started with, and a pythonshell job whose Command.PythonVersion is '3' executes on Python 3.9 and writes its script's side effect to S3.
Emulator: StartJobRun mints a JobRunId and GetJobRun answers, but JobRunState stays 'STARTING' for the whole observation window and no script side effect is ever produced. The pythonshell check's last GetJobRun read was {'JobRunState': 'STARTING', 'JobMode': 'SCRIPT', 'MaxCapacity': 0.0625, 'ExecutionTime': 0, 'LogGroupName': '/aws-glue/python-jobs', 'DPUSeconds': 0.0}; the auto-scaling check reported "job run still 'STARTING'" for the accepted G.2X run; the pinned-version check reported "a terminal run state not reached ... last read 'STARTING'". The purely-local halves of these checks that run BEFORE the wait all pass — StartJobRun with WorkerType='Standard' against a job carrying --enable-auto-scaling is correctly refused InvalidInputException 'Worker type Standard not supported for autoScaling feature.', and GetJob correctly normalises Command.PythonVersion '3' to '3.9' — so only the execution/state machine is at fault.
Why: every client that starts a Glue job and waits for it (a GetJobRun poll, a glue:startJobRun.sync Step Functions task, a 'Glue Job State Change' EventBridge rule) blocks forever; no bookmark, output object or log stream is ever produced, and worker-type, GlueVersion and PythonVersion behaviour can never be observed downstream of the start.
Fix: the job-run execution/state machine behind the StartJobRun handler and the job-run state store GetJobRun/GetJobRuns read.
Traces: glue.python-shell-job-python-version-3-runs-on-python-3-9, glue.pinning-glue-version-stops-auto-upgrade-analysis, glue.start-job-run-standard-worker-with-auto-scaling-rejected.

Cause 2 of 2: a run that does reach RUNNING is never ended by its Timeout, so it never reaches JobRunState TIMEOUT. Failing check id: glue.job-run-past-its-timeout-override-ends-in-timeout.
AWS: Smithy models StartJobRun.Timeout (@range min 1, minutes) as a per-run override of the job's own Timeout, and JobRunState includes TIMEOUT. Recorded behavior: a run started with Timeout=<n> whose work is still executing after <n> minutes is terminated by Glue and reads back JobRunState 'TIMEOUT' with JobRun.Timeout equal to the <n> the start set (not the job's), CompletedOn - StartedOn >= 60*<n> seconds, the same state from GetJobRun and GetJobRuns, and GetJobRuns listing it newest-first ahead of the earlier released run. The released control run of the same job, started with no override, ends SUCCEEDED carrying the job's own Timeout.
Emulator: the control run does end SUCCEEDED, but the held run started with Timeout=1 was still 'RUNNING' when a full 480 s wait ran out — ten times its one-minute override — so no timeout is enforced and TIMEOUT is never produced. This is not a slow-start artefact: the budget here was the full 480 s, not a truncated one.
Why: a client relying on Timeout as its guard against a runaway job gets a run that never ends; cost controls, concurrency slots held by the run, and any alarm keyed on the TIMEOUT state are all defeated.
Fix: the timeout enforcement in the job-run state machine behind StartJobRun (the per-run Timeout override must be the deadline that drives the run to TIMEOUT), and the terminal-state write that GetJobRun/GetJobRuns read.
Traces: glue.job-run-past-its-timeout-override-ends-in-timeout.

## Evidence
Cause 1:
- glue.python-shell-job-python-version-3-runs-on-python-3-9 (mismatch): AssertionError 'the job run finishing: not reached ..., last {..., "JobRunState": "STARTING", "JobMode": "SCRIPT", "MaxCapacity": 0.0625, "ExecutionTime": 0, "LogGroupName": "/aws-glue/python-jobs", "DPUSeconds": 0.0}'. Expected: the run ends SUCCEEDED and the script's S3 report object reads '3.9'. The earlier assertion on GetJob's Command (('pythonshell','3.9')) passed.
- glue.start-job-run-standard-worker-with-auto-scaling-rejected (mismatch): AssertionError "job run still 'STARTING'". The preceding refusal assertion — ('InvalidInputException', 'Worker type Standard not supported for autoScaling feature.') — and the 'no run was created by the refused start' assertion both passed. Expected: the accepted G.2X run ends SUCCEEDED with WorkerType 'G.2X' and is the only run GetJobRuns lists.
- glue.pinning-glue-version-stops-auto-upgrade-analysis (mismatch): AssertionError "a terminal run state not reached ...; last read 'STARTING'". Expected: the GlueVersion='auto' run ends SUCCEEDED, after which the job carries AutoUpgradeMetadata.AnalysisId.

Cause 2:
- glue.job-run-past-its-timeout-override-ends-in-timeout (mismatch): AssertionError "run still 'RUNNING' when the wait of 480.0s ran out". The run was started with Timeout=1 (minute) against a job whose own Timeout is 10, holding its script for 600 s. Expected: JobRunState 'TIMEOUT', JobRun.Timeout = 1 (the start's override), CompletedOn - StartedOn >= 60 s, GetJobRun agreeing with GetJobRuns, and GetJobRuns listing the held run first. The control run of the same job (no override) did end SUCCEEDED with Timeout 10, so job creation, role assumption and the success path are fine.

All run ids, job names, bucket names and timestamps above are this run's generated values and are not part of the requirement; the requirement is the state progression and the terminal state itself.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral suite checks listed in trace_ids.
2. Cause 1 (minimal): create an IAM role trusting glue.amazonaws.com, upload a script to S3, glue.create_job(Name=j, Role=..., Command={'Name':'pythonshell','PythonVersion':'3','ScriptLocation':'s3://.../x.py'}, MaxCapacity=0.0625, Timeout=10), then run_id = glue.start_job_run(JobName=j)['JobRunId'] and poll glue.get_job_run(JobName=j, RunId=run_id)['JobRun']['JobRunState'] — it stays 'STARTING' indefinitely instead of reaching SUCCEEDED, and the script's S3 side effect never appears. The same holds for a glueetl job with WorkerType='G.2X'/NumberOfWorkers=2.
3. Cause 2: with the same job (Timeout=10) and a script that sleeps 600 s, call glue.start_job_run(JobName=j, Timeout=1, Arguments={'--hold_s':'600'}) and poll GetJobRun — after more than one minute the run is still 'RUNNING' and never reaches 'TIMEOUT'; a sibling run with no override does reach SUCCEEDED.
