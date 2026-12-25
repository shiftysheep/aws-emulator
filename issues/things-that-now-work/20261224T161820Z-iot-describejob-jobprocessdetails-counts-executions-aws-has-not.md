Issue-Source: trace-sweep-divergence
Issue-Trace: iot-cancel-job-reason-code-length-bound
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iot-cancel-job-reason-code-length-bound
Issue-Shape-Id: com.amazonaws.iot#AWSIotService
Issue-Key: iot|DescribeJob|2xx->2xx|$.job.jobProcessDetails.numberOfQueuedThings
Issue-Key: iot|DescribeJob|2xx->2xx|$.job.jobProcessDetails.numberOfCanceledThings
Issue-Finder-Service: com.amazonaws.iot#AWSIotService
Issue-Trace-Services: com.amazonaws.iot#AWSIotService
Issue-Commit: 23e7a7acedccd056f301a48236045f2e9ac0b535

# iot DescribeJob jobProcessDetails counts executions AWS has not yet rolled out (2 causes)

> _Note: this issue was identified against the code base at commit `23e7a7acedccd056f301a48236045f2e9ac0b535`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeJob

## Description
DescribeJob's `job.jobProcessDetails` counter block is derived straight from the job-execution records the emulator materialises SYNCHRONOUSLY when a job is created and when it is canceled, so a DescribeJob issued immediately after CreateJob/CancelJob already reports those targets in a state counter. AWS, in the same immediately-following read, reports those counters at 0: in AWS the counters track a rollout that has not happened yet at that instant. Both causes below are 200-body value mismatches on the same operation and the same projection; neither is covered by the open behavioural issue 20261223T234501Z-iot-describejob-reports-an-all-zero-jobprocessdetails-target.md, which reports the OPPOSITE end of the same projection (counters stuck at zero after executions have terminated) and whose replay keys are behavioural check ids, not these fixture steps.

Cause 1 of 2 — numberOfQueuedThings is already 1 on the DescribeJob that directly follows CreateJob (fixture iot-cancel-job-reason-code-length-bound, step task#4).
AWS: Smithy com.amazonaws.iot#JobProcessDetails$numberOfQueuedThings is documented as "The number of things that are awaiting execution of the job", and the sibling member processingTargets is "The target devices to which the job execution is being rolled out. This value will be null after the job execution has finished rolling out to all the target devices." — i.e. the counters are a projection of a rollout that proceeds after CreateJob returns. The model states no timing rule, so for the instant exercised here this is recorded behavior only: the recording shows DescribeJob (GET /jobs/{jobId}, HTTP 200) answered immediately after CreateJob on a SNAPSHOT job with one target reporting jobProcessDetails.numberOfQueuedThings = 0, the targets not yet counted anywhere.
Emulator: the same DescribeJob answers HTTP 200 with $.job.jobProcessDetails.numberOfQueuedThings = 1 — the QUEUED execution record CreateJob wrote is folded into the counter on the very next read.
Why: a client that polls DescribeJob to watch a rollout start, or that gates on "has the rollout begun" by comparing queued/in-progress counts against the target population, sees the rollout as already fanned out one call after create. Progress computations and abort-threshold logic keyed on numberOfQueuedThings read a different phase of the job than AWS reports, and a test that asserts the just-created job has not yet been projected onto any counter fails against the emulator.
Fix: the job-progress projection shared by the job readers (crate::state::to_job, called from DescribeJob's handler), not the per-execution readers — the counters must reflect the rollout's observable progress rather than the execution rows created at admission time.
Traces: iot-cancel-job-reason-code-length-bound#task#4.

Cause 2 of 2 — numberOfCanceledThings is already 1 on the DescribeJob that directly follows CancelJob (fixture iot-cancel-job-reason-code-length-bound, step task#6).
AWS: Smithy com.amazonaws.iot#JobProcessDetails$numberOfCanceledThings is "The number of things that cancelled the job"; CancelJob (PUT /jobs/{jobId}/cancel) answers 200 with jobArn/jobId/description only and says nothing about counter timing, so again recorded behavior only: the recording shows DescribeJob right after a successful CancelJob answering HTTP 200 with jobProcessDetails.numberOfCanceledThings = 0 — cancellation of the job is recorded on the job (its status), not yet on a per-thing cancellation counter.
Emulator: the same DescribeJob answers HTTP 200 with $.job.jobProcessDetails.numberOfCanceledThings = 1, because CancelJob rewrites the job's pending execution records to a canceled state inline and the projection counts them on the next read.
Why: a client reconciling a cancel — counting how many devices actually abandoned the job versus how many were merely never reached — is told a device cancelled the job when, in AWS, no per-thing cancellation has been accounted for at that point. Cancellation-audit and rollback tooling over-reports affected devices.
Fix: the same job-progress projection plus CancelJob's handling of pending executions — the cancel must settle the job's status without immediately crediting each target to numberOfCanceledThings.
Traces: iot-cancel-job-reason-code-length-bound#task#6.

## Evidence
Replay of fixture iot-cancel-job-reason-code-length-bound (service iot, operation DescribeJob, HTTP 200 both expected and actual — the divergence is entirely in the serialized body):

Cause 1 — step task#4 (DescribeJob after CreateJob):
  Expected (recorded AWS): $.job.jobProcessDetails.numberOfQueuedThings = 0
  Actual (emulator):       $.job.jobProcessDetails.numberOfQueuedThings = 1
  Replay detail: "$.job.jobProcessDetails.numberOfQueuedThings: value_mismatch (expected 0, got 1)"

Cause 2 — step task#6 (DescribeJob after CancelJob):
  Expected (recorded AWS): $.job.jobProcessDetails.numberOfCanceledThings = 0
  Actual (emulator):       $.job.jobProcessDetails.numberOfCanceledThings = 1
  Replay detail: "$.job.jobProcessDetails.numberOfCanceledThings: value_mismatch (expected 0, got 1)"

No error code or message is involved: DescribeJob is a 200 in both cases and every other asserted member of the job matched. Model citation: Smithy com.amazonaws.iot#JobProcessDetails members numberOfQueuedThings ("The number of things that are awaiting execution of the job"), numberOfCanceledThings ("The number of things that cancelled the job") and processingTargets ("The target devices to which the job execution is being rolled out. This value will be null after the job execution has finished rolling out to all the target devices."), reached via DescribeJobResponse$job -> Job$jobProcessDetails; DescribeJob http GET /jobs/{jobId} code 200; CancelJob http PUT /jobs/{jobId}/cancel code 200. Current projection site: services/service-com-amazonaws-iot-awsiotservice/src/ops/describe_job.rs:195-207 (pending executions are locked, timed-out rows settled, then crate::state::to_job(job, &pending) folds the execution rows onto the counters).

## Steps to Reproduce
1. iot.CreateThing(thingName=<thing>) and note its thingArn.
2. iot.CreateJob(jobId=<jobId>, targets=[<thingArn>], document='{"operation":"report-firmware"}', targetSelection='SNAPSHOT').
3. Immediately iot.DescribeJob(jobId=<jobId>) and read job.jobProcessDetails.
   OBSERVED: numberOfQueuedThings == 1. EXPECTED (recorded AWS): numberOfQueuedThings == 0 — the rollout has not been projected onto any counter yet.
4. iot.CancelJob(jobId=<jobId>, reasonCode=<uppercase reason code>, comment=<comment>) -> 200.
5. Immediately iot.DescribeJob(jobId=<jobId>) again and read job.jobProcessDetails.
   OBSERVED: numberOfCanceledThings == 1. EXPECTED (recorded AWS): numberOfCanceledThings == 0 — the job is CANCELED but no per-thing cancellation has been counted.
Replay the bound fixture steps to confirm: iot-cancel-job-reason-code-length-bound#task#4 and iot-cancel-job-reason-code-length-bound#task#6.
