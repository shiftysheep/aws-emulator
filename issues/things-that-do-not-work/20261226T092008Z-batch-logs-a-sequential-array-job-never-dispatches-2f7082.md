Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__logs.batch-sequential-array-children-run-one-at-a-time-in-index-order
Issue-Finder-Service: com.amazonaws.batch#AWSBatchV20160810
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: 64cd87655dd85e505439c295e6a2b2fe2cfbb2fe

# batch__logs: a SEQUENTIAL array job never dispatches its children, so the parent never settles and the one-at-a-time ascending-index ordering, per-child indexes and per-child log streams are never produced (1 cause)

> _Note: this issue was identified against the code base at commit `64cd87655dd85e505439c295e6a2b2fe2cfbb2fe`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
One net-new root cause, grounded in the one failing behavioral check the suite lists under `### batch__logs` that it marks neither ALREADY FILED nor OWNED.

Related open issues that look similar but do NOT carry this check's replay key (the suite did not mark this check OWNED by any of them, because a check killed at its time budget yields no stack frame to key on): 20261124T031653Z-batch-logs-in-a-sequential-array-job-no.md, 20261202T015042Z-batch-logs-a-sequential-array-job-s-failing.md, 20261211T183025Z-batch-logs-a-sequential-array-job-never-expands.md, 20261225T205038Z-batch-logs-a-sequential-array-job-never-dispatches.md, 20261226T040956Z-batch-logs-a-sequential-array-job-never-dispatches-658c23.md and 20261226T081000Z-batch-logs-a-sequential-array-job-s-children--r2.md. Those report the NEGATIVE face (a failing child's exit code and its blocked successors); the cause reported here is the POSITIVE ordering face — that the children run at all, strictly one at a time, in ascending index order, each with its own awslogs stream. If a fixer closes this by the same change, say so explicitly.

=== Cause 1 of 1: array-job children under a SEQUENTIAL dependency are never expanded or dispatched, so the array parent never reaches a terminal status ===

AWS: Smithy (com.amazonaws.batch): `SubmitJob` accepts `arrayProperties` (`ArrayProperties.size`, "The size of the array job") and `dependsOn` (`JobDependencyList` of `JobDependency{jobId, type}`, where `type` is the `ArrayJobDependency` enum [N_TO_N, SEQUENTIAL]); a `JobDependency` carrying a `type` and NO `jobId` is the sequential-array form, i.e. the dependency holds between the children of this very submission. DescribeJobs returns `ArrayPropertiesDetail`, whose `statusSummary` is "A summary of the number of array job children in each available job status" (returned for parent array jobs) and whose `index` is "The job index within the array that's associated with this job" (returned for array job children). In AWS, a size-N array job with `dependsOn=[{type: SEQUENTIAL}]` submitted onto a compute environment whose maxvCpus can hold every child at once (so capacity is demonstrably NOT what serialises them) expands into N children addressable as `<arrayJobId>:<index>`, runs them strictly one after another in ascending index order, and settles the parent to SUCCEEDED with `arrayProperties.statusSummary.SUCCEEDED == N` once every child exits 0. Each child is a separate container execution: DescribeJobs reports `arrayProperties.index == i`, `container.exitCode == 0`, and its OWN awslogs stream, so the N children have N distinct stream names and child i's first logged line follows child i-1's last.

Emulator: nothing in the array ever runs. The check is killed at its time budget ("the check timed out: its process outlived its 60s budget and was killed") while polling DescribeJobs on the array parent for a terminal status. The parent never reaches SUCCEEDED, `arrayProperties.statusSummary` never accounts for the children, ListJobs across every status never enumerates `<arrayJobId>:0..N-1`, no child reports `arrayProperties.index`, `container.exitCode` or an awslogs stream, and consequently the one-at-a-time ascending-index ordering has no observable form at all. The absence is not slowness of one container: a child under this scenario sleeps for a fixed short dwell and the whole N-child sequence fits comfortably inside the budget on real AWS.

Why: a client that expresses an ordered pipeline as a single SEQUENTIAL array job gets no pipeline. Submission succeeds and returns a jobId, but the work never executes, the parent never terminates, no child is addressable, no index is reported and nothing is logged — so any orchestration that waits on the array parent (a poller, a Step Functions `.sync` task, a CI gate) hangs forever instead of completing, and every downstream effect the children were supposed to produce is simply missing.

Fix: the array-job expansion and child-scheduling path behind SubmitJob, together with the job-attempt state that DescribeJobs/ListJobs read — expand `arrayProperties.size` into N child jobs with `arrayProperties.index` set, gate each index on the termination of its predecessor when `dependsOn` carries `type=SEQUENTIAL` with no `jobId`, run each child as its own container with its own awslogs stream, and roll the children's terminal statuses up into the parent's `arrayProperties.statusSummary` and final status.

Traces: batch__logs.batch-sequential-array-children-run-one-at-a-time-in-index-order.

## Evidence
Suite: 328/357 passed (91.9%); service `batch__logs` 6/10 (60%), 4 failed. Three of those were OWNED by existing issues; the one below was marked neither ALREADY FILED nor OWNED.

[mismatch] batch__logs.batch-sequential-array-children-run-one-at-a-time-in-index-order
  Expected (AWS), from the check body:
    - the array parent reaches SUCCEEDED with arrayProperties.statusSummary.SUCCEEDED == <array size>;
    - ListJobs across every status enumerates exactly <array size> children named `<arrayJobId>:<i>`;
    - DescribeJobs on each child returns status SUCCEEDED, container.exitCode == 0 and arrayProperties.index == i;
    - each child reports its OWN awslogs stream (the stream names are all distinct), and child i's first logged line follows child i-1's last — the children never overlap, on a compute environment sized to run them all at once.
  Actual: `Error: the check timed out: its process outlived its 60s budget and was killed` — the array parent never reaches a terminal JobStatus, so none of the above exists: no statusSummary roll-up, no enumerable children, no per-child index, exit code or stream, and therefore no observable ordering.

The 60s figure is this run's harness budget, and the array size / per-child dwell / vCPU numbers are the check's inputs; the requirement is that a SEQUENTIAL array job expands and dispatches its children at all, one at a time in ascending index order, and settles its parent.

## Steps to Reproduce
1. Create a CloudWatch log group and an IAM Fargate task-execution role.
2. CreateComputeEnvironment MANAGED/FARGATE with computeResources.maxvCpus large enough to run every child at once (e.g. 4 vCPUs against 0.25-vCPU children) and poll to VALID; CreateJobQueue ENABLED on it and poll to VALID.
3. RegisterJobDefinition with awslogs logging to that log group and command `sh -c 'echo BEGIN=$AWS_BATCH_JOB_ARRAY_INDEX; sleep <dwell>; echo END=$AWS_BATCH_JOB_ARRAY_INDEX'`.
4. SubmitJob with arrayProperties={size: 3} and dependsOn=[{type: 'SEQUENTIAL'}] (a type with no jobId).
5. Poll DescribeJobs on the returned array jobId for a terminal status, then ListJobs (arrayJobId filter, every status) and DescribeJobs on `<arrayJobId>:0`, `:1`, `:2`.
6. Observe: the parent never becomes terminal and no child is ever produced or dispatched. In AWS the parent reaches SUCCEEDED with statusSummary.SUCCEEDED == 3, each child reports its index and exitCode 0, and the three children's log streams show strictly non-overlapping, index-ordered execution.
