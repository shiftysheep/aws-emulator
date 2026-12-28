Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__logs.batch-sequential-array-children-run-one-at-a-time-in-index-order
Issue-Finder-Service: com.amazonaws.batch#AWSBatchV20160810
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: 24404eff6b9d7f7021b62ac29e478bf65614c1c9

# batch__logs: a SEQUENTIAL array job still never expands or dispatches its children, so the one-at-a-time ascending-index ordering and the per-child awslogs streams reach no verdict

> _Note: this issue was identified against the code base at commit `24404eff6b9d7f7021b62ac29e478bf65614c1c9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Cause 1 of 1: a 3-wide array job submitted with dependsOn=[{"type":"SEQUENTIAL"}] never settles, so neither the serialised execution nor the per-child log streams are ever observable. Open issues 20261226T152814Z-batch-logs-a-sequential-array-job-never-expands-da458e.md, 20261226T092008Z-batch-logs-a-sequential-array-job-never-dispatches-2f7082.md and 20261226T220720Z-batch-logs-2-causes-a-job-killed-at.md describe this same scenario class but none of them carries this check's replay key, so it is filed here and named against them.

AWS: SubmitJob with arrayProperties={"size": 3} and dependsOn=[{"type": "SEQUENTIAL"}] (a dependency with a type and no jobId — the documented sequential-array form) expands the submission into children addressed <parentJobId>:<index> for index 0..size-1. The children run strictly one at a time in ascending index order even on capacity that could run them all at once (here maxvCpus=4 against 3 x 0.25-vCPU Fargate children), so child i's first container output cannot predate child i-1's last. When every child's container exits 0, the parent reads status SUCCEEDED and arrayProperties.statusSummary.SUCCEEDED equals the array size; ListJobs across every status enumerates exactly size children; DescribeJobs on each child reports status SUCCEEDED, container.exitCode 0 and arrayProperties.index == i; each child runs its own container and therefore writes its OWN awslogs stream, and the job's log group holds exactly those streams and nothing else. Smithy: SubmitJob.arrayProperties -> ArrayProperties, SubmitJob.dependsOn -> JobDependencyList of JobDependency{jobId, type: ArrayJobDependency incl. SEQUENTIAL}; the ordering and expansion themselves are recorded behavior only.

Emulator: no verdict is reached — the check's process outlives its 60s budget and is killed. The array parent never reaches a terminal status, so none of the downstream facts (child enumeration, per-child index/exitCode, distinct awslogs streams, BEGIN=i/END=i timestamps, group contents) is ever produced.

Why: a client cannot use SEQUENTIAL array dependencies at all — a submitted array never completes, so waiters block until their own timeout, no per-child log stream exists to read, and any pipeline that fans out ordered shards through one array job (and reads per-child logs) is dead rather than merely slow.

Fix: the Batch job-scheduling state in the emulator — array-job expansion in the SubmitJob handler (materialise <parent>:<index> children and the parent's arrayProperties.statusSummary), the SEQUENTIAL dependency gate that releases child i only once child i-1 is terminal, the dispatcher that moves children RUNNABLE -> STARTING -> RUNNING -> SUCCEEDED, and the awslogs stream-per-container wiring that publishes each child's logStreamName into container.logStreamName and its events into the configured log group.

Traces: batch__logs.batch-sequential-array-children-run-one-at-a-time-in-index-order (verdict: mismatch, killed at its 60s budget).

## Evidence
Expected (AWS): after SubmitJob(arrayProperties={size:3}, dependsOn=[{type:"SEQUENTIAL"}]) the parent reaches SUCCEEDED with arrayProperties.statusSummary.SUCCEEDED == 3; ListJobs enumerates children <parent>:0, <parent>:1, <parent>:2; each child reads status SUCCEEDED, container.exitCode 0, arrayProperties.index == its index and a distinct awslogs stream holding exactly its two lines BEGIN=<index> and END=<index>; for every i>0, the timestamp of BEGIN=i is >= the timestamp of END=i-1 (strict serialisation in index order).
Actual (emulator): none of this is observable — the parent never reaches a terminal status and the check is killed at its budget. Replay reports "[mismatch] batch__logs.batch-sequential-array-children-run-one-at-a-time-in-index-order / Error: the check timed out: its process outlived its 60s budget and was killed".

## Steps to Reproduce
1. CreateLogGroup for the job's awslogs driver and create a Fargate compute environment with maxvCpus=4 plus a job queue over it; wait for both VALID.
2. RegisterJobDefinition (Fargate container, 0.25 vCPU) with command ["sh","-c","echo BEGIN=$AWS_BATCH_JOB_ARRAY_INDEX; sleep 15; echo END=$AWS_BATCH_JOB_ARRAY_INDEX"] and logConfiguration awslogs -> that group.
3. SubmitJob with arrayProperties={"size":3} and dependsOn=[{"type":"SEQUENTIAL"}].
4. Poll DescribeJobs on the returned jobId until terminal — expect SUCCEEDED with arrayProperties.statusSummary.SUCCEEDED == 3.
5. ListJobs (all statuses) under the array job and DescribeJobs each <parent>:<index>; expect index, exitCode 0 and a distinct logStreamName each.
6. GetLogEvents per child stream and compare BEGIN=i against END=i-1 timestamps.
Replay: run_behavioral_suite and re-run check batch__logs.batch-sequential-array-children-run-one-at-a-time-in-index-order.
