Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.s3#AmazonS3
Issue-Commit: db54bb5d10200bec2fa98ae560bdaffc8387ba7d

# batch__s3: a 24-shard Batch array job never reaches a terminal status, so the per-shard S3 writes and the jobRole out-of-scope PutObject denial are never graded

> _Note: this issue was identified against the code base at commit `db54bb5d10200bec2fa98ae560bdaffc8387ba7d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Cause 1 of 1: an array job submitted with arrayProperties.size = 24 never expands and settles — the check polls DescribeJobs for a terminal parent status and its process outlived the suite budget and was killed, so none of the S3 behaviour the check grades after the array finishes is ever observed. Failing check: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.

AWS:      Smithy (batch 2016-08-10) models SubmitJob with arrayProperties (ArrayProperties.size) and DescribeJobs returning JobDetail.status over the SUBMITTED/PENDING/RUNNABLE/STARTING/RUNNING/SUCCEEDED/FAILED progression, plus arrayProperties.statusSummary per child, container.taskArn, container.exitCode, attempts, startedAt and stoppedAt; ListJobs enumerates the children of an array parent. The model expresses the state set, not a timing contract, so for the settling itself this is recorded behavior only: the recording shows the parent reaching SUCCEEDED with statusSummary SUCCEEDED=24 / FAILED=0, exactly 24 children with indexes 0..23, 24 distinct container.taskArn values, exitCode 0 and one attempt each, startedAt/stoppedAt on every child with at least one child starting only after another stopped (maxvCpus caps concurrency), each child writing exactly out/shard-<index> carrying the SHA-256 of in/shard-<index> and its own IDX/HOST line, and the probe job observing S3 refuse a PutObject outside the jobRole's out/ prefix with HTTP 403 and <Code>AccessDenied</Code> while its in-scope PUT succeeds, leaving nothing under other/.
Emulator: the array never settles. The check was killed with `the check timed out: its process outlived its 60s budget and was killed` while still polling for a terminal parent status, so no statusSummary, no per-child ECS task, no wave draining under maxvCpus, no per-shard S3 object and no AccessDenied/403 refusal of the out-of-scope PUT is ever read.
Why:      a client that submits an array job and waits on it — `aws batch describe-jobs`, a CI step, a Step Functions batch:submitJob.sync task — is told neither success nor failure and blocks forever; the per-child fan-out (one ECS task and one S3 object per index) and the jobRole prefix scoping that the job exists to enforce are unobservable.
Fix:      the Batch job/array state machine and its dispatcher (SubmitJob's array expansion and the reconciliation that advances child and parent status, the ECS task each child runs, and the statusSummary DescribeJobs reports) must drive an array job to a terminal status instead of leaving it in progress. Several open issues describe this same non-settling for this section — the most recent is 20261228T140323Z-batch-s3-a-24-wide-batch-array-job-d37033.md — and the replay report does not mark this check as owned, so its replay key is carried here.
Traces:   batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.

## Evidence
Check batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied [mismatch]:
  Error: the check timed out: its process outlived its 60s budget and was killed
  (the body calls _await_job(bat, array_id, terminal, interval_s=2, description=f"array job {array_id} terminal") and only then reads arrayProperties.statusSummary, ListJobs children, container.taskArn/exitCode/attempts, startedAt/stoppedAt, the out/shard-<i> objects and the probe report)

Expected: DescribeJobs reports the array parent in a terminal status with arrayProperties.statusSummary SUCCEEDED=24, FAILED=0; ListJobs across every status enumerates exactly 24 children with indexes 0..23, 24 distinct container.taskArn values, container.exitCode 0 and exactly one attempt each; at least one child's startedAt is at or after the first child's stoppedAt; S3 holds exactly in/shard-0..23, out/shard-0..23 and out/probe-report, and the probe report carries DENIED_CODE=AccessDenied, DENIED_STATUS=403 and REPORT=ok with nothing under other/.
Actual:   no terminal status is ever reported; the check process is killed while polling, leaving every assertion above unverified.

## Steps to Reproduce
1. Create a managed compute environment with a maxvCpus that admits fewer than 24 concurrent 1-vCPU containers, a job queue on it, and a job definition whose jobRole may PutObject only under the bucket's out/ prefix.
2. Seed in/shard-0..in/shard-23 in the bucket.
3. SubmitJob with arrayProperties={"size": 24} against that queue, and a second (probe) job that attempts a PutObject under other/ and one under out/.
4. Poll DescribeJobs(jobs=[<array job id>]) for a terminal status. On the real service the parent reaches SUCCEEDED with statusSummary SUCCEEDED=24; the emulator never reports a terminal status and the caller polls until it is killed.
5. After the parent settles, ListJobs(arrayJobId=<id>) across every status must enumerate 24 children with distinct container.taskArn values, and each out/shard-<i> must carry the SHA-256 of in/shard-<i> plus an IDX=<i> line; the probe report must show DENIED_CODE=AccessDenied and DENIED_STATUS=403 with nothing under other/.
