Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__logs.batch-sequential-array-children-run-one-at-a-time-in-index-order
Issue-Finder-Service: com.amazonaws.batch#AWSBatchV20160810
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: e80225174aab21d507e5698ad8a796d40f1500af

# batch__logs: a SEQUENTIAL array job never dispatches its children, so the parent never settles and the one-at-a-time ascending-index execution and per-child awslogs streams are never produced

> _Note: this issue was identified against the code base at commit `e80225174aab21d507e5698ad8a796d40f1500af`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
One net-new root cause, grounded in the single failing check the suite lists under `### batch__logs` that it marked neither ALREADY FILED nor OWNED by an open issue. The other three batch__logs failures in this replay are marked OWNED and were skipped.

Why this is not already covered: a chain of open issues describes this same scenario — 20261225T205038Z-batch-logs-a-sequential-array-job-never-dispatches.md, 20261211T183025Z-batch-logs-a-sequential-array-job-never-expands.md, 20261202T015042Z-batch-logs-a-sequential-array-job-s-failing.md, 20261124T031653Z-batch-logs-in-a-sequential-array-job-no.md and 20261104T041055Z-batch-logs-array-job-submission-is-unimplemented-and.md. The replay nonetheless reports this check UNOWNED, so a fixer closing any of them would never re-replay it; it is reported here with the check id in trace_ids so the replay key is carried.

Cause 1 of 1: SubmitJob with arrayProperties.size=N and dependsOn=[{type:SEQUENTIAL}] is accepted but the array never expands into running children, so neither the parent's terminal status and arrayProperties.statusSummary, nor any child's index / exitCode / awslogs stream, nor the ascending-index serialisation is ever observable.

AWS: Smithy com.amazonaws.batch#SubmitJob — POST /v1/submitjob, success 200 {jobArn,jobName,jobId}; modeled errors only ClientException (400) and ServerException (500) — there is no refusal for this input, so it must be honoured. Input `arrayProperties` targets ArrayProperties{size:Integer} ("The size of the array job"); `dependsOn` targets JobDependencyList of JobDependency{jobId,type} where type is ArrayJobDependency [N_TO_N, SEQUENTIAL] — a JobDependency carrying only `type` and no `jobId` is the sequential-array form, i.e. the dependency holds between the children of that very submission. DescribeJobs (POST /v1/describejobs) returns ArrayPropertiesDetail whose `statusSummary` is "A summary of the number of array job children in each available job status. This parameter is returned for parent array jobs" (ArrayJobStatusSummary: map of JobStatus [SUBMITTED, PENDING, RUNNABLE, STARTING, RUNNING, SUCCEEDED, FAILED] to Integer), whose `size` is the array size on the parent and whose `index` is "The job index within the array that's associated with this job. This parameter is returned for array job children". ListJobs (POST /v1/listjobs) accepts `arrayJobId` to enumerate those children. Recorded behavior for the end-to-end: with a MANAGED/FARGATE compute environment whose maxvCpus greatly exceeds the children's combined vCPU requirement (so capacity is NOT what serialises them), each child is addressable as `<arrayJobId>:<index>`, runs its own container with AWS_BATCH_JOB_ARRAY_INDEX expanded inside it, reports its own distinct awslogs logStreamName on `container`, exits 0 (container.exitCode 0) and reports arrayProperties.index == its own index; the parent settles SUCCEEDED with statusSummary.SUCCEEDED == size; the configured log group holds exactly those N streams and nothing else; and for every i>0 child i's first log event timestamp is at or after child i-1's last log event timestamp.

Emulator: nothing in the array ever runs. The check is killed at its budget — "the check timed out: its process outlived its 60s budget and was killed" — while still polling DescribeJobs, with no assertion evaluated. The parent never reaches a terminal JobStatus and carries no statusSummary, ListJobs enumerates no `<arrayJobId>:<index>` children, no child reports arrayProperties.index / container.exitCode / an awslogs logStreamName, and no stream or log event is ever created in the configured log group, so the ordering invariant cannot even be assessed. This is a convergence failure (no response at all), not a refusal: SubmitJob returns 200 and then the job state machine never advances.

Why: a client that models an ordered pipeline as one SEQUENTIAL array job depends on the children actually running, on each being individually describable as `<arrayJobId>:<index>`, and on step i never starting before step i-1 finished. Here the submission is accepted and then nothing happens, so any orchestration that waits on the parent's terminal status or tails a child's awslogs stream hangs indefinitely rather than completing or failing, and the ordering guarantee is neither honoured nor refusable.

Fix: the array-job expansion and scheduling behind SubmitJob in the Batch crate's job state machine and its DescribeJobs/ListJobs projections — create the `size` children at submission, gate each index on its predecessor reaching a terminal status when a SEQUENTIAL array dependency is present, run each child's container to completion recording container.exitCode and arrayProperties.index, roll the children's statuses into the parent's arrayProperties.statusSummary and terminal status, and create the per-child awslogs stream in the job definition's configured CloudWatch Logs group so the container's stdout is delivered there.

Traces: batch__logs.batch-sequential-array-children-run-one-at-a-time-in-index-order.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator built from this checkout: 329/357 checks passed (92.2%). Service heading `batch__logs` scored 6/10 (60%), 4 failed; three are marked OWNED and skipped, and the check below is the only batch__logs failure marked neither ALREADY FILED nor OWNED.

  [mismatch] batch__logs.batch-sequential-array-children-run-one-at-a-time-in-index-order
  Error: the check timed out: its process outlived its 60s budget and was killed

Expected (AWS), none of which was reached because the process was killed while polling:
  - DescribeJobs(parent) reaches status SUCCEEDED with arrayProperties.statusSummary accounting for every child as SUCCEEDED (statusSummary.SUCCEEDED == arrayProperties.size);
  - ListJobs across every JobStatus enumerates exactly the children `<arrayJobId>:<index>` for index 0..size-1;
  - each child reads SUCCEEDED with container.exitCode == 0 and arrayProperties.index == its own index;
  - each child reports its own distinct awslogs logStreamName, and that stream holds exactly that child's own two lines `BEGIN=<index>` then `END=<index>` (proving AWS_BATCH_JOB_ARRAY_INDEX was expanded inside the container, not echoed);
  - the configured log group settles holding exactly those streams and no others;
  - for every i>0, child i's `BEGIN=<i>` event timestamp >= child i-1's `END=<i-1>` event timestamp.

Actual (emulator): no job in the submission ever reaches a terminal JobStatus; no child is enumerated or describable; no log stream and no log event is created. The run is killed at the per-check cap.

The 60s cap is this run's harness budget and the concrete inputs (array size 3, 15s per-child dwell, 0.25 vCPU children, maxvCpus 4, generated role/queue/log-group names, event timestamps) are per-run values, not requirements. The requirement is that array children are dispatched at all, that each is describable with its own index, exit code and log stream, and that a SEQUENTIAL array dependency serialises them in ascending index order.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Create a CloudWatch Logs log group and an IAM Fargate task execution role.
3. CreateComputeEnvironment(type=MANAGED, state=ENABLED, computeResources={type: FARGATE, maxvCpus: 4, subnets:[...], securityGroupIds:[...]}) and poll DescribeComputeEnvironments to VALID; CreateJobQueue(state=ENABLED) over it and poll DescribeJobQueues to VALID. (4 vCPUs against three 0.25-vCPU children means capacity can never be what serialises them.)
4. RegisterJobDefinition requiring VCPU 0.25 / MEMORY 512 with an awslogs logConfiguration pointing at that log group and command `sh -c 'echo BEGIN=$AWS_BATCH_JOB_ARRAY_INDEX; sleep 15; echo END=$AWS_BATCH_JOB_ARRAY_INDEX'`.
5. SubmitJob with arrayProperties={size:3} and dependsOn=[{type:'SEQUENTIAL'}] (type only, no jobId). It returns 200 with a jobId.
6. Poll DescribeJobs on that jobId and on `<jobId>:0`, `<jobId>:1`, `<jobId>:2`; ListJobs with arrayJobId=<jobId> across every JobStatus; DescribeLogStreams / GetLogEvents on the log group.
7. Observe against the emulator: the parent never leaves its non-terminal status and carries no statusSummary, ListJobs enumerates no children, DescribeJobs on the child ids yields no index/exitCode/logStreamName, and the log group never receives a stream or a BEGIN=/END= event — the check's process is killed at its budget. In AWS the parent settles SUCCEEDED with statusSummary.SUCCEEDED == 3, each child is SUCCEEDED with exitCode 0 and index i and its own stream holding exactly `BEGIN=i` and `END=i`, and child i's BEGIN never predates child i-1's END.
8. Re-replay batch__logs.batch-sequential-array-children-run-one-at-a-time-in-index-order to confirm the fix.
