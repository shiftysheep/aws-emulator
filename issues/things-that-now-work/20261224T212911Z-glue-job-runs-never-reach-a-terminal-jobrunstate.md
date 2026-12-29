Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: glue.python-shell-job-python-version-3-runs-on-python-3-9 glue.job-run-past-its-timeout-override-ends-in-timeout glue.queued-job-run-waits-for-the-running-one-instead-of-being-refused glue.start-job-run-standard-worker-with-auto-scaling-rejected glue.pinning-glue-version-stops-auto-upgrade-analysis glue.start-job-upgrade-analysis-consent-outside-enum-rejected glue.start-job-upgrade-analysis-consent-without-analysis-id-rejected glue.stop-upgrade-analysis-named-under-another-job-rejected glue.deleting-a-job-stops-its-upgrade-analysis glue.reenabling-auto-upgrade-starts-a-new-analysis-after-stop
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue.python-shell-job-python-version-3-runs-on-python-3-9|_until#21|AssertionError|raise AssertionError(f"{what}: not reached within {budget_s:.0f}s, last {value!r}")
Issue-Key: glue.job-run-past-its-timeout-override-ends-in-timeout|_until_ended#19|AssertionError|raise AssertionError(f"run still {state!r} when the wait of {cap_s}s ran out")
Issue-Key: glue.queued-job-run-waits-for-the-running-one-instead-of-being-refused|_ended#24|AssertionError|raise AssertionError(f"run still {record['JobRunState']!r} after {cap_s}s")
Issue-Key: glue.start-job-run-standard-worker-with-auto-scaling-rejected|_await_run#27|AssertionError|raise AssertionError(f"job run still {jr['JobRunState']!r} after {budget_s:.0f}s")
Issue-Key: glue.pinning-glue-version-stops-auto-upgrade-analysis|_poll#25|AssertionError|raise AssertionError(f"{what} not reached in {budget_s:.0f}s; last read {value!r}")
Issue-Key: glue.start-job-upgrade-analysis-consent-outside-enum-rejected|run#30|AssertionError|assert got == state_refusal, f"the legal consent {value!r} drew {got!r}"
Issue-Key: glue.start-job-upgrade-analysis-consent-without-analysis-id-rejected|run#31|AssertionError|assert got == ("ValidationException",
Issue-Key: glue.stop-upgrade-analysis-named-under-another-job-rejected|run#28|AssertionError|assert message == "AnalysisId for job name is not found", f"refusal message was {message!r}"
Issue-Key: glue|GetJobUpgradeAnalysis|EntityNotFoundException
Issue-Key: glue.reenabling-auto-upgrade-starts-a-new-analysis-after-stop|run#39|KeyError|assert job_view["AutoUpgradeMetadata"]["AnalysisId"] == first, "the job no longer names the stopped analysis"
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 9fcd9cbf746fcdc67ea042f0938d3499112265c9

# Glue job runs never reach a terminal JobRunState, and the job upgrade-analysis surface diverges: consent/stop refusal messages are emulator-authored, DeleteJob discards the analysis, and GetJob drops AutoUpgradeMetadata after a stop (5 causes)

> _Note: this issue was identified against the code base at commit `9fcd9cbf746fcdc67ea042f0938d3499112265c9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartJobRun

## Description
Five net-new root causes in the Glue job-execution and job-upgrade-analysis surface.

Cause 1 of 5 — a started job run never leaves STARTING/RUNNING, so no run ever reaches a terminal JobRunState.
AWS: Smithy binds StartJobRun (JobName @required, WorkerType enum, NumberOfWorkers, Timeout @range min 1) returning JobRunId, and GetJobRun reports JobRun.JobRunState over the modeled JobRunState enum; a run that executes advances through STARTING -> RUNNING -> one of SUCCEEDED / FAILED / TIMEOUT / STOPPED / ERROR. The recordings here pin the terminal outcomes: a glueetl run whose script succeeds ends SUCCEEDED and reports back the WorkerType it was started with; a run whose Timeout override (Timeout=1 minute, below the job's own 10) elapses ends TIMEOUT; a second run started while the first is RUNNING on a job with JobRunQueuingEnabled waits and then runs rather than being refused ConcurrentRunsExceededException; a pythonshell job declaring Command.PythonVersion='3' executes on Python 3.9 and writes its script's side effect to S3.
Emulator: the run is recorded and GetJobRun answers, but JobRunState stays 'STARTING' (python-shell, pinned-GlueVersion and Standard-worker/auto-scaling checks) or 'RUNNING' (timeout-override and queuing checks) until the check's wait budget is exhausted — 480 s and 600 s in the two checks that got a full budget, so this is not a slow-start artefact. No script side effect is produced. The refusal halves of these checks that run BEFORE the wait do pass (e.g. StartJobRun with WorkerType='Standard' on a job carrying --enable-auto-scaling is correctly refused InvalidInputException 'Worker type Standard not supported for autoScaling feature.'), so only the execution/state machine is at fault.
Why: every client that starts a Glue job and waits for it (the GetJobRun poll, the glue:startJobRun.sync Step Functions task, the Glue Job State Change EventBridge rule) blocks forever; a job's timeout, queuing and worker-type behaviour can never be observed, and a bookmark or output artefact is never produced.
Fix: the job-run execution/state machine behind the StartJobRun handler and the job-run state store that GetJobRun/GetJobRuns read. Several OPEN issues describe this same engine gap for other entry points — 20261025T000830Z-glue-job-runs-are-recorded-but-never-executed.md, 20261029T185330Z-glue-job-runs-are-recorded-but-never-executed-e42472.md and 20261025T072821Z-glue-job-runs-are-terminated-failed-without-executing.md — none of them names these five checks, which the suite reports unowned, so these flows stay broken when those are closed. Note the behaviour has two faces here: three runs never leave STARTING, two reach RUNNING and never end.
Traces: glue.python-shell-job-python-version-3-runs-on-python-3-9, glue.job-run-past-its-timeout-override-ends-in-timeout, glue.queued-job-run-waits-for-the-running-one-instead-of-being-refused, glue.start-job-run-standard-worker-with-auto-scaling-rejected, glue.pinning-glue-version-stops-auto-upgrade-analysis.

Cause 2 of 5 — StartJobUpgradeAnalysis recording a consent against an analysis that is not awaiting consent is refused with an emulator-authored sentence.
AWS: Smithy binds StartJobUpgradeAnalysis (jobName @required, analysisId @pattern ^ja-[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$, upgradeConsent an UpgradeConsent enum) to ValidationException among its errors. The recording pins the state refusal to HTTP 400 ValidationException with the message 'Cannot record upgrade consent for analysis <analysisId>: it is not awaiting consent (current status: <status>).' — the fixed text is 'Cannot record upgrade consent for analysis ', ': it is not awaiting consent (current status: ', ').'; the variable parts are the analysisId from the request and the analysis's current status from the emulator's state (OBSERVING in these recordings).
Emulator: ValidationException with the message 'The analysis must be in WAITING_FOR_CONSENT status.' — different fixed text, and it names neither the analysis nor its actual status. The surrounding assertions pass: a consent value outside the UpgradeConsent enum ('DEFER', 'approve') is refused correctly, and so are the pairing refusals InvalidInputException 'AnalysisId is required when UpgradeConsent is provided.' and 'UpgradeConsent is required when AnalysisId is provided.'
Why: an operator or client reading the refusal cannot tell WHICH analysis was refused or what status blocked it, and code matching AWS's sentence does not match.
Fix: the StartJobUpgradeAnalysis handler's consent state check (message formatting).
Traces: glue.start-job-upgrade-analysis-consent-outside-enum-rejected, glue.start-job-upgrade-analysis-consent-without-analysis-id-rejected.

Cause 3 of 5 — StopJobUpgradeAnalysis for an analysisId that belongs to a DIFFERENT job is refused with a request-derived sentence instead of AWS's fixed one.
AWS: Smithy binds StopJobUpgradeAnalysis (jobName @required, analysisId @required) to EntityNotFoundException. The recording pins that refusal to HTTP 400 EntityNotFoundException with the message exactly 'AnalysisId for job name is not found' — entirely fixed text, with NO variable part: neither the job name nor the analysis id appears, and there is no terminal period.
Emulator: the code is right (EntityNotFoundException) but the message is 'Job <jobName> has no upgrade analysis with id <analysisId>', i.e. emulator-authored text with the request's job name and analysis id spliced in.
Why: a client matching AWS's fixed sentence never matches, and the emulator discloses the pairing (which job the caller asked about) that AWS deliberately withholds.
Fix: the StopJobUpgradeAnalysis handler's not-found refusal path.
Traces: glue.stop-upgrade-analysis-named-under-another-job-rejected.

Cause 4 of 5 — DeleteJob discards the job's upgrade analysis instead of stopping it and leaving it readable.
AWS: Smithy declares GetJobUpgradeAnalysis (jobName @required, analysisId @required) readonly, returning jobName, analysisId, status (a required Status enum) and targetVersion (required). The recording pins that deleting a job whose GlueVersion is 'auto' STOPS its analysis but does not remove it: after DeleteJob the analysis keeps reading back under the same jobName and analysisId with status STOPPED, and creating a new job under the same name opens a NEW analysis id while the deleted job's analysis still reads STOPPED.
Emulator: after DeleteJob, GetJobUpgradeAnalysis(jobName=<name>, analysisId=<the analysis the job itself reported>) raises EntityNotFoundException 'Job <name> has no upgrade analysis with id <id>' — the analysis is gone, not stopped. (That message is itself the Cause 3 wording on the GetJobUpgradeAnalysis path.)
Why: a client cannot audit what happened to an in-flight upgrade analysis after the job is deleted, and cannot distinguish 'stopped by the delete' from 'never existed'.
Fix: the DeleteJob handler's cascade over auto-upgrade analyses, and the upgrade-analysis state store the GetJobUpgradeAnalysis handler reads.
Traces: glue.deleting-a-job-stops-its-upgrade-analysis.

Cause 5 of 5 — after StopJobUpgradeAnalysis, GetJob drops the Job.AutoUpgradeMetadata member entirely.
AWS: GetJob returns the Job shape, which carries AutoUpgradeMetadata for a job whose GlueVersion is 'auto'. The recording pins that a stop does not clear it: once the analysis is STOPPED, GetJob still reports AutoUpgradeMetadata.AnalysisId = the stopped analysis's id and AutoUpgradeMetadata.Status = 'STOPPED', and Job.GlueVersion stays 'auto'.
Emulator: GetJob(JobName=<job>)['Job'] has NO 'AutoUpgradeMetadata' key at all after StopJobUpgradeAnalysis (the check raises KeyError: 'AutoUpgradeMetadata'). The member IS present earlier in the same run, while the analysis is OBSERVING, so it is specifically dropped by the stop.
Why: a client reading the job to learn the fate of its upgrade analysis loses the pointer to it entirely, and cannot tell a stopped analysis from a job that was never switched to 'auto'. The OPEN issue 20261209T190429Z-glue-job-run-bookmark-source-control-and-upgrade.md reports omitted upgrade-analysis read fields but does not name this check or the post-stop case.
Fix: the StopJobUpgradeAnalysis handler's write to the job record, and the Job serializer in the GetJob handler.
Traces: glue.reenabling-auto-upgrade-starts-a-new-analysis-after-stop.

## Evidence
Cause 1:
- glue.job-run-past-its-timeout-override-ends-in-timeout — "run still 'RUNNING' when the wait of 480.0s ran out" (expected TIMEOUT).
- glue.queued-job-run-waits-for-the-running-one-instead-of-being-refused — "run still 'RUNNING' after 600.0s".
- glue.python-shell-job-python-version-3-runs-on-python-3-9 — last GetJobRun read {'JobRunState': 'STARTING', 'JobMode': 'SCRIPT', 'MaxCapacity': 0.0625, 'LogGroupName': '/aws-glue/python-jobs', 'ExecutionTime': 0, ...}; the run never finishes and never writes its report object.
- glue.start-job-run-standard-worker-with-auto-scaling-rejected — the InvalidInputException 'Worker type Standard not supported for autoScaling feature.' refusal passed; the following accepted G.2X run was "still 'STARTING'" (expected SUCCEEDED with WorkerType G.2X).
- glue.pinning-glue-version-stops-auto-upgrade-analysis — "a terminal run state not reached; last read 'STARTING'".

Cause 2: glue.start-job-upgrade-analysis-consent-outside-enum-rejected — "the legal consent 'APPROVE' drew ('ValidationException', 'The analysis must be in WAITING_FOR_CONSENT status.')"; expected ('ValidationException', 'Cannot record upgrade consent for analysis <analysisId>: it is not awaiting consent (current status: OBSERVING).'). glue.start-job-upgrade-analysis-consent-without-analysis-id-rejected — "the complete pair drew ('ValidationException', 'The analysis must be in WAITING_FOR_CONSENT status.')" against the same expected sentence.

Cause 3: glue.stop-upgrade-analysis-named-under-another-job-rejected — "refusal message was 'Job sim2real-behav-glue-stp-b-dcbb44ec16f0 has no upgrade analysis with id ja-2ff2a0c9-cb2f-4205-b9d7-65693a6db611'"; expected the fixed sentence 'AnalysisId for job name is not found'. The error code EntityNotFoundException matched.

Cause 4: glue.deleting-a-job-stops-its-upgrade-analysis — after DeleteJob, GetJobUpgradeAnalysis raised botocore.errorfactory.EntityNotFoundException: "Job sim2real-behav-glue-del-75297bcf2b2d has no upgrade analysis with id ja-b7dbb9fa-f803-48ed-8d19-39c4c58fb6e0"; the recording has it reading back with status STOPPED under the same jobName/analysisId.

Cause 5: glue.reenabling-auto-upgrade-starts-a-new-analysis-after-stop — KeyError: 'AutoUpgradeMetadata' on glue.get_job(JobName=job)['Job'] immediately after StopJobUpgradeAnalysis; the same member was present with Status 'OBSERVING' and SourceVersion '4.0' earlier in the run.

## Steps to Reproduce
Boot the emulator and replay the behavioral suite checks listed in trace_ids.
Cause 1: create a glueetl or pythonshell job with a ScriptLocation in S3 and a role trusting glue.amazonaws.com, StartJobRun, then poll GetJobRun(JobName, RunId)['JobRun']['JobRunState'] — it stays STARTING (pythonshell / pinned-version / worker-type checks) or RUNNING (timeout-override and queuing checks) indefinitely instead of reaching SUCCEEDED / TIMEOUT.
Cause 2: CreateJob with GlueVersion='4.0', UpdateJob with JobUpdate GlueVersion='auto', read the AnalysisId from GetJob(...)['Job']['AutoUpgradeMetadata'], then call start_job_upgrade_analysis(jobName=job, analysisId=<id>, upgradeConsent='APPROVE') while the analysis is OBSERVING and read Error.Message.
Cause 3: open an analysis on job A as above, create job B pinned to 4.0, then stop_job_upgrade_analysis(jobName=B, analysisId=<A's analysis>) and read Error.Message.
Cause 4: open an analysis on a job, delete_job(JobName=job), then get_job_upgrade_analysis(jobName=job, analysisId=<id>) — it is refused EntityNotFoundException instead of reading status STOPPED.
Cause 5: open an analysis, stop_job_upgrade_analysis, then get_job(JobName=job)['Job'] — the AutoUpgradeMetadata member is absent instead of reporting AnalysisId=<the stopped id> and Status='STOPPED'.
