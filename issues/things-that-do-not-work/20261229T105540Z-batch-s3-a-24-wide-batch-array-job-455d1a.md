Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.s3#AmazonS3
Issue-Commit: f0fe388b9a30822c50e415b52efffa9cadb2610a

# batch__s3: a 24-wide Batch array job never settles, so the per-child ECS tasks, the maxvCpus wave draining, the per-shard S3 writes and the jobRole out-of-scope PutObject denial are never graded

> _Note: this issue was identified against the code base at commit `f0fe388b9a30822c50e415b52efffa9cadb2610a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Cause 1 of 1: a 24-wide AWS Batch array job submitted to a MANAGED/FARGATE job queue never reaches a terminal status and its children never settle, so the replayed check's process is killed at its budget before a single one of the graded observations can be made. Failing check id: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.

AWS: Smithy (services/service-com-amazonaws-batch-awsbatchv20160810/smithy-model/com-amazonaws-batch-awsbatchv20160810.json): SubmitJob (POST /v1/submitjob) takes jobName, jobQueue, jobDefinition (all required) plus the optional arrayProperties, and answers jobArn/jobName/jobId; DescribeJobs (POST /v1/describejobs) answers JobDetailList, whose JobDetail carries status, statusReason, startedAt, stoppedAt, attempts, container (with taskArn and exitCode) and arrayProperties (with index and statusSummary); ListJobs (POST /v1/listjobs, paginated on nextToken/jobSummaryList) enumerates an array job's children via arrayJobId per jobStatus. The modelled behaviour a client depends on, and which this scenario exercises, is that SubmitJob with arrayProperties.size=N expands the parent into N children; the parent's arrayProperties.statusSummary accumulates to SUCCEEDED=N / FAILED=0 and the parent reaches a terminal status; ListJobs across every status enumerates exactly N children with arrayProperties.index 0..N-1 (no gap, no duplicate); each child carries its OWN container.taskArn (N distinct ECS tasks, not one execution reported N times), exitCode 0, exactly one entry in attempts, and both startedAt and stoppedAt, with the start/stop timestamps showing the queue drained in waves bounded by the compute environment's maxvCpus rather than all at once. Recorded behavior only for the end-to-end timing of the Fargate provisioning chain, and for the data-plane half: each child writes exactly one object under out/shard-<index> whose first line is the SHA-256 of its own in/shard-<index> and whose second line is 'IDX=<index> HOST=<container hostname>' (with at least two distinct hostnames across the 24 children), the bucket ends holding exactly the 24 in/ shards, the 24 out/ shards and out/probe-report and nothing else, and a sibling job running under the same jobRole (scoped to s3:PutObject on arn:aws:s3:::<bucket>/out/* only) is refused on a PutObject to other/ with error code AccessDenied, parsed by the container out of S3's own <Code> element, while its in-scope PutObject to out/probe-report succeeds.

Emulator: nothing in that chain settles. The replay reports 'Error: the check timed out: its process outlived its 60s budget and was killed'. The poll `_poll_until(lambda: _describe_job(bat, array_id), lambda j: j.get('status') in ('SUCCEEDED','FAILED') or ((j.get('arrayProperties') or {}).get('statusSummary') or {}).get('FAILED', 0))` never satisfies its predicate: the parent array job is reported with neither a terminal status nor any non-zero FAILED count in arrayProperties.statusSummary, so execution never leaves that wait and every assertion after it is unevaluated — the statusSummary SUCCEEDED=24/FAILED=0 check, the 24-child enumeration, the index set, the distinct taskArns, the per-child exitCode and single attempt, the startedAt/stoppedAt wave evidence, the 24 out/shard-<i> objects and their SHA-256 bodies, the distinct container hostnames, the exact bucket key set, and the probe job's AccessDenied report. The check's own waits are generous and bounded (600 s for the compute environment to become VALID, 300 s for the job queue), so the budget is spent inside a stage of the emulator that never advances, not on a fixed sleep.

Why: a client that fans work out as a Batch array job and waits on the parent's terminal status or on arrayProperties.statusSummary waits forever against the emulator — the normal completion signal for array fan-out never arrives. The two things this scenario exists to prove are therefore completely unvalidated: that N children are N real, separately-identified executions (distinct container.taskArn, distinct hostnames, one attempt each, placed in waves under maxvCpus rather than all at once), and that a child's data-plane writes are authorized against the job definition's jobRole, so a PutObject outside that role's resource scope is refused with AccessDenied while the in-scope write succeeds.

Fix: the Batch array-job expansion and placement component — the state that creates child jobs for arrayProperties.size, drives each child through RUNNABLE/STARTING/RUNNING to a terminal status under the compute environment's vCPU cap while recording startedAt/stoppedAt, aggregates child statuses into the parent's arrayProperties.statusSummary and settles the parent once every child is terminal — plus the child-execution path that must give each child its own ECS task identity (container.taskArn) and run its container under the job definition's jobRoleArn so the data-plane PutObject is evaluated against that role's resource scope. The SubmitJob handler is only the entry point; the defect is in the job state machine behind DescribeJobs/ListJobs.

Not already covered by a replay key: the suite marks this check neither ALREADY FILED nor OWNED by any open issue, so no open issue carries its replay key and a fixer would not re-replay it. Open issues describing the same scenario from earlier sweeps are named here for cross-reference only and should be closed together with this one: 20261229T084656Z-batch-s3-the-24-shard-batch-array-job.md, 20261229T051043Z-batch-s3-a-24-wide-batch-array-job-997dde.md, 20261229T034744Z-batch-s3-a-24-wide-batch-array-job-e5d173.md, 20261228T183159Z-batch-s3-a-24-wide-batch-array-job-bf31c9.md and 20261228T154148Z-batch-s3-a-24-wide-batch-array-job--r3.md. This is a convergence failure (no response reached at all), not a refusal of a call a resolved issue claimed to fix.

Traces: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.

## Evidence
Suite run: 3461/3774 checks passed (91.7%); 260 mismatched, 53 errored. batch__s3 scored 2/3 with 1 failure, and that failure is marked neither ALREADY FILED nor OWNED:

  [mismatch] batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
  Error: the check timed out: its process outlived its 60s budget and was killed

Where it dies, read from the replayed check source: after CreateComputeEnvironment (MANAGED/FARGATE) is awaited to VALID (_CE_TIMEOUT_S = 600) and CreateJobQueue to VALID (_JQ_TIMEOUT_S = 300), the run submits the array job with arrayProperties={'size': 24} and then blocks in _poll_until on the parent reaching SUCCEEDED/FAILED or reporting a non-zero arrayProperties.statusSummary['FAILED']. The process is killed inside that wait.

Expected (AWS):
- DescribeJobs on the array parent eventually reports a terminal status with arrayProperties.statusSummary {'SUCCEEDED': 24, 'FAILED': 0}.
- ListJobs by arrayJobId across every jobStatus enumerates exactly 24 children; sorted arrayProperties.index == [0..23].
- The 24 children carry 24 DISTINCT container.taskArn values, none null; each child reports container.exitCode 0, exactly one entry in attempts, and both startedAt and stoppedAt.
- The bucket holds exactly out/shard-0 .. out/shard-23 under the out/shard- prefix; each body is two lines, line 1 the SHA-256 of that index's in/shard-<i>, line 2 'IDX=<i> HOST=<hostname>'; at least two distinct hostnames appear across the children; HeadObject ContentLength on out/shard-0 equals the bytes read back.
- The probe job (same jobRole, scoped to s3:PutObject on <bucket>/out/* only) ends SUCCEEDED with exitCode 0, and out/probe-report carries DENIED_CODE=AccessDenied for its PUT to other/ — the error code AWS returns for a request no policy allows — while its in-scope PUT to out/probe-report returns 200.
- The final key set is exactly the 24 in/shard-<i>, the 24 out/shard-<i> and out/probe-report.

Actual (emulator): no terminal parent status, no statusSummary progress, no children, no out/ objects and no probe report are ever observed; the process is killed at the 60s cap inside the parent-settlement wait, so not one of the assertions above executes. Bucket names, job/queue/compute-environment names, job ids, task ARNs, container hostnames and timestamps in this check are per-run values and are not part of the requirement.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1, re-running batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.
2. CreateBucket and PutObject 24 shard bodies at in/shard-0 .. in/shard-23.
3. CreateRole for the job: a jobRole allowing s3:GetObject on arn:aws:s3:::<bucket>/in/* and s3:PutObject on arn:aws:s3:::<bucket>/out/* ONLY; a separate ECS task execution role; CreateLogGroup for awslogs.
4. CreateComputeEnvironment (type MANAGED, FARGATE, ENABLED, bounded maxvCpus) and CreateJobQueue referencing it; wait for both to report status VALID.
5. RegisterJobDefinition twice with the same stdlib container program (mode 'shard' and mode 'probe'), type container, platformCapabilities FARGATE, jobRoleArn = the scoped role, executionRoleArn = the exec role, awslogs to the log group.
6. SubmitJob the shard job definition with arrayProperties={'size': 24}, and SubmitJob the probe job definition to the same queue.
7. Poll DescribeJobs on the array parent for a terminal status or a non-zero arrayProperties.statusSummary.FAILED.
Observed against the emulator: the parent never settles and the statusSummary never advances, so the run is killed at its budget and steps 8-10 never execute.
8. ListJobs by arrayJobId across every jobStatus and DescribeJobs the children: expect 24 children, indexes 0..23, 24 distinct container.taskArn, exitCode 0, one attempt each, startedAt/stoppedAt on every child showing wave-bounded placement under maxvCpus.
9. ListObjectsV2/GetObject the bucket: expect exactly out/shard-0..23, each holding the SHA-256 of its own in/shard-<i> plus 'IDX=<i> HOST=<hostname>', with at least two distinct hostnames.
10. GetObject out/probe-report: expect DENIED_CODE=AccessDenied for the PUT to other/ and a successful in-scope PUT, and the final key set to be exactly the 24 in/, the 24 out/ shards and out/probe-report.
