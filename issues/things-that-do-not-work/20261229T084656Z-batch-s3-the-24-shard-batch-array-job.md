Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
Issue-Finder-Service: com.amazonaws.batch#AWSBatchV20160810
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.s3#AmazonS3
Issue-Commit: 3bb4668bdb4e2ee11dcc59a008412bf742288be9

# batch__s3: the 24-shard Batch array job still never settles — the per-shard S3 writes and the jobRole out-of-scope PutObject denial are never graded

> _Note: this issue was identified against the code base at commit `3bb4668bdb4e2ee11dcc59a008412bf742288be9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Cause 1 of 1: a 24-wide Batch array job submitted to a Fargate queue never reaches a terminal status (and its children never settle), so the check's process is killed at its budget before any of the S3-side assertions can run. Failing check: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.

AWS: recorded behavior only for the end-to-end timing; the shape of the contract is modelled — SubmitJob with arrayProperties.size=24 expands the parent into 24 children, DescribeJobs on the parent reports arrayProperties.statusSummary with SUCCEEDED=24 and FAILED=0 once the children drain in waves under the environment's maxvCpus, ListJobs enumerates exactly 24 children with arrayProperties.index 0..23 (no gap, no duplicate), each child carries a DISTINCT container.taskArn and exitCode 0, each child writes exactly one object under out/ whose body is the SHA-256 of its own in/shard-<i>, and a sibling job under the same jobRole gets AccessDenied on a PutObject outside the role's allowed prefix while its in-scope PutObject succeeds.

Emulator: nothing settles. The replay reports `the check timed out: its process outlived its 60s budget and was killed` — the parent array job never reaches SUCCEEDED/FAILED and never reports a non-zero FAILED count in statusSummary, so the poll for a terminal array job never returns and every assertion after it (child enumeration, distinct taskArns, exit codes, the 24 per-shard objects and the jobRole prefix-scope denial) is never evaluated.

Why: a client that fans work out as an array job and waits on the parent's terminal status or statusSummary waits forever against the emulator. The per-child identity (distinct ECS tasks, distinct indexes) and the jobRole's S3 prefix scoping — the two things this scenario exists to prove — cannot be exercised at all, so an application's array-job fan-out and its IAM-scoped data-plane writes are completely unvalidated here.

Fix: the Batch array-job expansion and placement component — the state that creates child jobs for arrayProperties.size, drives each child through RUNNABLE/STARTING/RUNNING to a terminal status under the compute environment's vCPU cap, aggregates child statuses into the parent's arrayProperties.statusSummary, and settles the parent when all children are terminal. The children must each get their own ECS task (one execution reported N times is not acceptable) and must run with the job definition's jobRole so the data-plane PutObject is authorized against that role's resource scope.

Already-open issues describe this same scenario from earlier sweeps — most recently 20261229T034744Z-batch-s3-a-24-wide-batch-array-job-e5d173.md and 20261229T051043Z-batch-s3-a-24-wide-batch-array-job-997dde.md — but the replay did not mark this check as owned by any of them, so it is filed here with its replay key rather than dropped; it should be closed together with them.

Traces: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.

## Evidence
Expected (AWS): DescribeJobs on the array parent eventually returns status SUCCEEDED with arrayProperties.statusSummary {'SUCCEEDED': 24, 'FAILED': 0}; ListJobs across all statuses returns 24 children with indexes 0..23, 24 distinct container.taskArn values and exitCode 0 on each; the bucket holds exactly 24 out/ objects whose bodies are the SHA-256 of the matching in/shard-<i>; the probe job's PutObject to other/ is refused with AccessDenied while its PutObject to out/ succeeds.

Actual (emulator): no terminal status is ever reported. Replay failure:
  [mismatch] batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
  Error: the check timed out: its process outlived its 60s budget and was killed
The poll `_poll_until(lambda: _describe_job(bat, array_id), lambda j: j.get('status') in ('SUCCEEDED','FAILED') or statusSummary['FAILED'])` never satisfies its predicate, so the assertions on statusSummary, child count, indexes, taskArns and exit codes are never reached.

## Steps to Reproduce
1. CreateBucket and PutObject 24 shard bodies at in/shard-0 .. in/shard-23.
2. CreateRole 'jobrole' allowing s3:GetObject on arn:aws:s3:::<bucket>/in/* and s3:PutObject on arn:aws:s3:::<bucket>/out/* only; CreateRole 'exec' with the ECS task execution statements; CreateLogGroup.
3. CreateComputeEnvironment (MANAGED/FARGATE, bounded maxvCpus) + CreateJobQueue; wait for VALID.
4. RegisterJobDefinition twice with the shard program (modes 'shard' and 'probe'), jobRoleArn = the scoped role, executionRoleArn = the exec role, awslogs to the log group.
5. SubmitJob the shard job definition with arrayProperties={'size': 24}, and SubmitJob the probe job definition.
6. Poll DescribeJobs on the array parent for a terminal status or a non-zero arrayProperties.statusSummary.FAILED.
Observe: the parent never settles; the check's process is killed at its budget with no verdict on the children, the per-shard objects, or the out-of-scope PutObject denial.
