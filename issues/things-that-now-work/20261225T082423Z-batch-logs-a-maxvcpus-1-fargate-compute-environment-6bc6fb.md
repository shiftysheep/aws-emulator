Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__logs.batch-maxvcpus-cap-holds-second-job-runnable-then-runs-it batch__logs.batch-sequential-array-children-run-one-at-a-time-in-index-order
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: 7b231beae2b2e9c98f493f19d8a4a070e475f6c2

# batch__logs: a maxvCpus=1 Fargate compute environment never serialises two 1-vCPU jobs — the first job never reaches RUNNING, so the RUNNABLE hold, the ListJobs backlog and the post-release run are never observable

> _Note: this issue was identified against the code base at commit `7b231beae2b2e9c98f493f19d8a4a070e475f6c2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Cause 1 of 1: with a Fargate compute environment capped at maxvCpus=1 and a 1-vCPU job definition, two submitted jobs never progress through Batch's placement state machine inside the check's budget, so neither the RUNNING occupancy, the second job's RUNNABLE hold, nor its release after the first SUCCEEDS can be observed.

Related open issues describe the same scenario but the replay report does not mark this check as owned by any of them, so it is filed here and they are named rather than assumed to cover it: 20261225T020606Z-batch-logs-a-maxvcpus-1-compute-environment-never-29be94.md, 20261224T160041Z-batch-logs-a-maxvcpus-1-fargate-compute-environment-a00637.md, 20261224T010239Z-batch-logs-a-maxvcpus-1-fargate-compute-environment-eb46fc.md, 20261223T223035Z-batch-logs-a-maxvcpus-1-compute-environment-never-b21a3d.md, 20261223T192956Z-batch-logs-a-maxvcpus-1-fargate-compute-environment.md, 20261223T171704Z-batch-logs-the-maxvcpus-1-placement-serialisation-scenario.md, 20261223T031010Z-batch-logs-the-maxvcpus-capacity-cap-never-serialises.md, 20261221T203115Z-batch-logs-the-maxvcpus-capacity-cap-scenario-still.md, 20261203T014434Z-batch-logs-the-maxvcpus-capacity-cap-scenario-reaches.md. A fixer closing this cause should treat them as the same root cause.

AWS: Smithy (com.amazonaws.batch#AWSBatchV20160810) models SubmitJob (POST /v1/submitjob, 200, errors ClientException 400 / ServerException 500) and ListJobs (POST /v1/listjobs, jobStatus: JobStatus enum SUBMITTED|PENDING|RUNNABLE|STARTING|RUNNING|SUCCEEDED|FAILED, paginated on nextToken/jobSummaryList). The model itself says nothing about admission control; the placement rule is AWS Batch's documented scheduler behavior plus recorded behavior: a job whose resourceRequirements fit the compute environment's remaining capacity is placed and advances SUBMITTED -> PENDING -> RUNNABLE -> STARTING -> RUNNING -> SUCCEEDED; a job that does not fit WAITS in RUNNABLE (reported by ListJobs with jobStatus='RUNNABLE', with no startedAt and no log stream content) until capacity frees, and is then placed and run. With maxvCpus=1 and two 1-vCPU jobs this serialises the two executions: the second container's first log event is no earlier than the first container's last, each job writes its own awslogs stream named from the job definition's awslogs-stream-prefix ('batch/...'), and both end SUCCEEDED with container.exitCode 0.

Emulator: the sequence reaches no assertable state. The setup calls (CreateComputeEnvironment maxvCpus=1, CreateJobQueue, RegisterJobDefinition with VCPU='1'/MEMORY='2048' and an awslogs logConfiguration, and SubmitJob) are accepted, but the first job never reads RUNNING (nor any terminal status, which would have failed the assertion immediately), so the whole budget is consumed in the status wait and the process is killed: 'the check timed out: its process outlived its 60s budget and was killed'. Nothing is therefore observable about capacity accounting, the RUNNABLE backlog in ListJobs, capacity release on completion, or the per-job awslogs streams.

Why: a client that relies on Batch's vCPU admission control — queue-depth monitoring, cost caps, or serialising jobs that share an external resource — gets no usable signal. It cannot see a job waiting in RUNNABLE for capacity, cannot see the hand-off when the running job completes, and gets no per-job container output; any orchestration that polls DescribeJobs for RUNNING/SUCCEEDED hangs instead of completing.

Fix: the batch service's job scheduler/state machine and its awslogs delivery (the SubmitJob handler's placement path and the job state advance in the batch crate's state): account each job's VCPU resourceRequirement against the compute environment's maxvCpus, advance a placed job through STARTING/RUNNING to SUCCEEDED with exitCode 0, keep an unplaceable job in RUNNABLE and report it under ListJobs(jobStatus='RUNNABLE'), and release the capacity on completion so the held job is then placed and writes its own 'batch/...' log stream.

Traces: batch__logs.batch-maxvcpus-cap-holds-second-job-runnable-then-runs-it. (Every other batch__logs failure in this run is marked OWNED by an existing issue and is not part of this cause.)

## Evidence
Failing check batch__logs.batch-maxvcpus-cap-holds-second-job-runnable-then-runs-it, verdict: mismatch. Error: 'the check timed out: its process outlived its 60s budget and was killed'.

Expected (AWS): describe_jobs on the first SubmitJob reports status 'RUNNING' while it occupies the maxvCpus=1 environment; the second job is reported only in {SUBMITTED, PENDING, RUNNABLE} during that window and appears in list_jobs(jobQueue=..., jobStatus='RUNNABLE'); after the first job reaches SUCCEEDED with container.exitCode 0 the second is placed, reaches SUCCEEDED, and its own stream holds exactly ['BEGIN=SECOND', 'DONE=SECOND'] with its first event timestamp >= the first stream's 'DONE=FIRST' timestamp.

Actual (emulator): no status assertion was ever reached — the first job never reported RUNNING or any terminal status before the budget expired, so no RUNNABLE hold, no ListJobs backlog membership, no SUCCEEDED transition and no log-stream content were produced. (The 60s budget value and the kill are harness facts; the divergence asserted here is the absence of any job state transition, not the timing of one run.)

## Steps to Reproduce
1. logs.create_log_group for the awslogs destination; iam.create_role for the Fargate task execution role (ecr:GetAuthorizationToken/BatchGetImage, logs:CreateLogStream, logs:PutLogEvents).
2. batch.create_compute_environment (type MANAGED, FARGATE) with computeResources.maxvCpus=1, then batch.create_job_queue bound to it; wait for VALID.
3. batch.register_job_definition (type container, platformCapabilities FARGATE) with resourceRequirements VCPU='1', MEMORY='2048', command ['sh','-c','echo BEGIN=$MARKER; sleep $HOLD; echo DONE=$MARKER'] and logConfiguration awslogs -> the log group with an awslogs-stream-prefix.
4. batch.submit_job with containerOverrides.environment MARKER=FIRST, HOLD=150; poll batch.describe_jobs until status is RUNNING or terminal.
5. While the first is RUNNING, batch.submit_job the same definition with MARKER=SECOND, HOLD=1; poll batch.describe_jobs on both and batch.list_jobs(jobQueue=..., jobStatus='RUNNABLE').
6. Wait for both jobs to reach a terminal status and read their log streams with logs.get_log_events.
7. AWS: first RUNNING then SUCCEEDED (exitCode 0); second held in RUNNABLE and listed there, then SUCCEEDED with exactly BEGIN=SECOND/DONE=SECOND in its own stream, starting no earlier than the first stream's DONE=FIRST. Emulator: the first job never reports RUNNING or a terminal status, so none of these is observable.

## What was fixed, and the residual

Fixed: the hold itself. A placed job's RUNNING window is this emulator's bounded reading of the
seconds its container's program names, and that bound now covers the time a client takes to FIND
the holder running at its own polling cadence as well as the window it then samples the hold over
(the Amazon ECS crate's `wait_ceiling` cap, raised from nine spans of a standalone task's work to
ten). Before, a client that discovered the holder on a ten-second read had exactly one sample too
few: the holder left RUNNING inside its observation window, so the capacity read as free and the
second job's RUNNABLE status said nothing about capacity. The whole sequence this report describes
— the holder reaching RUNNING, the second job held in RUNNABLE and listed by
`ListJobs(jobQueue, jobStatus="RUNNABLE")` for the whole occupancy, the holder settling SUCCEEDED
with `container.exitCode` 0, the second job then placed on the freed vCPU and settling the same
way, each job's own `batch/...` stream holding exactly its own two lines with the second stream's
first event no earlier than the first stream's last — is driven end to end by
`services/service-com-amazonaws-batch-awsbatchv20160810/tests/all/capacity_cap_serialises_two_jobs_for_a_watching_client.rs`,
and the bound itself by `capacity_hold_outlasts_a_polling_clients_discovery.rs` beside it.

RESIDUAL: the recorded check still ends `Check timed out after 60.0s`, now in a later frame. The
sequence it drives costs, in the CLIENT's own polling and before any span of this emulator, about
ten seconds to discover the holder running, twenty seconds of sampling, one more poll tick on the
released job's verdict and one poll tick each for the compute environment and the job queue to
leave `CREATING` — a transient status a caller reading straight after a create has to be able to
observe, so it cannot be collapsed. Measured end to end against Batch, Amazon ECS, Amazon EC2,
CloudWatch Logs and IAM over one engine, the whole sequence including the estate's teardown takes
about 35 s, of which some 30 s is the holder's own occupancy that the check requires to be there.
Shortening the emulator's spans below their present values is what re-introduces the divergence
above, so the remaining distance is the check's wall clock rather than a behaviour this emulator
does not have.
