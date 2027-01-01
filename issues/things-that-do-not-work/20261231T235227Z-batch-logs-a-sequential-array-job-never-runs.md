Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__logs.batch-sequential-array-children-run-one-at-a-time-in-index-order
Issue-Key: batch__logs.batch-sequential-array-children-run-one-at-a-time-in-index-order|_await_group_settled#6|Timeout|return view
Issue-Finder-Service: com.amazonaws.batch#AWSBatchV20160810
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: 3f43fae84de8c91f62b221b84b38db09948708a8

# batch__logs: a SEQUENTIAL array job never runs its children one at a time in index order — the parent and children never settle, so no per-child index, exit code, awslogs stream or ordering is ever produced (1 cause)

> _Note: this issue was identified against the code base at commit `3f43fae84de8c91f62b221b84b38db09948708a8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
One net-new root cause, grounded in the one failing behavioral check the suite lists under `### batch__logs` that it marks neither ALREADY FILED nor OWNED (the other three batch__logs failures are OWNED by existing issues). The check is killed by the per-check budget (`Error: Check timed out after 60.0s`) before reaching any assertion.

Open issues on the neighbouring faces of this behavior do NOT carry this check's replay key and do not cover it: 20261124T031653Z-batch-logs-in-a-sequential-array-job-no.md (the NEGATIVE face — a failing child blocking its successors), 20261227T130357Z-batch-logs-a-sequential-array-job-still-never.md, 20261226T092008Z-batch-logs-a-sequential-array-job-never-dispatches-2f7082.md and 20261225T205038Z-batch-logs-a-sequential-array-job-never-dispatches.md. The POSITIVE ordering face reported here — every child SUCCEEDED, exactly one stream per child holding its own two lines, and child i's first line not predating child i-1's last — must be closed against THIS check.

=== Cause 1 of 1: array-job children are never expanded, dispatched or settled, so the SEQUENTIAL one-at-a-time ascending-index execution is unobservable ===

AWS: Smithy (com.amazonaws.batch#AWSBatchV20160810): `SubmitJob` POST /v1/submitjob takes `arrayProperties` (ArrayProperties.size) and `dependsOn` (JobDependency.type: ArrayJobDependency = [N_TO_N, SEQUENTIAL]); `ArrayPropertiesDetail.statusSummary` is "A summary of the number of array job children in each available job status" (returned for parent array jobs), `ArrayPropertiesDetail.size` is returned for the parent and `ArrayPropertiesDetail.index` is "The job index within the array that's associated with this job" (returned for array job children); `JobStatus` = [SUBMITTED, PENDING, RUNNABLE, STARTING, RUNNING, SUCCEEDED, FAILED]. Concretely: a size-N array job submitted with dependsOn=[{type:'SEQUENTIAL'}] onto a Fargate compute environment whose maxvCpus could run every child at once (so capacity is NOT what serialises them) runs its children strictly one at a time in ascending index order. The parent reaches SUCCEEDED with arrayProperties.statusSummary.SUCCEEDED == N; ListJobs across every status enumerates exactly the N children as `<arrayJobId>:<i>`; DescribeJobs on each child reports status SUCCEEDED, container.exitCode 0, arrayProperties.index == i, and container.logStreamName naming that child's OWN awslogs stream (N distinct streams, one per child, since each child runs its own container). Each stream holds exactly the lines that child's container printed, with $AWS_BATCH_JOB_ARRAY_INDEX expanded to that child's index, and the group holds exactly those N streams and nothing else. Ordering is the requirement the SEQUENTIAL dependency names: for every i>0, the timestamp of child i's FIRST event is not earlier than the timestamp of child i-1's LAST event.

Emulator: nothing in the array ever runs or settles. The check consumes its entire run budget polling and is killed without the parent array job reaching a terminal JobStatus, so none of the above is produced: no statusSummary accounting for the children, no child enumerated by ListJobs, no per-child arrayProperties.index, no container.exitCode 0, no per-child awslogs stream carrying the child's own expanded index, and therefore no timestamps against which the one-at-a-time ascending-index ordering could be checked at all.

Why: a client expresses an ordered pipeline (step i must not start before step i-1 finished) as a single array submission with a SEQUENTIAL dependency, instead of N submissions chained by hand. Against this emulator that submission yields a parent that never terminates and children that never exist, so the ordering guarantee the client bought is not merely wrong but unobservable: any poller waiting on the parent's statusSummary or on `<arrayJobId>:<i>` hangs until its own timeout, and per-child log collection keyed on container.logStreamName finds nothing.

Fix: the array-job expansion and child scheduling behind SubmitJob (expand arrayProperties.size into addressable `<jobId>:<index>` children, gate each index on its predecessor reaching a terminal state under a SEQUENTIAL array dependency, run one container per child), the job-state advance that must carry each child to SUCCEEDED with container.exitCode 0, the parent's arrayProperties.statusSummary roll-up, and the awslogs integration that must open one stream per child container and deliver that container's own output to it.

Traces: behavioral check batch__logs.batch-sequential-array-children-run-one-at-a-time-in-index-order.

## Evidence
Behavioral suite simparity-behavioral-aws-v1: 358/375 passed (95.5%); service heading `### batch__logs` 6/10 (60%), 4 failed — three OWNED by existing issues, this one marked neither ALREADY FILED nor OWNED.

  [mismatch] batch__logs.batch-sequential-array-children-run-one-at-a-time-in-index-order
  Error: Check timed out after 60.0s

Expected (AWS), from the check body (array size N on a FARGATE compute environment with maxvCpus=4 against 0.25-vCPU children, each child running `sh -c 'echo BEGIN=$AWS_BATCH_JOB_ARRAY_INDEX; sleep <s>; echo END=$AWS_BATCH_JOB_ARRAY_INDEX'`):
  - the parent reaches a terminal status and it is SUCCEEDED, with arrayProperties.statusSummary['SUCCEEDED'] == N;
  - ListJobs enumerated across every status returns exactly the N children `<arrayJobId>:0..N-1`;
  - each child: status SUCCEEDED, container.exitCode == 0, arrayProperties.index == i, container.logStreamName present, and the N stream names are distinct;
  - each child's stream holds exactly ['BEGIN=<i>', 'END=<i>'] — the container's own output with the array index expanded, not the command echoed back and not an unexpanded $AWS_BATCH_JOB_ARRAY_INDEX;
  - the log group (owned by the check alone) holds exactly those N streams;
  - for every i>0: timestamp(BEGIN=<i>) >= timestamp(END=<i-1>).
  Actual: `Error: Check timed out after 60.0s` — the parent never reaches a terminal JobStatus and no child is ever expanded, so not one of those observables exists.

The 60 s figure is this run's harness budget; the array size, sleep duration and vCPU figures are the check's inputs. The requirement is that array children are expanded and dispatched at all, that each reports its own index/exit code/stream, and that a SEQUENTIAL dependency serialises them in ascending index order.

## Steps to Reproduce
1. Create a CloudWatch log group owned by the run and an IAM Fargate task execution role.
2. Create a MANAGED/FARGATE compute environment with computeResources.maxvCpus=4 and poll DescribeComputeEnvironments to VALID; create an ENABLED job queue (priority 10) on it and poll DescribeJobQueues to VALID. (4 vCPUs against 0.25-vCPU children means capacity is never what serialises them.)
3. RegisterJobDefinition: type container, platformCapabilities ['FARGATE'], resourceRequirements VCPU 0.25 / MEMORY 512, logConfiguration awslogs into that group, command `sh -c 'echo BEGIN=$AWS_BATCH_JOB_ARRAY_INDEX; sleep <s>; echo END=$AWS_BATCH_JOB_ARRAY_INDEX'`.
4. SubmitJob once with arrayProperties={size: N} and dependsOn=[{type: 'SEQUENTIAL'}].
5. Poll DescribeJobs on the returned parent jobId until terminal: AWS reaches SUCCEEDED with arrayProperties.statusSummary.SUCCEEDED == N. Against the emulator this never happens inside the run budget.
6. ListJobs on the queue across every JobStatus: AWS enumerates exactly `<arrayJobId>:0..N-1`.
7. DescribeJobs each child: SUCCEEDED, container.exitCode 0, arrayProperties.index == i, container.logStreamName set and distinct per child.
8. GetLogEvents each child's stream: exactly ['BEGIN=<i>', 'END=<i>']; DescribeLogStreams on the group lists exactly the N streams.
9. Compare timestamps: for every i>0, BEGIN=<i> is not earlier than END=<i-1>. Against the emulator steps 6-9 cannot be run at all, because no child exists.
