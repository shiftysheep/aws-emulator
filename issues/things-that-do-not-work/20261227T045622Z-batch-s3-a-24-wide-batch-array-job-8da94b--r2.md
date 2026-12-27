Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.s3#AmazonS3
Issue-Commit: 32ade1c6113f179dc47051cf783c38fe087c2e92

# batch__s3: a 24-wide Batch array job never reaches a terminal status, so the per-shard S3 writes, the maxvCpus wave draining and the jobRole out-of-scope PUT denial are never graded

> _Note: this issue was identified against the code base at commit `32ade1c6113f179dc47051cf783c38fe087c2e92`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Cause 1 of 1: an array job submitted with arrayProperties.size never settles, so the whole array-job scenario reaches no verdict.

AWS: Smithy (service-com-amazonaws-batch-awsbatchv20160810): SubmitJob takes `arrayProperties` (ArrayProperties) and answers 200 with jobId; AWS then expands the parent into `size` child jobs. DescribeJobs returns a JobDetailList whose parent entry carries `status` (SUBMITTED -> PENDING -> RUNNABLE -> STARTING -> RUNNING -> SUCCEEDED|FAILED) and `arrayProperties.statusSummary`, a per-status count of the children; once every child has run the parent reads SUCCEEDED with statusSummary {"SUCCEEDED": <size>, "FAILED": 0}. Each child, enumerated by ListJobs across every status, reports `arrayProperties.index` (exactly 0..size-1, no gap, no duplicate), a DISTINCT `container.taskArn` (one backing ECS task per child), `container.exitCode`, exactly one entry in `attempts`, and `startedAt`/`stoppedAt`. Because maxvCpus caps concurrency, at least one child's startedAt is at or after the earliest child's stoppedAt — the queue drains in waves rather than all at once.

Emulator: the replayed check is killed at its budget — "the check timed out: its process outlived its 60s budget and was killed". The check's poll loop waits for the parent to read status SUCCEEDED or FAILED, or for statusSummary to report FAILED > 0; neither ever becomes true, so the parent array job never reaches a terminal status and the process is killed before the first assertion. As a consequence nothing after submission is observed: the 24 children are never enumerated, no distinct per-child taskArn/exitCode/attempt/startedAt/stoppedAt is produced, the wave draining under maxvCpus is never demonstrated, the 24 per-shard SHA-256 objects under out/shard-* are never written, and the jobRole-scoped AccessDenied on a PUT outside the role's allowed prefix (with the in-scope PUT succeeding) is never exercised.

Why: a client that submits a Batch array job and then waits on DescribeJobs for a terminal status — which is the only documented way to learn an array job finished — waits forever. Every workload built on Batch array jobs (fan-out shard processing, CI matrices, Step Functions batch:submitJob.sync) hangs instead of completing, and the jobRole permission boundary that is supposed to confine a child's S3 writes is never enforced because no child ever runs.

Fix: the Batch SubmitJob handler's array-job expansion and the job state machine that advances a parent and its children through RUNNABLE/STARTING/RUNNING to SUCCEEDED, including the ECS task placement that mints one distinct taskArn per child and the maxvCpus capacity gate that serialises placement into waves and stamps startedAt/stoppedAt.

Note: several similar open issues exist for this area (for example 20261226T220720Z-batch-s3-a-24-wide-batch-array-job-df6bef.md, 20261226T161236Z-batch-s3-a-24-wide-batch-array-job-1599ed.md and 20261226T092008Z-batch-s3-a-24-wide-batch-array-job-d48e21.md), but the replay report does not mark this check as OWNED by any of them, so it is filed here with its replay key.

Traces: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.

## Evidence
Failing check: [mismatch] batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
Error reported by the replay: "the check timed out: its process outlived its 60s budget and was killed"

Expected (AWS): after SubmitJob with arrayProperties={"size": 24}, DescribeJobs on the parent eventually reports status "SUCCEEDED" with arrayProperties.statusSummary {"SUCCEEDED": 24, "FAILED": 0}; ListJobs across every status enumerates exactly 24 children with indexes 0..23, 24 distinct container.taskArn values, container.exitCode == 0 and exactly one attempt each, and every child carrying startedAt and stoppedAt such that at least one child's startedAt >= the earliest stoppedAt (maxvCpus wave draining). S3 then holds exactly out/shard-0 .. out/shard-23 and nothing else, and a job under the same jobRole is refused AccessDenied on a PUT to a key outside the role's allowed prefix while its in-scope PUT succeeds.

Actual (emulator): the parent array job never reports a terminal status and statusSummary never reports any FAILED child, so the terminal-state poll never returns and the check's process is killed at the 60s budget. No child job, no backing ECS task, no out/shard-* object and no jobRole denial is ever observed.

## Steps to Reproduce
1. Create an S3 bucket and write 24 shard objects under in/shard-0 .. in/shard-23.
2. Create an IAM jobRole allowing only s3:GetObject on arn:aws:s3:::<bucket>/in/* and s3:PutObject on arn:aws:s3:::<bucket>/out/*, plus an execution role and a CloudWatch log group.
3. Create a Fargate compute environment with a small maxvCpus and a job queue bound to it.
4. RegisterJobDefinition with a container that reads its own shard index and writes the SHA-256 to out/shard-<index>.
5. SubmitJob with arrayProperties={"size": 24} against that queue/definition.
6. Poll DescribeJobs on the returned jobId for status in {SUCCEEDED, FAILED} or arrayProperties.statusSummary.FAILED > 0.
7. Observe the parent never leaves its non-terminal status, so the poll never completes; the replay kills the check at its 60s budget and none of the per-child or S3 assertions are reached.
