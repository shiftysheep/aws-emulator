Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
Issue-Finder-Service: com.amazonaws.batch#AWSBatchV20160810
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.s3#AmazonS3
Issue-Commit: 2ae31ff15afc8bf00f137159c954764115e45082

# batch__s3: a 24-wide Batch array job never settles, so the per-shard S3 writes, the wave draining under maxvCpus and the jobRole out-of-scope PUT denial are never observable

> _Note: this issue was identified against the code base at commit `2ae31ff15afc8bf00f137159c954764115e45082`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Cause 1 of 1: a 24-wide Batch array job submitted to a MANAGED/FARGATE queue with maxvCpus=4 never reaches an observable terminal state with expanded children. The check `batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied` is killed at its 60s budget before any assertion is evaluated, so the array's statusSummary, its 24 distinct children and ECS tasks, their S3 shard writes, the wave draining forced by maxvCpus, and the jobRole prefix-scope denial on the probe job are all left ungraded. Failing check id: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.

AWS: Smithy (com.amazonaws.batch) models arrayProperties on a submitted job and ArrayPropertiesDetail on the described job with statusSummary (ArrayJobStatusSummary: a map of job status → count, 'returned for parent array jobs'), statusSummaryLastUpdatedAt, size and index ('returned for array job children'); JobStatus is SUBMITTED | PENDING | RUNNABLE | STARTING | RUNNING | SUCCEEDED | FAILED. AWS expands a SubmitJob with arrayProperties.size=N into N children, each with its own arrayProperties.index 0..N-1, its own ECS task (container.taskArn), exactly one entry in attempts, and its own startedAt/stoppedAt; the parent's statusSummary accumulates to SUCCEEDED=N. With N children at 0.25 vCPU against maxvCpus=4, concurrency is capped at 16, so at least one child's startedAt follows another child's stoppedAt. The container's AWS_BATCH_JOB_ARRAY_INDEX names the shard it reads and writes. For the probe arm, recorded behavior only: a PUT under the jobRole's permitted prefix succeeds (HTTP 200) while a PUT outside it is refused with HTTP 403 and S3 error code AccessDenied in the response <Code> element, leaving nothing under the refused prefix.

Emulator: the check is killed at its 60s budget — 'the check timed out: its process outlived its 60s budget and was killed' — with no assertion evaluated. Within the budget the emulator never advances the array job to a state the check can read (a parent with a complete statusSummary and 24 settled children), so none of the downstream facts (24 distinct taskArns, one attempt per child, startedAt/stoppedAt per child, out/shard-<i> objects, out/probe-report, the 403/AccessDenied refusal) is ever produced.

Why: a client that fans work out with an array job depends on the array parent settling and on each child reporting its own index, task, attempt and timestamps, and on job-role credentials being scoped so an out-of-prefix PUT is refused. Against this emulator such a client polls an array job that never settles: batch fan-out pipelines (per-index sharded processing, wave-draining under a vCPU cap, per-child result collection) hang instead of completing, and the jobRole's prefix scope — the control that makes a shared bucket safe — is never exercised, so over-permissive credentials cannot be detected.

Fix: the Batch array-job expansion and scheduler in the batch service crate — the SubmitJob handler's arrayProperties expansion into children, the state that advances each child through the JobStatus enum against maxvCpus accounting and records taskArn/attempts/startedAt/stoppedAt, the DescribeJobs/ListJobs read paths that must expose the parent's arrayProperties.statusSummary and enumerate children by arrayJobId across every status, and the container credential/jobRole scoping that the child's S3 calls are authorized against.

Similar open issues exist for this family (for example 20261225T105916Z-batch-s3-the-24-wide-batch-array-job-7022a0.md, 20261225T100900Z-batch-s3-a-24-wide-batch-array-job-813059.md and 20261217T035410Z-batch-s3-batch-a-24-shard-array-job-never-finishes.md); none of them carries this check's replay key, so this failure is filed on its own and those issues are named here for context.

Traces: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.

## Evidence
Expected (AWS): DescribeJobs on the parent reports arrayProperties.statusSummary with SUCCEEDED=24 and FAILED=0; ListJobs(arrayJobId=<parent>) across every JobStatus enumerates exactly 24 children with indexes 0..23, 24 distinct container.taskArn values, container.exitCode 0 and exactly one attempt each, and startedAt/stoppedAt on every child with at least one child's startedAt >= another's stoppedAt (the maxvCpus=4 wave cap); S3 holds exactly in/shard-0..23, out/shard-0..23 (each the SHA-256 of its own input shard plus 'IDX=<i> HOST=<host>') and out/probe-report; the probe job exits 0 having had its out-of-scope PUT refused with HTTP 403 and <Code>AccessDenied</Code> while its in-scope PUT returned 200, and nothing exists under the refused prefix.

Actual (emulator): no assertion is ever reached — the suite reports for check batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied: 'the check timed out: its process outlived its 60s budget and was killed'. No parent statusSummary, no expanded children, no per-shard objects and no 403/AccessDenied refusal were produced inside the budget.

## Steps to Reproduce
1. Create an S3 bucket and PUT 24 input objects in/shard-0 .. in/shard-23.
2. Create an IAM job role scoped to s3:GetObject on arn:aws:s3:::<bucket>/in/* and s3:PutObject on arn:aws:s3:::<bucket>/out/*, plus an ECS task execution role and a CloudWatch log group.
3. CreateComputeEnvironment (MANAGED, ENABLED, FARGATE, maxvCpus=4) and CreateJobQueue (ENABLED) on it; poll both to status=VALID.
4. RegisterJobDefinition with resourceRequirements VCPU=0.25, MEMORY=1024, the job role and execution role, and a command whose container reads in/shard-$AWS_BATCH_JOB_ARRAY_INDEX and writes out/shard-$AWS_BATCH_JOB_ARRAY_INDEX; register a second definition whose container PUTs outside the job role's prefix and then reports the status/code it got.
5. SubmitJob with arrayProperties={'size': 24} and SubmitJob the probe definition on the same queue.
6. Poll DescribeJobs on the parent for a terminal status / complete arrayProperties.statusSummary, then ListJobs(arrayJobId=<parent>) across every jobStatus and DescribeJobs the children; read the out/ objects and out/probe-report from S3.
Observed: the array job never settles into a readable state — the check process is killed at its 60s budget before the parent's statusSummary or any child detail can be read.
