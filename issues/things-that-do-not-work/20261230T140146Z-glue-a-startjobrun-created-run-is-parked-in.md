Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: glue.pinning-glue-version-stops-auto-upgrade-analysis glue.python-shell-job-python-version-3-runs-on-python-3-9 glue.start-job-run-standard-worker-with-auto-scaling-rejected
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue.pinning-glue-version-stops-auto-upgrade-analysis|_poll#25|AssertionError|raise AssertionError(f"{what} not reached in {budget_s:.0f}s; last read {value!r}")
Issue-Key: glue.python-shell-job-python-version-3-runs-on-python-3-9|_until#21|AssertionError|raise AssertionError(f"{what}: not reached within {budget_s:.0f}s, last {value!r}")
Issue-Key: glue.start-job-run-standard-worker-with-auto-scaling-rejected|_await_run#27|AssertionError|raise AssertionError(f"job run still {jr['JobRunState']!r} after {budget_s:.0f}s")
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 531802651ab7ee32ee8cdfbdfff5200bc48ecb4b

# glue: a StartJobRun-created run is parked in STARTING and never advances — GetJobRun reports no progress and no terminal JobRunState (3 checks)

> _Note: this issue was identified against the code base at commit `531802651ab7ee32ee8cdfbdfff5200bc48ecb4b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartJobRun

## Description
ONE net-new root cause in the Glue job-run lifecycle, grounded in three failing behavioral checks. None of the three was marked ALREADY FILED or OWNED by the replay, so no open issue carries their replay keys.

Cause 1 of 1: a run created by StartJobRun is left parked in JobRunState STARTING — the run record is never advanced, so GetJobRun never reports RUNNING and never reports any terminal state (failing checks: glue.pinning-glue-version-stops-auto-upgrade-analysis, glue.python-shell-job-python-version-3-runs-on-python-3-9, glue.start-job-run-standard-worker-with-auto-scaling-rejected).

AWS: Smithy binds StartJobRun(JobName required) -> StartJobRunResponse.JobRunId and GetJobRun(JobName, RunId) -> JobRun, whose JobRunState targets com.amazonaws.glue#JobRunState, the enum STARTING | RUNNING | STOPPING | STOPPED | SUCCEEDED | FAILED | TIMEOUT | ERROR | WAITING | EXPIRED. AWS admits STARTING only as the brief provisioning phase of a live run: the run then moves to RUNNING and reaches a terminal state, and JobRun.LastModifiedOn, ExecutionTime and (on completion) CompletedOn advance with it. The three recordings pin that progression — a glueetl run on a readable S3 script (GlueVersion 4.0, WorkerType G.1X/G.2X) and a pythonshell run (MaxCapacity 0.0625, PythonVersion 3) each reach JobRunState SUCCEEDED within the job's own Timeout, and the pythonshell script's S3 side effect (the interpreter version it writes) is readable afterwards. The run-state vocabulary beyond the enum is documented behavior only (https://docs.aws.amazon.com/glue/latest/dg/aws-glue-api-jobs-runs.html).

Emulator: StartJobRun returns a JobRunId, but every subsequent GetJobRun of that run reads JobRunState 'STARTING' with no progress recorded at all — in glue.python-shell-job-python-version-3-runs-on-python-3-9 the JobRun read back is {'JobRunState': 'STARTING', 'Attempt': 0, 'ExecutionTime': 0, 'DPUSeconds': 0.0, 'StartedOn': T, 'LastModifiedOn': T} with LastModifiedOn equal to StartedOn, i.e. the record has not been touched since it was minted. The run therefore produces no script side effect and no terminal verdict. Note on grounding: in all three checks the wait for a terminal state was entered with its wall-clock budget already spent (the reported budgets are negative: -70 s, -130 s, -190 s), so the replay evidence is one GetJobRun read per check showing an untouched STARTING record rather than a long poll; the positive legs of these checks (a SUCCEEDED run, the script's S3 report, the run's WorkerType read-back, GetJobRuns listing exactly the accepted run) are consequently unreachable on this emulator. The parts of these checks that do not depend on the run advancing passed: StartJobRun(WorkerType='Standard') under --enable-auto-scaling is correctly refused with InvalidInputException / 'Worker type Standard not supported for autoScaling feature.' and leaves no run behind, and GetJob reads a command created with PythonVersion '3' back as PythonVersion '3.9'.

Why: a client that starts a Glue job and waits for a terminal JobRunState — every orchestrator, workflow trigger, CI gate and the AWS CLI's own waiters — blocks forever on a run that AWS completes, cannot distinguish a provisioning run from a dead one, and never observes the script's effects. Everything keyed off run completion (job bookmarks, Glue Job State Change events, the auto-upgrade analysis a completed 'auto' run opens, downstream catalog state) is unreachable.

Fix: the job-run state machine behind StartJobRun / GetJobRun / GetJobRuns — the minted run must leave STARTING, be executed, and settle into a terminal JobRunState with LastModifiedOn / ExecutionTime / CompletedOn advanced, for both glueetl and pythonshell commands.

Related, but NOT covering this: open issues 20261025T000830Z-glue-job-runs-are-recorded-but-never-executed.md, 20261029T185330Z-glue-job-runs-are-recorded-but-never-executed-e42472.md and 20261209T082855Z-glue-4-net-new-causes-spark-job-runs.md describe runs that settle FAILED with an emulator-authored ErrorMessage, and 20261230T120642Z-glue-2-net-new-causes-a-job-run.md describes a run that stays RUNNING past its Timeout; 20261225T184525Z-ec2-glue-glue-job-runs-started-with-a-network-connection.md describes STARTING-forever only for runs on a network connection. None of them carries the three check ids above (the replay marked none of these failures owned), so these three stay broken if only those are closed.

Traces: glue.pinning-glue-version-stops-auto-upgrade-analysis, glue.python-shell-job-python-version-3-runs-on-python-3-9, glue.start-job-run-standard-worker-with-auto-scaling-rejected. (Job names, bucket names, run ids, role ARNs and timestamps in the evidence are this run's generated values; the requirement is the state progression, not those values.)

## Evidence
glue.python-shell-job-python-version-3-runs-on-python-3-9, verdict=mismatch. After CreateJob(Command={'Name':'pythonshell','PythonVersion':'3','ScriptLocation':'s3://<bucket>/code/report_version.py'}, MaxCapacity=0.0625, MaxRetries=0, Timeout=10) — whose GetJob read-back of PythonVersion '3.9' passed — StartJobRun returned a JobRunId and GetJobRun read: {'Id': 'jr_<id>', 'Attempt': 0, 'JobName': '<job>', 'JobMode': 'SCRIPT', 'JobRunQueuingEnabled': False, 'StartedOn': <T>, 'LastModifiedOn': <T, equal to StartedOn>, 'JobRunState': 'STARTING', 'PredecessorRuns': [], 'AllocatedCapacity': 0, 'ExecutionTime': 0, 'Timeout': 10, 'MaxCapacity': 0.0625, 'LogGroupName': '/aws-glue/python-jobs', 'GlueVersion': '6.0', 'DPUSeconds': 0.0}. AssertionError: "the job run finishing: not reached within -70s, last {...'JobRunState': 'STARTING'...}". Expected: a terminal JobRunState of SUCCEEDED and the script's report object 's3://<bucket>/report/interpreter.txt' holding '3.9'.

glue.start-job-run-standard-worker-with-auto-scaling-rejected, verdict=mismatch. The negative leg passed: on a glueetl job (GlueVersion 4.0, WorkerType G.1X, NumberOfWorkers 2, DefaultArguments {'--enable-auto-scaling':'true'}), start_job_run(WorkerType='Standard', NumberOfWorkers=2) was refused with ('InvalidInputException', 'Worker type Standard not supported for autoScaling feature.') and left no run. The accepted override then stalled: start_job_run(WorkerType='G.2X', NumberOfWorkers=2) -> AssertionError "job run still 'STARTING' after -130s". Expected JobRunState 'SUCCEEDED' with JobRun.WorkerType 'G.2X' and GetJobRuns listing exactly that one run.

glue.pinning-glue-version-stops-auto-upgrade-analysis, verdict=mismatch. A glueetl job (GlueVersion 4.0 then UpdateJob to 'auto', WorkerType G.1X, NumberOfWorkers 2, Timeout 10) was started; AssertionError "a terminal run state not reached in -190s; last read 'STARTING'". Expected the run to end SUCCEEDED, after which GetJob reports AutoUpgradeMetadata with an AnalysisId and GetJobUpgradeAnalysis a non-STOPPED analysis.

Common shape across all three: the only JobRunState ever observed for a started run is 'STARTING', with ExecutionTime 0 and LastModifiedOn == StartedOn; no RUNNING, no terminal state, no CompletedOn, no ErrorMessage.

## Steps to Reproduce
1. Build and boot the emulator, then replay the behavioral checks listed in trace_ids (run_behavioral_suite).
2. Create an S3 bucket and put a small script in it; create a role trusting glue.amazonaws.com that can read the script and write the Glue log groups.
3. pythonshell path: glue.create_job(Name=J, Role=R, Command={'Name':'pythonshell','PythonVersion':'3','ScriptLocation':'s3://<bucket>/code/report_version.py'}, MaxCapacity=0.0625, MaxRetries=0, Timeout=10); glue.start_job_run(JobName=J); then poll glue.get_job_run(JobName=J, RunId=<id>) — AWS moves the run out of STARTING and settles it SUCCEEDED, with the script's S3 object written; the emulator returns JobRunState 'STARTING' with ExecutionTime 0 and LastModifiedOn == StartedOn on every read and never advances.
4. glueetl path: glue.create_job(Name=J2, Role=R, Command={'Name':'glueetl','PythonVersion':'3','ScriptLocation':'s3://<bucket>/jobs/squares.py'}, GlueVersion='4.0', WorkerType='G.1X', NumberOfWorkers=2, Timeout=10, MaxRetries=0, DefaultArguments={'--enable-auto-scaling':'true'}); glue.start_job_run(JobName=J2, WorkerType='G.2X', NumberOfWorkers=2) and poll glue.get_job_run — expect a terminal 'SUCCEEDED' with JobRun.WorkerType 'G.2X'; the emulator stays 'STARTING'.
5. Confirm glue.get_job_runs(JobName=...) agrees with the run's state once it does advance.
