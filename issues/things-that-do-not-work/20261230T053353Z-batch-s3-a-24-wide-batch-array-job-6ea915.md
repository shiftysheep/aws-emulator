Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.s3#AmazonS3
Issue-Commit: 61de967c7b88c2d30e51073e9b393f2be8fdeecf

# batch__s3: a 24-wide Batch array job never settles inside the check budget, so the per-child ECS tasks, the maxvCpus wave draining, the per-shard S3 writes and the jobRole out-of-scope PutObject denial are never graded

> _Note: this issue was identified against the code base at commit `61de967c7b88c2d30e51073e9b393f2be8fdeecf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Cause 1 of 1: a Batch array job submitted with arrayProperties.size=24 against a Fargate compute environment never reaches a terminal status, and the whole scenario is killed at the harness budget before any assertion past the terminal-status poll can run.

AWS: recorded behavior only (the check's own contract). On AWS, SubmitJob with arrayProperties={"size": 24} expands the parent into 24 children; the parent settles with arrayProperties.statusSummary.SUCCEEDED == 24 and FAILED == 0, ListJobs across every status enumerates exactly 24 children with arrayProperties.index == 0..23 (no gap, no duplicate), each child carries a DISTINCT container.taskArn, container.exitCode == 0 and exactly one entry in attempts, and each child reports startedAt and stoppedAt. Because 24 children at the job definition's vCPU request run against a compute environment whose maxvCpus caps concurrency, at least one child's startedAt is at or after the first child's stoppedAt — the queue drains in waves, i.e. maxvCpus is a hard constraint and not advice. The children's container program then leaves exactly the 24 keys out/shard-0 .. out/shard-23 under the bucket and nothing else, each holding two lines: the SHA-256 hex digest of the matching in/shard-<i> object and a line beginning "IDX=<i> " naming the child's own view of its array index, with at least two distinct container hostnames across the 24 children. A second job under the same jobRole — whose policy allows only s3:GetObject on arn:aws:s3:::<bucket>/in/* and s3:PutObject on arn:aws:s3:::<bucket>/out/* — gets AccessDenied on a PutObject to a key under other/ while its in-scope PutObject under out/ succeeds.

Emulator: none of that is observable. The replay reports "the check timed out: its process outlived its 60s budget and was killed". The scenario is a flat sequence (create bucket, write 24 in/shard-<i> objects, create two IAM roles, create a log group, stand up the Fargate compute environment + queue, register two job definitions, SubmitJob the array and the probe, then poll DescribeJobs for a terminal parent) — work an emulator answers in milliseconds per call — so the budget is spent waiting on a parent array job that never leaves its non-terminal status. The poll itself is budget-aware (timeout_s=_budget_s(ctx, _JOB_TIMEOUT_S)), so the kill is the terminal-status wait never being satisfied, not a check that asked for more time than it was given.

Why: a client that submits an array job and waits for the parent to settle hangs forever against the emulator. Every downstream behavior the array job exists for — per-child ECS task identity, per-child exit codes and attempt counts, startedAt/stoppedAt timing, maxvCpus-bounded concurrency, and the jobRole-scoped S3 writes and denials the children perform — is unreachable, so no array-job workload and no Batch-driven data-plane pipeline can be exercised at all.

Fix: the Batch job lifecycle/state machine — array-job expansion into children at SubmitJob, the scheduler that admits children against the compute environment's maxvCpus, and the progression of each child and of the parent to a terminal status with its arrayProperties.statusSummary, container (taskArn, exitCode) and attempts/startedAt/stoppedAt fields populated.

Note: several open issues describe the same symptom for this check family (for example 20261229T191021Z-batch-s3-a-24-wide-batch-array-job-dd2395.md, 20261229T174915Z-batch-s3-a-24-wide-batch-array-job-943232.md, 20261229T140956Z-batch-s3-a-24-wide-batch-array-job-c5d0b9.md). None of them carries this check's replay key, so the replay reported it as net-new and it is filed here; a fixer should reconcile with those.

Traces: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.

## Evidence
Failing check: [mismatch] batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied

Expected (AWS / the check's contract): the parent array job reaches a terminal status with statusSummary {"SUCCEEDED": 24, "FAILED": 0}; 24 children with indexes 0..23, 24 distinct container.taskArn values, exitCode 0 and one attempt each; at least one child with startedAt >= the first child's stoppedAt; exactly out/shard-0..out/shard-23 written, each containing the SHA-256 of in/shard-<i> plus an "IDX=<i> " line; and AccessDenied for the same jobRole's PutObject to a key outside out/.

Actual (emulator): no verdict at all — the replay detail is, verbatim:
  "Error: the check timed out: its process outlived its 60s budget and was killed"
No statusSummary, no children, no out/ objects and no AccessDenied were ever observed, because the DescribeJobs poll for a terminal parent status never completed.

## Steps to Reproduce
1. Create an S3 bucket and write 24 objects in/shard-0 .. in/shard-23.
2. Create a jobRole allowing only s3:GetObject on arn:aws:s3:::<bucket>/in/* and s3:PutObject on arn:aws:s3:::<bucket>/out/*, plus an execution role and a CloudWatch log group.
3. Create a Fargate compute environment with a maxvCpus that admits fewer than 24 concurrent children, and a job queue on it.
4. RegisterJobDefinition for the shard program and SubmitJob with arrayProperties={"size": 24}.
5. Poll DescribeJobs on the parent for a terminal status.
   Expected: the parent settles with arrayProperties.statusSummary.SUCCEEDED == 24; ListJobs enumerates 24 children with distinct taskArns, exitCode 0 and one attempt each; the 24 out/shard-<i> objects exist with the matching digests.
   Actual: the parent never reaches a terminal status; the scenario is killed at its budget with nothing graded.
6. Submit a second job under the same jobRole that PUTs to a key under other/.
   Expected: AccessDenied, while its PUT under out/ succeeds. Actual: never reached.
