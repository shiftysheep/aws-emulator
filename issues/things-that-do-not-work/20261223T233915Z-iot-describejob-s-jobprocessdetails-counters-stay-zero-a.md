Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iot.snapshot-job-completes-once-its-only-thing-succeeds iot.job-retry-requeues-failed-execution-but-not-rejected-one
Issue-Key: iot.snapshot-job-completes-once-its-only-thing-succeeds|run#25|AssertionError|assert details["numberOfSucceededThings"] == 1, (
Issue-Key: iot.job-retry-requeues-failed-execution-but-not-rejected-one|run#32|AssertionError|assert counts == (1, 1, 1), (
Issue-Finder-Service: com.amazonaws.iotjobsdataplane#IotLaserThingJobManagerExternalService
Issue-Trace-Services: com.amazonaws.iot#AWSIotService com.amazonaws.iotjobsdataplane#IotLaserThingJobManagerExternalService
Issue-Commit: dcf3ade06e096060f5a42596ba00dcda29954570

# iot: DescribeJob's jobProcessDetails counters stay zero — a COMPLETED job counts no succeeded, failed or rejected things (1 cause)

> _Note: this issue was identified against the code base at commit `dcf3ade06e096060f5a42596ba00dcda29954570`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeJob

## Description
One root cause in the emulator's IoT Jobs state, surfaced by two behavioral checks the suite lists under `### iot`. Neither of the two open iot jobs issues covers it: 20261216T203352Z-iot-6-net-new-causes-createjob-rejects-schedulingconfig.md (which owns the other seven iot failures) is about schedulingConfig, forced CancelJob and the Commands plane, and 20261217T122250Z-iot-6-net-new-causes-createjob-drops-jobexecutionsrolloutconfig.md is about jobExecutionsRolloutConfig not being persisted — no filed issue names jobProcessDetails.

--- Cause 1 of 1: the job's jobProcessDetails per-status thing counters are never incremented, so every one of them reads 0 regardless of how the job's executions ended ---

AWS: Smithy `Job.jobProcessDetails -> JobProcessDetails`, whose members are documented as live counts of the job's targets by execution status: `numberOfSucceededThings` "The number of things which successfully completed the job", `numberOfFailedThings` "The number of things that failed executing the job", `numberOfRejectedThings` "The number of things that rejected the job", plus numberOfQueuedThings / numberOfInProgressThings / numberOfCanceledThings / numberOfRemovedThings / numberOfTimedOutThings and `processingTargets`. AWS maintains these as each job execution changes status: a SNAPSHOT job over one thing whose device reports SUCCEEDED (UpdateJobExecution on the iot-jobs-data plane) is COMPLETED with `numberOfSucceededThings = 1` and every other counter 0. With `jobExecutionsRetryConfig` in play the counters account for each target's attempts, so a two-target job where one thing REJECTED and the other FAILED and then SUCCEEDED on its retry completes with numberOfRejectedThings = 1, numberOfSucceededThings = 1 and numberOfFailedThings = 1 (the failed first attempt stays counted beside the retry that succeeded).

Emulator: DescribeJob does return a `jobProcessDetails` structure and the job's own `status` lifecycle is correct (QUEUED executions roll out, the device's SUCCEEDED/FAILED/REJECTED reports land, the FAILED execution is re-queued as retryAttempt 1, and the job reaches COMPLETED), but every per-status counter inside jobProcessDetails stays at 0 for the whole life of the job. For the one-thing SNAPSHOT job: `numberOfSucceededThings` is 0 after the job is COMPLETED, expected 1. For the retry job: (numberOfRejectedThings, numberOfSucceededThings, numberOfFailedThings) read (0, 0, 0), expected (1, 1, 1). The counters that happen to be 0 in a completed job (numberOfQueuedThings, numberOfInProgressThings) are only incidentally right — nothing ever increments any of them, so they are 0 by default rather than by accounting.

Why: jobProcessDetails is the only aggregate view a client has of a fleet rollout. A caller that polls DescribeJob to report rollout progress, to gate a wave on a success/failure ratio, or to decide whether a completed rollout actually succeeded, reads a job that reports zero successes, zero failures and zero rejections on a job that in fact had all three. Per-execution reads (DescribeJobExecution, ListJobExecutionsForThing) are correct, so the divergence is invisible until a client trusts the aggregate — and then it is a silent wrong answer, not an error.

Fix: the IoT Jobs state that owns the job record and its executions — every job-execution status transition (rollout to QUEUED, the device's IN_PROGRESS/SUCCEEDED/FAILED/REJECTED/TIMED_OUT reports, a retry attempt being queued, CancelJob's cancellations, a removed target) must update the owning job's per-status thing counters, and DescribeJob's serializer must emit them from that state rather than a zeroed structure.

Traces: iot.snapshot-job-completes-once-its-only-thing-succeeds (AssertionError: a completed job counts 0 succeeded things, expected 1), iot.job-retry-requeues-failed-execution-but-not-rejected-one (AssertionError: completed job counts (rejected, succeeded, failed) were (0, 0, 0), expected (1, 1, 1)).

## Evidence
Suite: 47/56 passed; iot 30/39 (77%), 9 failed; iot-jobs-data 17/17 ✓. Seven of the nine iot failures are marked OWNED by 20261216T203352Z-iot-6-net-new-causes-createjob-rejects-schedulingconfig.md and are skipped; the two below are net-new.

[mismatch] iot.snapshot-job-completes-once-its-only-thing-succeeds
  setup: CreateThing; CreateJob(jobId, targets=[thingArn], document, targetSelection='SNAPSHOT'); the thing's execution reaches QUEUED; iot-jobs-data StartNextPendingJobExecution -> IN_PROGRESS with the job document; iot-jobs-data UpdateJobExecution(status='SUCCEEDED'); DescribeJob polled until status == 'COMPLETED' (all of this passes).
  expected: DescribeJob(jobId)['job']['jobProcessDetails']['numberOfSucceededThings'] == 1, with numberOfQueuedThings / numberOfInProgressThings / numberOfFailedThings == 0.
  actual:   AssertionError: a completed job counts 0 succeeded things, expected 1

[mismatch] iot.job-retry-requeues-failed-execution-but-not-rejected-one
  setup: two things; CreateJob(targets=[both thingArns], targetSelection='SNAPSHOT', jobExecutionsRetryConfig={'criteriaList':[{'failureType':'ALL','numberOfRetries':1}]}); thing A reported REJECTED, thing B IN_PROGRESS then FAILED; B's retry attempt appears as a second summary with status QUEUED and retryAttempt 1; A keeps a single REJECTED attempt and is not pending; B's retry is started and reported SUCCEEDED; DescribeJob polled until status == 'COMPLETED' (all of this passes).
  expected: jobProcessDetails (numberOfRejectedThings, numberOfSucceededThings, numberOfFailedThings) == (1, 1, 1).
  actual:   AssertionError: completed job counts (rejected, succeeded, failed) were (0, 0, 0), expected (1, 1, 1)

No HTTP status or error code diverges here — both calls answer 200; the divergence is entirely in the values of the jobProcessDetails members of the DescribeJob response body.

## Steps to Reproduce
1. Clone the repo and run the behavioral suite (run_behavioral_suite); both failures are listed under the `### iot` heading.
2. Cause 1, minimal form: CreateThing(thingName=T); CreateJob(jobId=J, targets=[T's thingArn], document='{"operation":"report-firmware"}', targetSelection='SNAPSHOT'); wait until ListJobExecutionsForThing(thingName=T) shows J QUEUED; against the iot:Data-ATS endpoint call StartNextPendingJobExecution(thingName=T) then UpdateJobExecution(jobId=J, thingName=T, status='SUCCEEDED'); poll DescribeJob(jobId=J) until status == 'COMPLETED' and read job['jobProcessDetails'] -> observe numberOfSucceededThings 0 instead of 1. Replay iot.snapshot-job-completes-once-its-only-thing-succeeds.
3. Cause 1, retry form: CreateThing twice (A, B); CreateJob(jobId=J, targets=[both thingArns], targetSelection='SNAPSHOT', jobExecutionsRetryConfig={'criteriaList':[{'failureType':'ALL','numberOfRetries':1}]}); wait for both executions to reach QUEUED; UpdateJobExecution(jobId=J, thingName=A, status='REJECTED'); UpdateJobExecution(jobId=J, thingName=B, status='IN_PROGRESS') then status='FAILED'; wait for B's second, QUEUED attempt (retryAttempt 1); StartNextPendingJobExecution(thingName=B) and UpdateJobExecution(..., status='SUCCEEDED'); poll DescribeJob(jobId=J) until COMPLETED and read jobProcessDetails -> observe (numberOfRejectedThings, numberOfSucceededThings, numberOfFailedThings) == (0, 0, 0) instead of (1, 1, 1). Replay iot.job-retry-requeues-failed-execution-but-not-rejected-one.
4. Also observable mid-flight: while the executions are still QUEUED or IN_PROGRESS, DescribeJob reports numberOfQueuedThings / numberOfInProgressThings as 0 as well — no counter is ever incremented.
