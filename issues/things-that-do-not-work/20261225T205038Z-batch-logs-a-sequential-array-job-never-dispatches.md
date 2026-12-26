Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__logs.batch-sequential-array-children-run-one-at-a-time-in-index-order
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: 3df4477c35dea402f5511e4a0fb58b9eeae797e8

# batch__logs: a SEQUENTIAL array job never dispatches its children, so the one-at-a-time, index-ordered execution and the per-child log streams are never produced

> _Note: this issue was identified against the code base at commit `3df4477c35dea402f5511e4a0fb58b9eeae797e8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
One net-new root cause, grounded in the single failing behavioral check the suite lists under `### batch__logs` that it marks neither ALREADY FILED nor OWNED. Every other batch__logs failure in this replay is OWNED by an existing issue and is skipped.

Related open issues that do NOT carry this check's replay key and therefore do not cover it: 20261104T041055Z-batch-logs-array-job-submission-is-unimplemented-and.md (names this check among its traces but was raised against the arrayProperties NotImplemented refusal, which the emulator no longer serves — the submission now succeeds and simply never progresses), 20261124T031653Z-batch-logs-in-a-sequential-array-job-no.md (the NEGATIVE face: a failing child's exit code and the blocking of its successors), 20261107T153156Z-batch-logs-a-placed-batch-job-ends-failed.md, and the maxvCpus-capacity family (e.g. 20261225T171538Z-batch-logs-a-maxvcpus-1-fargate-compute-environment-a04530.md). None of them states the positive SEQUENTIAL-ordering contract reported here.

Cause 1 of 1: an array job submitted with a SEQUENTIAL array dependency never expands into running children, so neither the parent's terminal status and statusSummary, nor the per-child index/exit code/log stream, nor the strict index ordering of the children is ever observable.

AWS: Smithy com.amazonaws.batch#SubmitJob — POST /v1/submitjob, success 200 {jobArn,jobName,jobId}; modeled errors only ClientException (400) and ServerException (500). Input member `arrayProperties` targets ArrayProperties{size:Integer}; `dependsOn` targets JobDependencyList of JobDependency{jobId,type}, where `type` is the ArrayJobDependency enum [N_TO_N, SEQUENTIAL]. A JobDependency carrying only `type` and no `jobId` is the sequential-array form: the dependency holds between the children of that same submission. DescribeJobs reports ArrayPropertiesDetail, whose `statusSummary` is documented as "A summary of the number of array job children in each available job status. This parameter is returned for parent array jobs" keyed by JobStatus [SUBMITTED, PENDING, RUNNABLE, STARTING, RUNNING, SUCCEEDED, FAILED], whose `size` is "The size of the array job", and whose `index` is "The job index within the array that's associated with this job. This parameter is returned for array job children". In AWS, a size-N array job with dependsOn=[{type:SEQUENTIAL}] submitted onto a compute environment whose maxvCpus far exceeds the children's combined requirement (so capacity is never the serialising factor) behaves as follows: each child is addressable as `<arrayJobId>:<index>` and is enumerable through ListJobs with arrayJobId; the children run strictly one at a time in ascending index order, so child i's first container output never predates child i-1's last; each child runs its own container, gets AWS_BATCH_JOB_ARRAY_INDEX exported into it, reports its own distinct awslogs logStreamName on `container`, exits 0 and reports container.exitCode 0 and arrayProperties.index == i; and the parent ends SUCCEEDED with arrayProperties.statusSummary.SUCCEEDED == N. The configured awslogs log group ends up holding exactly the N streams the children reported, each holding exactly that child's own two lines.

Emulator: nothing in the array ever runs. The check exhausts its entire run budget (`the check timed out: its process outlived its 60s budget and was killed`) polling DescribeJobs without the array parent or any child reaching a terminal JobStatus. Consequently none of the observable contract is produced: the parent never reads SUCCEEDED and never carries a statusSummary accounting for the children, ListJobs never enumerates `<arrayJobId>:0..N-1`, no child reports arrayProperties.index, container.exitCode or an awslogs logStreamName, no per-child stream is created in the configured log group, and no BEGIN=/END= container output is delivered — so the ordering guarantee itself cannot even be evaluated.

Why: a client that models an ordered pipeline as one SEQUENTIAL array job depends on the children actually running, on each child being individually describable by `<arrayJobId>:<index>`, and on step i never starting before step i-1 finished. Here the submission is accepted and then nothing happens: the job never settles, so any orchestration that waits on the parent's terminal status or tails a child's awslogs stream hangs forever instead of completing, and the ordering invariant a client relies on is neither honoured nor refusable.

Fix: the array-job expansion and scheduling behind SubmitJob in the batch crate's job state machine — create the `size` children on submission, gate each index on its predecessor reaching a terminal status when a SEQUENTIAL array dependency is present, run each child's container to completion recording container.exitCode and arrayProperties.index, roll the children's statuses into the parent's arrayProperties.statusSummary and terminal status, and create the per-child awslogs stream in the job definition's configured CloudWatch Logs group so the container's stdout is delivered there.

Traces: batch__logs.batch-sequential-array-children-run-one-at-a-time-in-index-order.

## Evidence
Behavioral replay simparity-behavioral-aws-v1 against this checkout: 1485/1613 passed (92.1%); service heading `batch__logs` 6/10 (60%), 4 failed. Three of those four are marked OWNED by existing issues and were skipped; the check below is the only batch__logs failure marked neither ALREADY FILED nor OWNED.

[mismatch] batch__logs.batch-sequential-array-children-run-one-at-a-time-in-index-order
  Error: the check timed out: its process outlived its 60s budget and was killed

  Expected (AWS), from the check body:
    - the array parent reaches SUCCEEDED and arrayProperties.statusSummary accounts for all children as SUCCEEDED;
    - ListJobs over every JobStatus enumerates exactly the children `<arrayJobId>:<index>` for index 0..size-1;
    - each child reads SUCCEEDED with container.exitCode == 0 and arrayProperties.index == its own index;
    - each child reports its own distinct awslogs stream, and that stream holds exactly its own two lines, `BEGIN=<index>` then `END=<index>` (i.e. AWS_BATCH_JOB_ARRAY_INDEX was expanded inside the container);
    - the configured log group settles holding exactly those streams and no others;
    - for every i > 0, child i's `BEGIN=<i>` event timestamp is >= child i-1's `END=<i-1>` event timestamp (strict one-at-a-time, ascending index order).
  Actual: no job in the submission ever reaches a terminal JobStatus and no log stream or log event is ever created, so every one of the above is absent. The check is killed while still polling.

The 60s figure is this run's harness budget, the array size (3), the per-child dwell (15s), the 0.25-vCPU child requirement and the maxvCpus=4 compute environment are the check's inputs — deliberately chosen so capacity is NOT what serialises the children. The requirement is that array children are dispatched at all, that each is describable with its own index/exit code/log stream, and that a SEQUENTIAL array dependency serialises them in ascending index order.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Create a CloudWatch Logs log group and an IAM Fargate task execution role.
3. CreateComputeEnvironment type MANAGED / FARGATE with computeResources.maxvCpus=4 and poll it to VALID; create an ENABLED job queue on it and poll to VALID. (4 vCPUs against three 0.25-vCPU children means capacity can never be the reason the children serialise.)
4. RegisterJobDefinition requiring VCPU 0.25 / MEMORY 512 with an awslogs logConfiguration pointing at that log group and command `sh -c 'echo BEGIN=$AWS_BATCH_JOB_ARRAY_INDEX; sleep 15; echo END=$AWS_BATCH_JOB_ARRAY_INDEX'`.
5. SubmitJob with arrayProperties={size:3} and dependsOn=[{type:'SEQUENTIAL'}] (type only, no jobId).
6. Poll DescribeJobs on the returned jobId and on `<jobId>:0`, `:1`, `:2`; ListJobs with arrayJobId=<jobId> across every JobStatus; DescribeLogStreams / GetLogEvents on the log group.
7. Observe: the parent never leaves its non-terminal status and carries no statusSummary, ListJobs enumerates no children, DescribeJobs on the child ids yields no index/exitCode/logStreamName, and the log group never receives a stream or a BEGIN=/END= event — the run budget is exhausted while polling. In AWS the parent settles SUCCEEDED with statusSummary.SUCCEEDED == 3, each child is SUCCEEDED with exitCode 0, index i and its own stream containing exactly `BEGIN=i` and `END=i`, and child i's BEGIN never predates child i-1's END.
8. Re-replay the check id in trace_ids to confirm the fix.
