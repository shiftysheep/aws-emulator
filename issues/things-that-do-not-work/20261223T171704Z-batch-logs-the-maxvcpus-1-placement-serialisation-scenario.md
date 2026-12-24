Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__logs.batch-maxvcpus-cap-holds-second-job-runnable-then-runs-it batch__logs.batch-sequential-array-children-run-one-at-a-time-in-index-order
Issue-Finder-Service: com.amazonaws.batch#AWSBatchV20160810
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: 396c96947aa3576486f255fcb90199ecd105118a

# batch__logs: the maxvCpus=1 placement-serialisation scenario reaches no verdict — the RUNNING window, the RUNNABLE hold, the ListJobs backlog and the per-job awslogs streams are never graded

> _Note: this issue was identified against the code base at commit `396c96947aa3576486f255fcb90199ecd105118a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Cause 1 of 1: with a Fargate compute environment capped at maxvCpus=1 and a 1-vCPU job definition, the emulator does not produce the observable sequence AWS Batch produces — first job RUNNING and holding the environment, second job parked in RUNNABLE, then placed and SUCCEEDED once the first releases the vCPU, each writing its own awslogs stream. The whole scenario reaches no verdict: the check's process is killed at its 60s budget.

AWS: Smithy (com-amazonaws-batch-awsbatchv20160810) — SubmitJob POST /v1/submitjob, DescribeJobs POST /v1/describejobs, errors ClientException (400) / ServerException (500); neither models scheduling, so the placement contract here is recorded behavior only. Recorded behavior: a MANAGED/FARGATE compute environment with maxvCpus=1 can hold exactly one 1-vCPU job. The first submitted job transitions SUBMITTED -> PENDING -> RUNNABLE -> STARTING -> RUNNING and stays RUNNING for the duration of its container's work. While it holds the single vCPU, a second job submitted to the same queue is only ever seen in SUBMITTED, PENDING or RUNNABLE — never STARTING/RUNNING, and never FAILED — and it must actually reach RUNNABLE rather than stalling in SUBMITTED/PENDING, because "cannot be placed for want of capacity" is what RUNNABLE means. ListJobs(jobQueue, jobStatus="RUNNABLE") must include that held job's jobId. When the first job's container exits 0 the first job reaches SUCCEEDED with container.exitCode 0 and DescribeJobs reports container.logStreamName under the job definition's awslogs-stream-prefix (prefix is request-derived; the "batch/" prefix in the recording comes from the definition the check registers). The held job is then placed on its own and reaches SUCCEEDED, reporting a DIFFERENT logStreamName, whose stream holds exactly the two lines its command echoed and nothing from the other job; its first event timestamp is not earlier than the first container's last event timestamp, because one vCPU cannot have run both at once.

Emulator: no part of that sequence was graded. Replay reports the check killed after outliving its 60s budget, so there is no observation of a first job reaching RUNNING, no timeline of the second job's statuses, no ListJobs RUNNABLE listing, no terminal statuses, no per-job log streams and no event ordering. Hypothesis: the first job never reaches RUNNING (or never leaves SUBMITTED/RUNNABLE), so the check's await loop consumes the whole budget before any assertion runs.

Why: a client cannot rely on Batch's central scheduling guarantee. Two jobs that AWS serialises under a vCPU cap either both appear to run at once (over-committing a capped environment, so a caller's concurrency reasoning and its downstream rate assumptions are wrong), or neither ever runs and a caller that waits on DescribeJobs for a terminal status waits forever. The paired log guarantee is equally lost: a caller cannot tell which container wrote which stream, nor that a held job really ran after — not alongside — the job that was holding capacity.

Fix: the job scheduler/state machine behind SubmitJob and DescribeJobs — the vCPU accounting that gates placement on the compute environment's maxvCpus, the SUBMITTED/PENDING/RUNNABLE/STARTING/RUNNING/SUCCEEDED transitions and their startedAt/stoppedAt stamping, the ListJobs jobStatus=RUNNABLE projection, and the per-attempt awslogs stream creation and event emission that must give each job its own stream.

Traces: behavioral check batch__logs.batch-maxvcpus-cap-holds-second-job-runnable-then-runs-it (verdict mismatch, process killed at the 60s budget). Open issues that look similar but do not carry this check's replay key: 20261203T014434Z-batch-logs-the-maxvcpus-capacity-cap-scenario-reaches.md, 20261221T203115Z-batch-logs-the-maxvcpus-capacity-cap-scenario-still.md, 20261223T031010Z-batch-logs-the-maxvcpus-capacity-cap-never-serialises.md and 20261223T155548Z-batch-logs-a-maxvcpus-1-compute-environment-never.md.

## Evidence
Expected (AWS): first job -> RUNNING and stays RUNNING for the whole observation window; second job observed only in {SUBMITTED, PENDING, RUNNABLE} during that window and seen at least once in RUNNABLE; ListJobs(jobQueue, jobStatus="RUNNABLE") contains the second jobId; first job -> SUCCEEDED with container.exitCode == 0 and a logStreamName under the definition's awslogs-stream-prefix; second job -> SUCCEEDED with a DIFFERENT logStreamName whose events are exactly ["BEGIN=SECOND", "DONE=SECOND"]; timestamp(BEGIN=SECOND) >= timestamp(DONE=FIRST).

Actual (emulator): no verdict. Replay reports `[mismatch] batch__logs.batch-maxvcpus-cap-holds-second-job-runnable-then-runs-it` / `Error: the check timed out: its process outlived its 60s budget and was killed`. None of the statuses, the ListJobs RUNNABLE membership, the exit codes, the stream names, the stream contents or the event ordering were observed, because the body never got past waiting for the first job to reach RUNNING.

## Steps to Reproduce
1. CreateLogGroup; create an ecs-tasks.amazonaws.com execution role allowing ECR pull plus logs:CreateLogStream/PutLogEvents.
2. Stand up a MANAGED/FARGATE compute environment with computeResources.maxvCpus=1 and a job queue over it; poll both to VALID.
3. RegisterJobDefinition (type=container, FARGATE) with command ["sh","-c","echo BEGIN=$MARKER; sleep $HOLD; echo DONE=$MARKER"], resourceRequirements VCPU=1 / MEMORY=2048, and logConfiguration awslogs with an awslogs-stream-prefix.
4. SubmitJob #1 with containerOverrides.environment MARKER=FIRST, HOLD=<hold seconds>; poll DescribeJobs until it reaches RUNNING.
5. SubmitJob #2 with containerOverrides.environment MARKER=SECOND, HOLD=1.
6. While job #1 is RUNNING, poll DescribeJobs for both jobs: job #2 must only ever read SUBMITTED/PENDING/RUNNABLE and must read RUNNABLE at least once; ListJobs(jobQueue, jobStatus="RUNNABLE") must list job #2's jobId.
7. Wait for job #1 terminal: SUCCEEDED, container.exitCode 0, container.logStreamName set under the stream prefix; read its log events and find "DONE=FIRST".
8. Wait for job #2 terminal: SUCCEEDED with a different logStreamName holding exactly ["BEGIN=SECOND", "DONE=SECOND"]; assert its BEGIN=SECOND event timestamp >= job #1's DONE=FIRST event timestamp.
