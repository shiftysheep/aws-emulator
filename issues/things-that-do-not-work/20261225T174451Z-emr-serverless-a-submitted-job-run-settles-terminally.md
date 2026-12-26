Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: emr-serverless.list-job-runs-filters-by-state
Issue-Shape-Id: com.amazonaws.emrserverless#AwsToledoWebService
Issue-Key: emr-serverless.list-job-runs-filters-by-state|run#17|AssertionError|assert job_b in non_terminal_ids, f"expected non-terminal job {job_b} in the non-terminal-states listing, got {non_terminal_ids}"
Issue-Finder-Service: com.amazonaws.emrserverless#AwsToledoWebService
Issue-Trace-Services: com.amazonaws.emrserverless#AwsToledoWebService
Issue-Commit: 0abba6cd2e86d8f3b9f5cf06b92835c41ae1f1f7

# EMR Serverless: a submitted job run settles terminally inside the ~3 s admission span, so ListJobRuns with a non-terminal states filter reports an in-flight run as absent (1 cause)

> _Note: this issue was identified against the code base at commit `0abba6cd2e86d8f3b9f5cf06b92835c41ae1f1f7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListJobRuns

## Description
Cause 1 of 1: a job run submitted to an EMR Serverless application and then left alone reaches a TERMINAL JobRunState within about three seconds of StartJobRun, without ever being observable in any of the non-terminal states for longer than that. As a consequence ListJobRuns(applicationId, states=['SUBMITTED','PENDING','SCHEDULED','QUEUED','RUNNING']) answers 200 with an EMPTY jobRuns list for a run the client has not cancelled and has not seen settle, while the sibling run that WAS cancelled is correctly reported by states=['CANCELLED']. Failing check: emr-serverless.list-job-runs-filters-by-state

AWS: Smithy model services/service-com-amazonaws-emrserverless-awstoledowebservice/smithy-model/com-amazonaws-emrserverless-awstoledowebservice.json (com.amazonaws.emrserverless#AwsToledoWebService). com.amazonaws.emrserverless#JobRunState enumerates SUBMITTED, PENDING, SCHEDULED, RUNNING, SUCCESS, FAILED, CANCELLING, CANCELLED, QUEUED; ListJobRunsRequest$states is a JobRunStateSet (@length 0..8, uniqueItems) documented as "An optional filter for job run states. Note that if this filter contains multiple states, the resulting list will be grouped by the state." JobRunSummary marks state and stateDetails @required, and JobRun documents queuedDurationMilliseconds as "the total time for a job in the QUEUED state" and startedAt as "the date and time when the job moved to the RUNNING state" — i.e. a run is expected to be READABLE in those non-terminal states, not to pass through them unobservably. Recorded behavior only for the pace: on AWS a job run submitted to an application that still has to start and provision workers stays non-terminal (SUBMITTED/PENDING/SCHEDULED/QUEUED/RUNNING) for tens of seconds to minutes, far longer than it takes a CancelJobRun on a sibling run of the same application to settle in CANCELLED, so a client that cancels one run and then lists the non-terminal states finds the other run there. That is the behaviour this check encodes: it cancels run A, polls GetJobRun until A reads CANCELLED, and then lists the non-terminal states expecting run B.

Emulator: run B is already terminal by the time the cancel of run A has been observed. ListJobRuns(applicationId=<app>, states=['SUBMITTED','PENDING','SCHEDULED','QUEUED','RUNNING']) returns HTTP 200 with jobRuns == [] (the check reports `got set()`), although StartJobRun answered 200 with a jobRunId for B and nothing was ever cancelled for B. The filter itself is implemented correctly (services/service-com-amazonaws-emrserverless-awstoledowebservice/src/ops/list_job_runs.rs:197-227 filters on `states.contains(&job_run.state)` and applies the documented grouping), so the empty page is the RUN's state, not the filter's: the whole non-terminal window of a run is JOB_RUN_SETTLING_SPAN = 3 s (state.rs:244, divided over JOB_RUN_STAGES by JOB_RUN_STAGE_TRANSITION at state.rs:254 and non_terminal_job_run_window at state.rs:271), and a run whose entry point object cannot be read settles into its terminal state inside that span instead of first starting the application and passing through RUNNING. Hypothesis: a 3-second total admission window is shorter than the interval on which any client polls a lifecycle, so the in-flight window is effectively unobservable; the sibling's CANCELLING→CANCELLED leg, paced by LIFECYCLE_TRANSITION = 500 ms (state.rs:222), is observed only on the client's next poll, by which time the untouched run has already gone terminal.

Why: a client cannot observe its own in-flight job runs. Every workflow keyed on the non-terminal states gets the wrong answer: a dashboard or operator listing ListJobRuns(states=[RUNNING]) or the non-terminal set to show "what is running now" shows nothing and concludes the application is idle; a submit-then-watch driver that lists before it polls concludes the run it just started does not exist or was lost; concurrency gates that count in-flight runs before submitting another always count zero and over-submit; and the documented state-grouping of a multi-state filter can never be exercised over non-terminal runs at all. Nothing in any response signals that the run settled — the listing is a plain 200 with an empty page.

Fix: the job-run lifecycle pacing in the emr-serverless state layer that advances a run from SUBMITTED through the admission states to the state its execution answered (services/service-com-amazonaws-emrserverless-awstoledowebservice/src/state.rs job-run stage/settling spans and services/service-com-amazonaws-emrserverless-awstoledowebservice/src/state/spark_job_run.rs, read back by ListJobRuns / GetJobRun) — a submitted run must remain in the non-terminal states long enough for a client polling on its own interval to read it there, and a run whose entry point cannot be fetched must still pass through the admission states rather than settling terminally at submit time. The ListJobRuns filter and grouping themselves need no change.

Traces: emr-serverless.list-job-runs-filters-by-state (AssertionError at check line 63: "expected non-terminal job j000000000000002 in the non-terminal-states listing, got set()"). Related open issues that do NOT cover this: 20261130T134035Z-emr-serverless-a-job-run-submitted-alongside-another.md and 20261022T154846Z / 20261024T013257Z / 20261026T072046Z all describe runs that never execute or that reach FAILED instead of SUCCESS, i.e. the OUTCOME of a run; this cause is about a run becoming terminal too early to be listed by a non-terminal states filter, and the check asserting it never looks at the terminal outcome at all.

## Evidence
Replay of simparity-behavioral-aws-v1 against this checkout: 61/77 passed (79.2%), 11 mismatched, 5 errored, 0 skipped. Per-service: emr-serverless 56/62 (90%), 6 failed — five of those six are OWNED by open issues, leaving this one.

[mismatch] emr-serverless.list-job-runs-filters-by-state
  check_emr_serverless_list_job_runs_filters_by_state.py line 63:
    assert job_b in non_terminal_ids, f"expected non-terminal job {job_b} in the non-terminal-states listing, got {non_terminal_ids}"
  -> AssertionError: expected non-terminal job j000000000000002 in the non-terminal-states listing, got set()
  (the job-run id shown is a per-run generated value, not part of the requirement)

Sequence actually replayed: CreateApplication(releaseLabel='emr-7.0.0', type='SPARK', autoStartConfiguration={'enabled': True}) -> poll GetApplication until CREATED -> StartJobRun A -> StartJobRun B -> CancelJobRun(A) -> poll GetJobRun(A) every 5 s until state == 'CANCELLED' -> ListJobRuns(states=['CANCELLED']) -> ListJobRuns(states=['SUBMITTED','PENDING','SCHEDULED','QUEUED','RUNNING']).

Expected (AWS): the states=['CANCELLED'] listing names only run A; the non-terminal listing names run B, which is still being admitted (SUBMITTED/PENDING/SCHEDULED/QUEUED/RUNNING) because the application is still bringing up capacity, and does not name run A.
Actual (emulator): the states=['CANCELLED'] listing is correct (run A present, run B absent — both of those assertions pass), but the non-terminal listing is HTTP 200 with jobRuns == [], because run B has already reached a terminal JobRunState within the emulator's 3 s total admission span (state.rs JOB_RUN_SETTLING_SPAN) — i.e. before the client's 5 s poll loop even observed run A's cancel complete. No error and no non-2xx status is returned anywhere in the sequence.

## Steps to Reproduce
1. Boot the emulator from this checkout, point botocore at it, and replay check emr-serverless.list-job-runs-filters-by-state. By hand:
2. iam CreateRole trusted by emr-serverless.amazonaws.com, attach AmazonS3ReadOnlyAccess, keep the role ARN.
3. emr-serverless CreateApplication(name=<unique>, releaseLabel='emr-7.0.0', type='SPARK', clientToken=<unique>, autoStartConfiguration={'enabled': True}); poll GetApplication until application.state == 'CREATED'.
4. StartJobRun(applicationId=<app>, clientToken=<unique>, executionRoleArn=<role>, jobDriver={'sparkSubmit': {'entryPoint': 's3://<nonexistent-bucket>/a.py'}}) -> job A; immediately StartJobRun the same way with entryPoint 's3://<nonexistent-bucket>/b.py' -> job B. Do NOT cancel B.
5. CancelJobRun(applicationId=<app>, jobRunId=<A>), then poll GetJobRun(A) on a 5 s interval until jobRun.state == 'CANCELLED'.
6. ListJobRuns(applicationId=<app>, states=['CANCELLED']) — observe it correctly contains A and not B.
7. ListJobRuns(applicationId=<app>, states=['SUBMITTED','PENDING','SCHEDULED','QUEUED','RUNNING']) — observe jobRuns == [] (HTTP 200). Expected: it contains job B, which has not been cancelled and should still be in flight.
8. Confirm the cause: GetJobRun(applicationId=<app>, jobRunId=<B>) already reports a terminal state, and repeating steps 4-7 while polling GetJobRun(B) every second shows B leaves the non-terminal states within roughly three seconds of the submit, regardless of the application having to start and provision capacity.
