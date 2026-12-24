Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iot.snapshot-job-completes-once-its-only-thing-succeeds iot.job-retry-requeues-failed-execution-but-not-rejected-one iot.iot-job-document-is-delivered-over-mqtt-and-the-device-reported-completion-is-recorded
Issue-Key: iot.snapshot-job-completes-once-its-only-thing-succeeds|run#25|AssertionError|assert details["numberOfSucceededThings"] == 1, (
Issue-Key: iot.job-retry-requeues-failed-execution-but-not-rejected-one|run#32|AssertionError|assert counts == (1, 1, 1), (
Issue-Key: iot.iot-job-document-is-delivered-over-mqtt-and-the-device-reported-completion-is-recorded|run#35|AssertionError|assert job["jobProcessDetails"]["numberOfSucceededThings"] == 1, (
Issue-Finder-Service: com.amazonaws.iot#AWSIotService
Issue-Trace-Services: com.amazonaws.iot#AWSIotService com.amazonaws.iotjobsdataplane#IotLaserThingJobManagerExternalService
Issue-Commit: dcf3ade06e096060f5a42596ba00dcda29954570

# iot DescribeJob reports an all-zero jobProcessDetails — target execution outcomes are never aggregated onto the job

> _Note: this issue was identified against the code base at commit `dcf3ade06e096060f5a42596ba00dcda29954570`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeJob

## Description
Cause 1 of 1: DescribeJob's `job.jobProcessDetails` is served as a fixed all-zero counter block. It never reflects the terminal (or in-flight) states of the job's own job executions, even after the emulator has itself aggregated the job to `COMPLETED` and even though DescribeJobExecution reports the correct per-thing status for the very same records.

Failing check ids: iot.snapshot-job-completes-once-its-only-thing-succeeds, iot.job-retry-requeues-failed-execution-but-not-rejected-one, iot.iot-job-document-is-delivered-over-mqtt-and-the-device-reported-completion-is-recorded.

AWS: Smithy (com.amazonaws.iot) models `Job$jobProcessDetails` as `JobProcessDetails`, whose members are documented per state and are counts over the job's targets: `numberOfSucceededThings` — "The number of things which successfully completed the job"; `numberOfFailedThings` — "The number of things that failed executing the job"; `numberOfRejectedThings` — "The number of things that rejected the job"; `numberOfQueuedThings` — "The number of things that are awaiting execution of the job"; `numberOfInProgressThings` — "The number of things currently executing the job"; `numberOfCanceledThings`, `numberOfRemovedThings`, `numberOfTimedOutThings` likewise; plus `processingTargets` — "The target devices to which the job execution is being rolled out. This value will be null after the job execution has finished rolling out to all the target devices." In AWS these counters track the job's JobExecution records: each target's current (and, for a retried execution, each counted attempt's) status contributes to exactly one counter, and the sum over the state counters equals the job's target population. A SNAPSHOT job with one target that reports SUCCEEDED therefore reads `numberOfSucceededThings=1` with the remaining state counters at 0; a job whose retry config requeued a FAILED attempt that then succeeded keeps the failed attempt counted alongside the succeeding retry. DescribeJob is an HTTP 200 success in every one of these cases — no error code is involved; the divergence is entirely in the serialized body.

Emulator: DescribeJob answers 200 with `jobProcessDetails` = {'numberOfCanceledThings': 0, 'numberOfSucceededThings': 0, 'numberOfFailedThings': 0, 'numberOfRejectedThings': 0, 'numberOfQueuedThings': 0, 'numberOfInProgressThings': 0, 'numberOfRemovedThings': 0, 'numberOfTimedOutThings': 0} regardless of what the job's executions actually did:
  - one-target SNAPSHOT job, execution driven to SUCCEEDED through the IoT Jobs data plane, job aggregated to COMPLETED: `numberOfSucceededThings` is 0, expected 1.
  - two-target job with `jobExecutionsRetryConfig` {failureType ALL, numberOfRetries 1}: one target REJECTED, one target FAILED then retried and SUCCEEDED; after the job reaches COMPLETED the triple (numberOfRejectedThings, numberOfSucceededThings, numberOfFailedThings) reads (0, 0, 0), expected (1, 1, 1).
  - MQTT round trip: device subscribed to `$aws/things/<thing>/jobs/notify-next` receives the document, publishes SUCCEEDED on `.../jobs/<jobId>/update`, DescribeJobExecution correctly reads SUCCEEDED with the device's statusDetails, the job correctly reaches COMPLETED — yet every counter is still 0.
The counters are never zero-but-correct in these runs: they stay zero while the execution store plainly holds terminal executions, so the member is emitted as a constant rather than derived.

Why: jobProcessDetails is the only aggregate view a fleet operator or deployment tool has of a job's rollout. A client that polls DescribeJob to decide whether a rollout succeeded, to compute a failure ratio, or to drive an abort/rollback decision reads "zero things have done anything" for a job the service itself calls COMPLETED. Dashboards show an empty rollout, progress bars never move, and retry/abort logic keyed on numberOfFailedThings vs numberOfSucceededThings can never fire. It also makes the response internally inconsistent: the same call reports `status: COMPLETED` while its own counters say no target ever executed.

Fix: the job-progress projection, not the per-execution readers (which are already correct). `DescribeJob::handle` builds its answer with `crate::state::to_job(job, &pending, now)` and already takes the shared job-execution store for exactly this purpose — the counters must be derived there by folding the job's `JobExecutionRecord`s (including counted retry attempts) onto the matching JobProcessDetails member, and `processingTargets` must be populated while the rollout is still in flight and omitted once it is not. Whatever other readers of a job (ListJobs' JobSummary path and the Greengrass-created job path) share that projection should be fixed with it so the aggregate and the per-execution views cannot disagree.

Traces: iot.snapshot-job-completes-once-its-only-thing-succeeds (assertion at check line 119: "a completed job counts 0 succeeded things, expected 1"); iot.job-retry-requeues-failed-execution-but-not-rejected-one (check line 172: "completed job counts (rejected, succeeded, failed) were (0, 0, 0), expected (1, 1, 1)"); iot.iot-job-document-is-delivered-over-mqtt-and-the-device-reported-completion-is-recorded (check line 335: "the job's aggregation counters are {...all zero...}"). Handler: services/service-com-amazonaws-iot-awsiotservice/src/ops/describe_job.rs:160-207.

## Evidence
Expected (AWS):
- One-target SNAPSHOT job after its execution reports SUCCEEDED and the job reaches COMPLETED:
  job.status = "COMPLETED", job.jobProcessDetails.numberOfSucceededThings = 1,
  numberOfQueuedThings = 0, numberOfInProgressThings = 0, numberOfFailedThings = 0.
- Two-target job with jobExecutionsRetryConfig {failureType: ALL, numberOfRetries: 1}, one target REJECTED and one target FAILED-then-retried-and-SUCCEEDED, after COMPLETED:
  (numberOfRejectedThings, numberOfSucceededThings, numberOfFailedThings) = (1, 1, 1).
- MQTT round trip (notify-next document delivered, device publishes {"status":"SUCCEEDED"} on $aws/things/<thing>/jobs/<jobId>/update): after COMPLETED,
  numberOfSucceededThings = 1, numberOfFailedThings = 0.

Actual (emulator), all three cases, HTTP 200:
  jobProcessDetails = {'numberOfCanceledThings': 0, 'numberOfSucceededThings': 0,
                      'numberOfFailedThings': 0, 'numberOfRejectedThings': 0,
                      'numberOfQueuedThings': 0, 'numberOfInProgressThings': 0,
                      'numberOfRemovedThings': 0, 'numberOfTimedOutThings': 0}
  -> AssertionError: a completed job counts 0 succeeded things, expected 1
  -> AssertionError: completed job counts (rejected, succeeded, failed) were (0, 0, 0), expected (1, 1, 1)
  -> AssertionError: the job's aggregation counters are {'numberOfCanceledThings': 0, 'numberOfSucceededThings': 0, 'numberOfFailedThings': 0, 'numberOfRejectedThings': 0, 'numberOfQueuedThings': 0, 'numberOfInProgressThings': 0, 'numberOfRemovedThings': 0, 'numberOfTimedOutThings': 0}

Corroborating signal that the executions themselves are tracked correctly: in every one of the three runs DescribeJobExecution returns the right terminal status (and statusDetails) for the same thing, and DescribeJob itself reports job.status = COMPLETED. Only the aggregate counter block is wrong, so the defect is in the projection of executions onto JobProcessDetails and not in execution bookkeeping.

Model citation: Smithy com.amazonaws.iot#JobProcessDetails members numberOfSucceededThings ("The number of things which successfully completed the job"), numberOfFailedThings, numberOfRejectedThings, numberOfQueuedThings, numberOfInProgressThings, numberOfCanceledThings, numberOfRemovedThings, numberOfTimedOutThings, processingTargets; reached from DescribeJobOutput$job -> Job$jobProcessDetails. No error is modelled for this path — the divergence is in a 200 body.

## Steps to Reproduce
Case A (simplest):
1. iot.CreateThing(thingName=<thing>) -> note thingArn.
2. iot.CreateJob(jobId=<jobId>, targets=[<thingArn>], document='{"operation":"report-firmware","step":1}', targetSelection='SNAPSHOT').
3. iot.DescribeJobExecution(jobId=<jobId>, thingName=<thing>) -> execution.status == 'QUEUED'.
4. Against the iot:Data-ATS endpoint, iot-jobs-data.StartNextPendingJobExecution(thingName=<thing>) -> IN_PROGRESS, then iot-jobs-data.UpdateJobExecution(jobId=<jobId>, thingName=<thing>, status='SUCCEEDED').
5. Poll iot.DescribeJob(jobId=<jobId>) until job.status == 'COMPLETED'.
6. Read job.jobProcessDetails. OBSERVED: numberOfSucceededThings == 0 (all counters 0). EXPECTED: numberOfSucceededThings == 1, every other state counter 0.

Case B (retry accounting):
1. Create two things, <refusing> and <failing>.
2. iot.CreateJob(jobId=<jobId>, targets=[arn(<refusing>), arn(<failing>)], document='{"operation":"calibrate"}', targetSelection='SNAPSHOT', jobExecutionsRetryConfig={'criteriaList':[{'failureType':'ALL','numberOfRetries':1}]}).
3. Wait until each thing's first attempt reads QUEUED.
4. iot-jobs-data.UpdateJobExecution(<refusing>, status='REJECTED', statusDetails={'cause':'unsupported-hardware'}).
5. iot-jobs-data.UpdateJobExecution(<failing>, status='IN_PROGRESS'), then status='FAILED'.
6. Wait for the requeued second attempt on <failing>, StartNextPendingJobExecution(<failing>), then UpdateJobExecution(<failing>, status='SUCCEEDED').
7. Poll iot.DescribeJob(jobId=<jobId>) until job.status == 'COMPLETED', then read jobProcessDetails.
   OBSERVED: (numberOfRejectedThings, numberOfSucceededThings, numberOfFailedThings) == (0, 0, 0).
   EXPECTED: (1, 1, 1).

Case C (MQTT data plane): provision a thing + certificate + policy granting iot:Connect/Publish/Subscribe/Receive, connect over mTLS MQTT to the iot:Data-ATS endpoint, subscribe to $aws/things/<thing>/jobs/notify-next and $aws/things/<thing>/jobs/<jobId>/update/accepted, CreateJob targeting the thing, then publish {"status":"SUCCEEDED","statusDetails":{...},"includeJobExecutionState":true} on $aws/things/<thing>/jobs/<jobId>/update. After DescribeJob reports COMPLETED, jobProcessDetails is still all zero; expected numberOfSucceededThings == 1 and numberOfFailedThings == 0.
