Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.s3#AmazonS3
Issue-Commit: ffc006cb70d9890ca2b728b4fd1e43b307699abb

# batch__s3: the 24-wide Batch array job never settles — the check's process is killed at its budget, so the per-shard S3 writes, the maxvCpus wave draining and the jobRole out-of-scope PUT denial are never graded

> _Note: this issue was identified against the code base at commit `ffc006cb70d9890ca2b728b4fd1e43b307699abb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
One root cause, grounded in one failing check that the replay reported neither ALREADY FILED nor OWNED by an open issue.

Why this is not already covered: a long chain of open issues describes the same scenario (most recently 20261225T153106Z-batch-s3-the-24-wide-array-job-reaches.md, 20261225T141457Z-batch-s3-a-24-wide-batch-array-job-8da94b.md and 20261225T141415Z-batch-s3-a-24-wide-batch-array-job-343d2d.md), but each carries its own replay key and the replay reports this check unowned, so a fixer closing any of them would never re-run it. The failure signature here also differs from those: the check's PROCESS was killed at the budget rather than a poll raising its own bounded timeout, which means the run did not even reach the check's own "run budget ended first; not graded" path. This is a convergence failure — no response at all — not a refusal, so it is reported as the live defect it is.

Cause 1 of 1: the Fargate compute environment / job queue / 24-child array job chain never reaches a terminal state inside the per-check budget, so no assertion about the array's execution or its S3 effects is ever evaluated.
AWS: recorded behavior only for the end-to-end timing; the shapes are modeled in services/service-com-amazonaws-batch-awsbatchv20160810/smithy-model/. The recorded sequence is: CreateComputeEnvironment(type MANAGED, computeResources.type FARGATE, maxvCpus 4) reaches status VALID; CreateJobQueue over it reaches status VALID; SubmitJob with arrayProperties.size 24 expands into 24 children; DescribeJobs on the parent reports arrayProperties.statusSummary with SUCCEEDED 24 and FAILED 0; ListJobs across every status enumerates exactly 24 children whose arrayProperties.index values are 0..23 with no gap or duplicate; each child reports a DISTINCT container.taskArn, container.exitCode 0 and exactly one entry in attempts, and each reports both startedAt and stoppedAt; because 24 children at 0.25 vCPU against maxvCpus 4 caps concurrency, at least one child's startedAt is at or after the earliest child's stoppedAt. The containers' S3 effects are: exactly the 24 keys out/shard-0..out/shard-23 exist under out/shard-, each holding two lines — the SHA-256 of the matching in/shard-<i> and a line beginning "IDX=<i> " — with at least two distinct container hostnames across the 24; and a job under a jobRole scoped to out/ gets its PUT to other/ refused with HTTP 403 and Code exactly "AccessDenied" (as parsed out of S3's own <Code> element) while its in-scope PUT to out/probe-report succeeds, leaving nothing under other/.
Emulator: the check ends with "the check timed out: its process outlived its 60s budget and was killed" and NOT ONE of those assertions is evaluated. The budget is spent in the check's bounded waits — compute environment VALID (cap 600 s), job queue VALID (cap 300 s), then the parent array job's terminal/statusSummary poll (cap 1500 s, interval 2 s). Hypothesis: the compute environment, the queue or the array parent is not already settled on the first probe and the chain never converges, so the run is killed before the array even expands.
Why: the entire managed-Fargate array-job surface is unusable and ungradeable. A client submitting an array job cannot observe its children at all — no per-child ECS task, no exit code, no attempt record, no start/stop window and therefore no capacity-gated wave draining — and none of the S3 effects the children are supposed to produce, nor the jobRole prefix-scope denial that distinguishes a scope refusal from a credentials refusal, is reachable.
Fix: the Batch crate's compute-environment, job-queue and array-job state machines — CreateComputeEnvironment/CreateJobQueue must settle VALID promptly, SubmitJob with arrayProperties must expand into N distinct children that each run once on their own backing task, and the parent's arrayProperties.statusSummary must reach a terminal distribution.

Traces: the check id in trace_ids.

## Evidence
Behavioral suite replayed against the emulator built from this checkout: 3442/3774 checks passed (91.2%). batch__s3 scored 2/3 with this one failure, which the replay marked neither ALREADY FILED nor OWNED.

  [mismatch] batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
  Error: the check timed out: its process outlived its 60s budget and was killed
with no assertion evaluated — notably the run did not reach the check's own bounded-wait escape (_budget_spent -> TimeoutError "the run budget ended first; not graded"), so the process hung rather than a poll expiring.

Blocking waits read from the check source:
  _await_ce(name, {VALID, INVALID}, timeout_s=_budget_s(ctx, 600), interval_s=1) then assert ce["status"] == "VALID"
  _await_jq(name, {VALID, INVALID}, timeout_s=_budget_s(ctx, 300), interval_s=1) then assert jq["status"] == "VALID"
  _poll_until(DescribeJobs(parent) terminal or arrayProperties.statusSummary FAILED>0, timeout_s=_budget_s(ctx, 1500), interval_s=2)

Expected (AWS), none of which was reached: arrayProperties.statusSummary SUCCEEDED == 24 and FAILED == 0; ListJobs enumerates 24 children with indexes exactly 0..23; 24 DISTINCT container.taskArn values; every child container.exitCode == 0 with exactly one attempt; every child reporting startedAt and stoppedAt with at least one startedAt >= the earliest stoppedAt; exactly the keys out/shard-0..out/shard-23 under out/shard-, each two lines (the SHA-256 of in/shard-<i>, then "IDX=<i> HOST=...") with >= 2 distinct hostnames; the probe job exiting 0 with its report recording DENIED_CODE=AccessDenied and DENIED_STATUS=403 and REPORT=ok, and ListObjectsV2(Prefix="other/") KeyCount 0.
Actual (emulator): no job status, no child enumeration and no S3 objects are observed — the process is killed at the cap. Compute environment, queue, job, bucket and task identifiers are per-run values.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1, re-running batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.
2. CreateComputeEnvironment(type=MANAGED, state=ENABLED, computeResources={type: FARGATE, maxvCpus: 4, subnets: [...], securityGroupIds: [...]}) and call DescribeComputeEnvironments ONCE — status must already be VALID.
3. CreateJobQueue(state=ENABLED, priority=10, computeEnvironmentOrder=[{order: 1, computeEnvironment: <that CE>}]) and call DescribeJobQueues ONCE — status must already be VALID.
4. RegisterJobDefinition for a Fargate container at 0.25 vCPU under a jobRole scoped to the bucket's out/ prefix, then SubmitJob with arrayProperties={size: 24}.
5. Poll DescribeJobs on the parent: arrayProperties.statusSummary must reach SUCCEEDED 24 / FAILED 0 promptly. Then ListJobs across every status must enumerate exactly 24 children with arrayProperties.index 0..23, each with a distinct container.taskArn, container.exitCode 0, one attempt, and both startedAt and stoppedAt — with at least one child's startedAt at or after the earliest stoppedAt, since maxvCpus 4 caps concurrency at 16.
6. In S3, exactly out/shard-0..out/shard-23 must exist under out/shard-, each holding the SHA-256 of in/shard-<i> on line 1 and a line beginning "IDX=<i> " on line 2, across at least two distinct container hostnames.
7. Submit the probe job under the same jobRole: its PUT to other/<key> must be refused HTTP 403 with Code exactly "AccessDenied" while its PUT to out/probe-report succeeds, and ListObjectsV2(Prefix="other/") must report KeyCount 0.
Against the emulator the run is killed at the 60 s per-check cap before step 5 resolves.
