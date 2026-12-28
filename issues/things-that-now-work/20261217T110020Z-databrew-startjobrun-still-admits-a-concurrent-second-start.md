Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: databrew.start-job-run-rejects-second-run-while-first-is-active databrew.start-job-run-while-its-run-is-in-flight-rejected databrew.start-job-run-while-run-active-rejected
Issue-Shape-Id: com.amazonaws.databrew#AWSGlueDataBrew
Issue-Key: databrew.start-job-run-rejects-second-run-while-first-is-active|_rejection#19|AssertionError|raise AssertionError(f"expected a refusal, the call returned {out!r}")
Issue-Key: databrew.start-job-run-while-its-run-is-in-flight-rejected|_refusal#28|AssertionError|raise AssertionError(f"expected a refusal, but the call was accepted: {result!r}")
Issue-Key: databrew.start-job-run-while-run-active-rejected|_refusal#20|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {answer!r}")
Issue-Finder-Service: com.amazonaws.databrew#AWSGlueDataBrew
Issue-Trace-Services: com.amazonaws.databrew#AWSGlueDataBrew
Issue-Commit: a06d2d0358158bf0a657e5655b3dec01b6706585

# databrew: StartJobRun still admits a concurrent second start (HTTP 200 + new RunId) instead of refusing ConflictException "Job is already running." — the handler awaits the run's work before answering, so no run is ever in flight for a client

> _Note: this issue was identified against the code base at commit `a06d2d0358158bf0a657e5655b3dec01b6706585`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartJobRun

## Description
One root cause, grounded in three failing behavioral checks.

Cause 1 of 1: a StartJobRun that arrives while the job already has a run in flight is ADMITTED — HTTP 200 with a fresh RunId — instead of being refused HTTP 409 / ConflictException / "Job is already running.". The refusal branch exists and is worded correctly, but it is unreachable from any client-visible sequence because the handler drives the admitted run's work to its terminal state before it serves the RunId, so the busy window a client can observe is zero-length.
Failing check ids: databrew.start-job-run-rejects-second-run-while-first-is-active, databrew.start-job-run-while-its-run-is-in-flight-rejected, databrew.start-job-run-while-run-active-rejected

AWS: Smithy (services/service-com-amazonaws-databrew-awsgluedatabrew/smithy-model/com-amazonaws-databrew-awsgluedatabrew.json) models StartJobRun POST /jobs/{Name}/startJobRun with input Name (JobName, @length 1..240, required), output RunId (JobRunId, @length 1..255, required), success status 200, and errors ConflictException (@httpError 409, doc "Updating or deleting a resource can cause an inconsistent state."), ResourceNotFoundException (404), ServiceQuotaExceededException (402), ValidationException (400). A DataBrew job runs at most ONE run at a time: while a run of that job is in a non-terminal JobRunState (STARTING, RUNNING, STOPPING), a further StartJobRun on the same job is refused with HTTP 409, Error.Code "ConflictException", Error.Message "Job is already running." — that message is entirely FIXED text with NO variable part (it echoes neither the job name nor the run id; the emulator's own state.rs already encodes exactly this sentence as JOB_ALREADY_RUNNING_MESSAGE). The refusal mints and records nothing: the job still lists only the run it had. Once that run reaches a terminal state (SUCCEEDED, FAILED, TIMEOUT, STOPPED) the identical call is admitted and mints a NEW, different RunId. Crucially, because a real run takes time, the busy window is observable to the very client that started it: the StartJobRun that returns a RunId returns while that run is still STARTING/RUNNING.

Emulator: the second StartJobRun is accepted. Replay shows HTTP 200 with a second, different RunId (shape 'db_<64 hex>') where AWS answers 409 / ConflictException / "Job is already running.". In services/service-com-amazonaws-databrew-awsgluedatabrew/src/ops/start_job_run.rs the run IS recorded as STARTING before the work begins (line 223, admitted_run at line 280) and the conflict branch is present (lines 213-218, over store.run_in_flight), but line 256 `performing.await` blocks the response until the task performing the run has called JobRunRecord::finish — so the run is already terminal the instant the first StartJobRun answers, run_in_flight returns None for every subsequent start, and the ConflictException branch can never be taken. The resolved issues 20261209T114238Z-databrew-startjobrun-never-refuses-a-second-start-with.md, 20261209T122558Z-databrew-startjobrun-never-refuses-a-concurrent-second-start.md, 20261212T030713Z-databrew-a-profile-job-s-run-is-still.md and 20261212T220802Z-databrew-startjobrun-still-never-refuses-a-concurrent-second.md all claim this area; all three checks still fail identically on the current branch, with an ACCEPTANCE (200 + RunId), not a refusal — so the surviving defect is the request-path await, not a wrongly worded error.

Why: the whole busy/negative class disappears and the job's one-run-at-a-time invariant becomes undecidable. A client that serialises runs by catching ConflictException and backing off (exactly the retry loops these checks implement) never sees the refusal, so the emulator records N runs where AWS records one: after the refused start the checks assert ListJobRuns reports exactly the first run id, and the emulator reports two. Schedulers, idempotency guards and "is this job busy?" probes built on the 409 silently double-run jobs and duplicate profile/recipe outputs under the same output location. Symmetrically, a client polling DescribeJobRun to watch STARTING -> RUNNING -> terminal never observes a non-terminal state.

Fix: the StartJobRun handler must serve the minted RunId while the admitted run is still in a non-terminal state — the run's work and its terminal transition must not both complete on the request path ahead of the response. The in-flight window must be derived from the run record (state.rs run_in_flight over the terminal run states / JobRunRecord::finish) and must be non-empty for a client, so the existing refusal branch (ConflictException, JOB_ALREADY_RUNNING_MESSAGE, HTTP 409, minting and recording nothing) becomes reachable; that branch itself needs no change.

Traces: databrew.start-job-run-rejects-second-run-while-first-is-active, databrew.start-job-run-while-its-run-is-in-flight-rejected, databrew.start-job-run-while-run-active-rejected. Code citations: services/service-com-amazonaws-databrew-awsgluedatabrew/src/ops/start_job_run.rs lines 213-218 (refusal branch), 223 (record_run), 234-244 (task), 256 (`performing.await`), 268 (answer). The concrete run ids, byte counts and dates in the replay output are per-run values, not part of the requirement.

## Evidence
Suite: 18/42 passed. Per-service: databrew 18/29 (62%), 11 failed — 8 of those are ALREADY FILED (unimplemented ListTagsForResource / ListProjects / ListRecipes / ListSchedules / UpdateRecipeJob) or OWNED by an open issue (schedule-cron-minute-sixty); the three clustered here are net-new.

databrew.start-job-run-rejects-second-run-while-first-is-active [mismatch]:
  first = StartJobRun(Name=<job>) -> 200, RunId within 1..255 chars (ok)
  then StartJobRun(Name=<job>) with that run not yet observed to end
  Expected (AWS): HTTP 409, ("ConflictException", "Job is already running.") — the check's _BUSY tuple
  Actual (emulator): AssertionError: expected a refusal, the call returned {'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/json', 'content-length': '79', 'date': '...'}, 'RetryAttempts': 0}, 'RunId': 'db_0daeebad8d3fd9de39717275c7ad372bf8b03120ef0fcb662f6f14e94826a586'}

databrew.start-job-run-while-its-run-is-in-flight-rejected [mismatch]:
  got = _refusal(lambda: db.start_job_run(Name=job)); assert got == ("ConflictException", "Job is already running.")
  Actual: AssertionError: expected a refusal, but the call was accepted: {... 'HTTPStatusCode': 200 ..., 'RunId': 'db_56bb7f7d16ff85a223b9d70e024678ee5919ef811dc80d704348b3c48c06a976'}

databrew.start-job-run-while-run-active-rejected [mismatch]:
  got = _refusal(lambda: db.start_job_run(Name=job)); assert got == ("ConflictException", "Job is already running.")
  Actual: AssertionError: the call was expected to be refused but returned {... 'HTTPStatusCode': 200 ..., 'RunId': 'db_b827e74cf9d2e3bbb0c66df3204dd16b316fe8dba6e47b5c8d66367604540bee'}

Message anatomy: HTTP 409; Error.Code "ConflictException"; Error.Message is the fixed text "Job is already running." in full — no variable part taken from the request or from state (no job name, no run id). The run ids and content-length/date values above are per-run artefacts and are not part of the requirement.

Code grounding (current branch): start_job_run.rs line 213 refuses on store.run_in_flight(&input.name, started_on); line 223 records the run as STARTING; lines 234-244 hand the work to its own task; line 256 `if let Err(error) = performing.await` blocks the response until that task has finished the run; line 268 then returns the RunId — so every client-visible start sees no run in flight.

## Steps to Reproduce
1. Create an S3 bucket, upload a small CSV, and create an IAM role DataBrew can assume with read/write on that bucket.
2. databrew.CreateDataset(Name=<ds>, Format=CSV, FormatOptions={Csv:{Delimiter:',',HeaderRow:true}}, Input.S3InputDefinition={Bucket:<b>, Key:<k>}).
3. databrew.CreateProfileJob(Name=<job>, DatasetName=<ds>, RoleArn=<role>, OutputLocation={Bucket:<b>, Key:<prefix>}) — a recipe job reproduces it identically.
4. first = databrew.StartJobRun(Name=<job>)["RunId"] -> HTTP 200.
5. Immediately call databrew.StartJobRun(Name=<job>) again, without waiting and without stopping the first run.
   Expected: HTTP 409, Error.Code "ConflictException", Error.Message "Job is already running.", and nothing minted or recorded.
   Actual: HTTP 200 with a second, different RunId.
6. databrew.ListJobRuns(Name=<job>) across all pages: AWS reports exactly one run (the id from step 4); the emulator reports two.
7. Also observable: databrew.DescribeJobRun(Name=<job>, RunId=<first>) immediately after step 4 already reports a terminal state, never STARTING/RUNNING.
