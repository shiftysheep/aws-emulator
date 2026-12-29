Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: databrew.profile-job-run-statistics-land-in-s3-and-stop-after-finish-is-a-no-op
Issue-Shape-Id: com.amazonaws.databrew#AWSGlueDataBrew
Issue-Key: databrew.profile-job-run-statistics-land-in-s3-and-stop-after-finish-is-a-no-op|_until_terminal#30|AssertionError|raise AssertionError(
Issue-Finder-Service: com.amazonaws.databrew#AWSGlueDataBrew
Issue-Trace-Services: com.amazonaws.databrew#AWSGlueDataBrew
Issue-Commit: 2519082a768c685f361b5ff9c5b2e885e7dc84c4

# databrew: a PROFILE job run is held non-terminal by a fixed wall-clock window after its work has already finished, so DescribeJobRun right after StartJobRun reports STARTING and the SUCCEEDED run (with its Outputs) is unobservable to a client that reads the run promptly

> _Note: this issue was identified against the code base at commit `2519082a768c685f361b5ff9c5b2e885e7dc84c4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeJobRun

## Description
This bundle carries 1 CAUSE in the databrew emulator, grounded in the failing behavioral check listed under Traces.

Relationship to what is already filed: the resolved issue '20261202T043324Z-databrew-3-net-new-causes-every-profile-job.md' made a PROFILE run actually compute and write a data profile (the run no longer ends FAILED with an emulator-authored sentence, and three sibling profile-run checks now pass), and the open issue '20261217T110020Z-databrew-startjobrun-still-admits-a-concurrent-second-start.md' carries the concurrent-start admission. Neither covers the cause below, and neither carries this check's replay key. This is NOT a reopen of a refusal: every call here answers HTTP 200.

Cause 1 of 1 — after StartJobRun has returned, the run's terminal state is not yet recorded: the first DescribeJobRun of the minted RunId reports State 'STARTING', even though the run's work (reading the dataset, computing the data profile, writing the JSON object under the job's OutputLocation) has already been performed and awaited inside the StartJobRun handler. The run only becomes RUNNING after a fixed 300 ms and only settles its terminal SUCCEEDED/FAILED/TIMEOUT state after a fixed 3 s measured from StartedOn, regardless of when its work answered.
AWS: Smithy: StartJobRun POST /jobs/{Name}/startJobRun -> RunId (JobRunId, required); DescribeJobRun GET /jobs/{Name}/jobRun/{RunId} -> State (enum JobRunState), StartedOn, CompletedOn, ExecutionTime, Outputs, JobName, DatasetName, ErrorMessage. The model states no duration for any transition, so this is recorded behavior only: in AWS the state a run reports is a function of the work the run has actually done — a run whose profile object is already in Amazon S3 reports a terminal state and carries that object in Outputs; a run reported STARTING has not written anything yet. State and effects never disagree.
Emulator: the two are decoupled. services/service-com-amazonaws-databrew-awsgluedatabrew/src/ops/start_job_run.rs performs the run on its own task and AWAITS it before serving the RunId (its own doc comment: "the objects a SUCCEEDED run wrote are in Amazon S3 by the time the RunId reaches the caller"), while crate::state (JobRunRecord::advance_to / settle_the_work_it_answered) publishes the state on a clock: STARTING until started_on + RUN_RUNNING_DUE_AFTER (300 ms), then RUNNING, and the settled outcome only at started_on + RUN_COMPLETION_DUE_AFTER (3 s). So the describe that immediately follows a successful StartJobRun answers 200 with State 'STARTING', no CompletedOn and no settled Outputs, for a run whose output object already exists in the bucket. The replayed check observed exactly that: DescribeJobRun of the just-minted RunId returned 'STARTING'.
Why: a client that starts a profile job and reads the run to find the profile it must consume is told the run is still starting while the artifact is already there; anything that correlates DescribeJobRun.State with the presence of the OutputLocation object (a data-quality gate, a pipeline step that branches on the profile document, an "if terminal then read Outputs" wrapper) sees a state that contradicts the emulator's own effects, and a client with a short settle window never observes the SUCCEEDED run at all. The window is a wall-clock constant rather than a consequence of the work, so it cannot be shortened by the work finishing sooner.
Fix: the job-run state machine in crate::state (JobRunRecord::advance_to / settle_the_work_it_answered and the RUN_RUNNING_DUE_AFTER / RUN_COMPLETION_DUE_AFTER constants), so the terminal state a run's work settled is owed from the instant that work answered — the same instant StartJobRun already waits for — instead of from a fixed span after StartedOn, keeping StopJobRun-on-a-finished-run and the TIMEOUT rule unchanged.
Traces: databrew.profile-job-run-statistics-land-in-s3-and-stop-after-finish-is-a-no-op.

## Evidence
Replay of behavioral suite simparity-behavioral-aws-v1 against this checkout (emulator up and serving; databrew 21/29 passed, 8 failed — all the others are marked ALREADY FILED or OWNED).

databrew.profile-job-run-statistics-land-in-s3-and-stop-after-finish-is-a-no-op [mismatch]:
- The check's earlier assertions all passed, including the ResourceNotFoundException and its message for a well-formed but never-started run id ('Job Run with job name: <job> and runId: <id> was not found.'), and the form of the id StartJobRun minted (db_<64 lowercase hex>).
- It then failed polling the started run to a terminal state: AssertionError "run of <job> still 'STARTING' after 0s" raised from _until_terminal, i.e. the first DescribeJobRun(Name=<job>, RunId=<the id StartJobRun had just returned>) answered HTTP 200 with State 'STARTING'. (The job name and run id in the message are per-run values, not part of the requirement; the requirement is that the state reported agrees with the work already performed.)
- Because the run never read as terminal, everything the check asserts about a finished profile run was unreachable: Outputs holding exactly one entry in the job's bucket whose Key is under the job's OutputLocation prefix and ends '.json', the JSON profile document (jobName, jobRunId, sampleSize, duplicateRowsCount, per-column name/type/missingValuesCount/distinctValuesCount/uniqueValuesCount and min/max/sum for the numeric column), and StopJobRun on the finished run being a no-op that echoes the RunId and leaves State 'SUCCEEDED' and CompletedOn unchanged.
- Source of the decoupling: services/service-com-amazonaws-databrew-awsgluedatabrew/src/ops/start_job_run.rs lines 227-267 await the task that performs the run before serving the RunId; services/service-com-amazonaws-databrew-awsgluedatabrew/src/state.rs lines 713-746 define RUN_RUNNING_DUE_AFTER = 300 ms and RUN_COMPLETION_DUE_AFTER = 3 s, and lines 2101-2143 (JobRunRecord::advance_to, with settle_the_work_it_answered at 2075-2099) publish STARTING -> RUNNING -> terminal purely off started_on plus those constants.
- Note on the replay conditions: the check's polling helper computes its budget as min(600 s, max(ctx.time_left() - 60, 0)); in this replay the budget resolved to 0 s, so exactly one DescribeJobRun was issued. The divergence reported here is what that single describe answered — STARTING for a run whose work the emulator had already finished and whose output it had already written — not the length of the harness budget.

## Steps to Reproduce
Boot the emulator from this checkout and point AWS DataBrew, S3 and IAM clients at it.

1. CreateBucket, then PutObject a small CSV with a header row and at least one blank cell (e.g. 'sku,qty,colour\nk1,3,red\nk2,,blue\nk3,7,red\nk4,10,\n') at key 'incoming/inventory.csv'.
2. CreateRole trusting databrew.amazonaws.com with read/write on that bucket.
3. CreateDataset(Name=<ds>, Format='CSV', FormatOptions.Csv={Delimiter:',',HeaderRow:true}, Input.S3InputDefinition={Bucket:<bucket>,Key:'incoming/inventory.csv'}).
4. CreateProfileJob(Name=<job>, DatasetName=<ds>, RoleArn=<role>, LogSubscription='DISABLE', OutputLocation={Bucket:<bucket>, Key:'profiles/'}).
5. RunId = StartJobRun(Name=<job>)['RunId'].
6. IMMEDIATELY (no sleep) call DescribeJobRun(Name=<job>, RunId=<RunId>) once.
   Emulator: HTTP 200 with State 'STARTING', no CompletedOn, no settled Outputs — while ListObjectsV2(Bucket=<bucket>, Prefix='profiles/') already shows the run's .json profile object, which the same StartJobRun call waited for before answering. The run only reads 'RUNNING' ~300 ms after StartedOn and only reaches 'SUCCEEDED' ~3 s after StartedOn.
   AWS: the state a run reports agrees with the work it has done — a run whose profile object exists reports a terminal state and carries that object in Outputs; a run reported 'STARTING' has written nothing.
7. Equivalently: replay behavioral check databrew.profile-job-run-statistics-land-in-s3-and-stop-after-finish-is-a-no-op.
