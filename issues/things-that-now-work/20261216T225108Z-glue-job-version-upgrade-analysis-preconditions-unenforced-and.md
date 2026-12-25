Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: glue.auto-version-on-python-shell-job-rejected glue.auto-version-without-a-retry-rejected glue.update-job-auto-version-without-retries-rejected glue.update-job-to-auto-with-zero-max-retries-rejected glue.deleting-a-job-stops-its-upgrade-analysis glue.job-auto-upgrade-metadata-present-only-while-version-auto glue.pinning-a-release-ends-the-observing-upgrade-analysis glue.pinning-glue-version-stops-auto-upgrade-analysis glue.start-job-upgrade-analysis-consent-outside-enum-rejected glue.start-job-upgrade-analysis-consent-without-analysis-id-rejected glue.job-created-on-auto-version-runs-on-a-pinned-release glue.update-job-without-glue-version-keeps-the-stored-runtime-for-the-next-run glue.python-shell-job-imports-wheels-listed-in-extra-py-files glue.python-shell-run-argument-extra-py-files-replaces-job-default glue.python-shell-job-python-version-3-runs-on-python-3-9 glue.queued-job-run-waits-for-the-running-one-instead-of-being-refused glue.start-job-run-timeout-beyond-seven-days-held-to-seven-days glue.job-run-past-its-timeout-override-ends-in-timeout glue.start-job-run-standard-worker-with-auto-scaling-rejected
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue.auto-version-on-python-shell-job-rejected|_refusal#27|AssertionError|raise AssertionError(f"expected a refusal, but the call answered {got!r}")
Issue-Key: glue.auto-version-without-a-retry-rejected|_refusal#21|AssertionError|raise AssertionError(f"expected a refusal, but the call answered {got!r}")
Issue-Key: glue.update-job-auto-version-without-retries-rejected|_refused#26|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {answer!r}")
Issue-Key: glue.update-job-to-auto-with-zero-max-retries-rejected|_refusal_of#22|AssertionError|raise AssertionError(f"the update was expected to be refused but returned {answer!r}")
Issue-Key: glue.deleting-a-job-stops-its-upgrade-analysis|_until#23|AssertionError|raise AssertionError(f"{what} did not happen within {budget:.0f}s; last read {value!r}")
Issue-Key: glue.job-auto-upgrade-metadata-present-only-while-version-auto|_poll#26|AssertionError|raise AssertionError(f"{what} did not hold before the deadline; last read {value!r}")
Issue-Key: glue.pinning-a-release-ends-the-observing-upgrade-analysis|_until#23|AssertionError|raise AssertionError(f"{what} did not happen within {budget:.0f}s; last read {value!r}")
Issue-Key: glue.pinning-glue-version-stops-auto-upgrade-analysis|_poll#25|AssertionError|raise AssertionError(f"{what} not reached in {budget_s:.0f}s; last read {value!r}")
Issue-Key: glue.start-job-upgrade-analysis-consent-outside-enum-rejected|_observing_analysis#24|AssertionError|raise AssertionError(f"the job switched to auto named no upgrade analysis in {budget:.0f}s: {meta!r}")
Issue-Key: glue.start-job-upgrade-analysis-consent-without-analysis-id-rejected|_wait_analysis_id#24|AssertionError|raise AssertionError(f"no upgrade analysis was named on the auto job within {budget:.0f}s: {meta!r}")
Issue-Key: glue.job-created-on-auto-version-runs-on-a-pinned-release|run#34|AssertionError|assert finished["JobRunState"] == "SUCCEEDED", (
Issue-Key: glue.update-job-without-glue-version-keeps-the-stored-runtime-for-the-next-run|_run_once#15|AssertionError|assert run["JobRunState"] == "SUCCEEDED", (
Issue-Key: glue.python-shell-job-imports-wheels-listed-in-extra-py-files|run#42|AssertionError|assert job_run["JobRunState"] == "SUCCEEDED", (
Issue-Key: glue.python-shell-run-argument-extra-py-files-replaces-job-default|run#31|AssertionError|assert overridden["JobRunState"] == "SUCCEEDED", (
Issue-Key: glue.python-shell-job-python-version-3-runs-on-python-3-9|run#18|AssertionError|assert (command.get("Name"), command.get("PythonVersion")) == ("pythonshell", "3.9"), (
Issue-Key: glue|StartJobRun|ConcurrentRunsExceededException
Issue-Key: glue|StartJobRun|InvalidInputException
Issue-Key: glue.job-run-past-its-timeout-override-ends-in-timeout|_until_ended#19|AssertionError|raise AssertionError(f"run still {state!r} when the wait of {cap_s}s ran out")
Issue-Key: glue.start-job-run-standard-worker-with-auto-scaling-rejected|_refusal#20|AssertionError|raise AssertionError(f"expected StartJobRun to be refused, but it returned {result!r}")
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: b698fc55bfeb3f2528b88aed065372c874683937

# Glue job version/upgrade-analysis preconditions unenforced and the job-run runtime diverges (Spark version, extra-py-files, queuing, timeout)

> _Note: this issue was identified against the code base at commit `b698fc55bfeb3f2528b88aed065372c874683937`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartJobRun

## Description
Nine causes across CreateJob/UpdateJob validation, the auto-version upgrade-analysis feature, and the job-run runtime.

Cause 1 of 9 — GlueVersion "auto" preconditions are not validated. AWS: Smithy GlueVersionString @pattern ^((\w+\.)+\w+|auto)$ admits the literal 'auto', but the auto release channel is only valid for Spark ETL jobs that can be retried: CreateJob/UpdateJob with Command.Name 'pythonshell' and GlueVersion 'auto', or with GlueVersion 'auto' and MaxRetries 0/absent, are refused with InvalidInputException. Emulator: all four calls answer HTTP 200 and the job is created/updated. Why: a client gets a job AWS would have rejected, then sees runs behave unlike the auto channel. Fix: CreateJob/UpdateJob input validation. Traces: glue.auto-version-on-python-shell-job-rejected, glue.auto-version-without-a-retry-rejected, glue.update-job-auto-version-without-retries-rejected, glue.update-job-to-auto-with-zero-max-retries-rejected.

Cause 2 of 9 — a job on GlueVersion 'auto' never reports an upgrade analysis. AWS: while a job sits on the auto channel Glue runs an observing upgrade analysis and GetJob reports its metadata (the analysis id and the target version); pinning a concrete GlueVersion or deleting the job ENDS that analysis, re-enabling auto starts a NEW one, and StartJobUpgradeAnalysis/StopJobUpgradeAnalysis are validated against it (a consent value outside the enum, or consent without an analysis id, is refused; stopping an analysis named under another job is refused). Emulator: GetJob on an auto job reports no analysis metadata at all ({} in every poll), so no analysis ever exists to observe, pin, stop or re-start. Why: a client driving the auto-upgrade workflow (read analysis id -> give consent -> pin) has nothing to read and its consent calls cannot be validated. Fix: the auto-version upgrade-analysis state and its exposure in the GetJob/StartJobUpgradeAnalysis/StopJobUpgradeAnalysis handlers. Traces: the six check ids below.

Cause 3 of 9 — the Spark runtime's SparkContext has no `version` attribute. AWS: a Glue Spark job script can read sc.version / spark.version to learn the runtime release, and a job run on a pinned release reports that release. Emulator: the run ends FAILED with "AttributeError: 'SparkContext' object has no attribute 'version'". Why: any script that logs or branches on the Glue/Spark version crashes the whole run. Fix: the emulated Spark runtime's SparkContext object. Traces: glue.job-created-on-auto-version-runs-on-a-pinned-release, glue.update-job-without-glue-version-keeps-the-stored-runtime-for-the-next-run.

Cause 4 of 9 — `--extra-py-files` wheels are never installed. AWS: a Python-shell job (and a run-level override of the same argument) puts the listed .whl/.egg objects on the interpreter's path, so the modules they contain import successfully; a run-level --extra-py-files REPLACES the job default. Emulator: the run ends FAILED with ModuleNotFoundError for the module the wheel provides. Why: every job that ships its own libraries fails. Fix: the job-run runtime's handling of the --extra-py-files argument. Traces: glue.python-shell-job-imports-wheels-listed-in-extra-py-files, glue.python-shell-run-argument-extra-py-files-replaces-job-default.

Cause 5 of 9 — Command.PythonVersion '3' is not normalised. AWS: a pythonshell job created with PythonVersion "3" reads back from GetJob as PythonVersion "3.9" and runs under Python 3.9. Emulator: GetJob echoes "3". Why: a client that reconciles its template against GetJob sees a permanent diff and cannot tell which interpreter runs. Fix: the CreateJob handler's command normalisation (and the runtime it selects). Traces: glue.python-shell-job-python-version-3-runs-on-python-3-9.

Cause 6 of 9 — a second concurrent run is refused instead of queued. AWS: StartJobRun with JobRunQueuingEnabled (Smithy StartJobRunRequest.JobRunQueuingEnabled) QUEUES a run that would exceed the job's concurrency and it starts when the running one finishes; ConcurrentRunsExceededException is only for the non-queuing case. Emulator: answers ConcurrentRunsExceededException "Concurrent runs exceeded." immediately. Why: a client relying on queuing loses the run instead of having it scheduled. Fix: the StartJobRun handler's concurrency/queuing logic. Traces: glue.queued-job-run-waits-for-the-running-one-instead-of-being-refused.

Cause 7 of 9 — a Timeout beyond seven days is refused instead of held. AWS: recorded behavior is that StartJobRun with a Timeout above the 10080-minute (7-day) ceiling is ACCEPTED and the run's timeout is held at 10080 minutes (Smithy Timeout @range min 1 only). Emulator: refuses with InvalidInputException "Timeout must be at most 10080 minutes". Why: a caller passing a large sentinel timeout gets a hard failure where AWS clamps. Fix: the StartJobRun handler's timeout handling. Traces: glue.start-job-run-timeout-beyond-seven-days-held-to-seven-days.

Cause 8 of 9 — a run never times out. AWS: a run started with a Timeout override ends in state TIMEOUT once the override elapses. Emulator: the run is still RUNNING after the full wait budget. Why: a client waiting on a terminal state hangs forever. Fix: the job-run state machine's timeout enforcement. Traces: glue.job-run-past-its-timeout-override-ends-in-timeout.

Cause 9 of 9 — StartJobRun accepts WorkerType Standard together with auto scaling. AWS: auto scaling (--enable-auto-scaling) is not supported on the Standard worker type, so the request is refused with InvalidInputException. Emulator: answers 200 with a JobRunId. Why: the run is accepted in a configuration AWS rejects, hiding a template error until production. Fix: StartJobRun input validation. Traces: glue.start-job-run-standard-worker-with-auto-scaling-rejected.

## Evidence
Cause 1: glue.auto-version-on-python-shell-job-rejected and glue.auto-version-without-a-retry-rejected — "expected a refusal, but the call answered {'Name': ..., HTTPStatusCode 200}"; same for the two UpdateJob checks.
Cause 2: glue.job-auto-upgrade-metadata-present-only-while-version-auto — "GetJob naming an analysis and a target version did not hold before the deadline; last read {}"; glue.start-job-upgrade-analysis-consent-outside-enum-rejected — "the job switched to auto named no upgrade analysis in 15s: {}".
Cause 3: glue.job-created-on-auto-version-runs-on-a-pinned-release — run ended 'FAILED': "AttributeError: 'SparkContext' object has no attribute 'version'".
Cause 4: glue.python-shell-job-imports-wheels-listed-in-extra-py-files — run ended 'FAILED': "ModuleNotFoundError: No module named 'ledgerfold'"; glue.python-shell-run-argument-extra-py-files-replaces-job-default — "No module named 'cohortmark'".
Cause 5: glue.python-shell-job-python-version-3-runs-on-python-3-9 — GetJob read {'Name': 'pythonshell', 'PythonVersion': '3'}, expected PythonVersion '3.9'.
Cause 6: glue.queued-job-run-waits-for-the-running-one-instead-of-being-refused — ConcurrentRunsExceededException: "Concurrent runs exceeded." where AWS queues the run.
Cause 7: glue.start-job-run-timeout-beyond-seven-days-held-to-seven-days — InvalidInputException "Timeout must be at most 10080 minutes" where AWS accepts and holds at 10080.
Cause 8: glue.job-run-past-its-timeout-override-ends-in-timeout — "run still 'RUNNING' when the wait of 480.0s ran out".
Cause 9: glue.start-job-run-standard-worker-with-auto-scaling-rejected — 200 with JobRunId 'jr_8c46fcd...'.

## Steps to Reproduce
Replay the checks in trace_ids. Minimal repros: create_job(Command={'Name':'pythonshell',...}, GlueVersion='auto') — expect InvalidInputException, emulator answers 200; create_job(GlueVersion='auto', MaxRetries=1) then get_job and look for the upgrade-analysis metadata — the emulator reports none; start_job_run(JobName=..., Timeout=20000) — expect acceptance clamped to 10080, emulator refuses.
