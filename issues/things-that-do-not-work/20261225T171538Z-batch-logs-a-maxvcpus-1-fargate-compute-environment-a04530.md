Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__logs.batch-maxvcpus-cap-holds-second-job-runnable-then-runs-it batch__logs.batch-sequential-array-children-run-one-at-a-time-in-index-order
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: fb09e1a9e812f91b85a2444efc6c88d68d64a344

# batch__logs: a maxvCpus=1 Fargate compute environment never serialises two 1-vCPU jobs — the RUNNING occupancy, the RUNNABLE hold, the ListJobs backlog and the released job's own log stream are all ungraded

> _Note: this issue was identified against the code base at commit `fb09e1a9e812f91b85a2444efc6c88d68d64a344`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Cause 1 of 1 (failing check: batch__logs.batch-maxvcpus-cap-holds-second-job-runnable-then-runs-it): with a MANAGED/FARGATE compute environment capped at computeResources.maxvCpus=1 and two 1-vCPU jobs on its queue, the emulator never produces the observable capacity-gated sequence AWS does. The whole scenario reaches no verdict at all: the check's process outlives its 60s budget and is killed before a single assertion about job status, ListJobs membership, exit code, log stream or event ordering is graded.

AWS: Smithy (services/service-com-amazonaws-batch-awsbatchv20160810) — com.amazonaws.batch#JobStatus enum = [SUBMITTED, PENDING, RUNNABLE, STARTING, RUNNING, SUCCEEDED, FAILED]; com.amazonaws.batch#ComputeResource.maxvCpus is a required integer documented as "the maximum number of vCPUs that a compute environment can support" (its note allows overshoot only for BEST_FIT On-Demand EC2, never for FARGATE); SubmitJob / DescribeJobs / ListJobs (ListJobs paginated, with a jobStatus filter over jobSummaryList). The scheduling semantics themselves are recorded behavior only: with the single vCPU held by a RUNNING job, a second 1-vCPU job of the same definition is never placed — DescribeJobs reports it only in SUBMITTED/PENDING/RUNNABLE for the whole occupancy window (never STARTING/RUNNING, never FAILED), it is seen in RUNNABLE rather than stalling in SUBMITTED/PENDING, and ListJobs(jobQueue, jobStatus="RUNNABLE") lists that jobId. When the first job reaches SUCCEEDED with container.exitCode 0 and a container.logStreamName under the job definition's awslogs-stream-prefix, the held job is then placed on its own (nothing cancels or re-submits it), reaches SUCCEEDED, reports a DISTINCT logStreamName whose events are exactly the lines its command echoed, and that stream's first event timestamp is no earlier than the first container's last event timestamp.

Emulator: no verdict for any of it. Replay reports `[mismatch] batch__logs.batch-maxvcpus-cap-holds-second-job-runnable-then-runs-it` with `Error: the check timed out: its process outlived its 60s budget and was killed`. The RUNNING-occupancy assertion, the RUNNABLE-hold assertion, the ListJobs RUNNABLE-membership assertion, the SUCCEEDED/exitCode assertions, the per-job awslogs stream assertions and the cross-stream ordering assertion were all left ungraded; nothing in the run shows the first job ever reading RUNNING or the second ever reading RUNNABLE. Hypothesis (stated by neither the model nor any captured response in this run): the compute-environment/queue provisioning or the job state machine does not advance a submitted Fargate job to RUNNING in observable time, so every poll in the body runs against jobs whose status never changes and the body never reaches its first assertion inside the budget.

Why: a client cannot tell from this emulator whether maxvCpus is a hard constraint or advice. Work submitted past the cap either appears to run concurrently (over-committing capacity the caller sized deliberately) or sits in a status whose change the caller's poll loop never observes — so queue-depth dashboards, RUNNABLE-based backlog alarms, and any ordering assumption built on "the second job starts after the first finishes" are unverifiable, as is the per-attempt log stream a caller follows to read its container's output. Code that polls for these documented steady states hangs instead of completing or failing.

Fix: the Batch job scheduler and job state machine — vCPU accounting of RUNNING jobs against the compute environment's computeResources.maxvCpus, the SUBMITTED->PENDING->RUNNABLE hold while the cap is saturated, the RUNNABLE->STARTING->RUNNING->SUCCEEDED progression once capacity frees (with container.exitCode), the ListJobs jobStatus=RUNNABLE projection over the queue, and the per-attempt container.logStreamName publication that CloudWatch Logs then serves.

Traces: behavioral check batch__logs.batch-maxvcpus-cap-holds-second-job-runnable-then-runs-it (verdict mismatch, process killed at the 60s budget). Open issues describing a similar scenario that do NOT carry this check's replay key, so they do not cover it: 20261225T153106Z-batch-logs-the-maxvcpus-1-placement-serialisation-scenario-ab765f.md, 20261225T141415Z-batch-logs-a-maxvcpus-1-fargate-compute-environment-c7edfd.md, 20261225T114950Z-batch-logs-the-maxvcpus-1-capacity-serialisation-scenario.md, 20261225T080228Z-batch-logs-the-maxvcpus-1-placement-serialisation-scenario-e06bf1.md.

## Evidence
Expected (AWS): SubmitJob #1 (1 vCPU, on a maxvCpus=1 FARGATE environment) -> DescribeJobs reports status RUNNING. SubmitJob #2 of the same definition -> for the whole window in which #1 stays RUNNING, DescribeJobs reports #2 only in {SUBMITTED, PENDING, RUNNABLE} and at least once in RUNNABLE, and ListJobs(jobQueue=<queue>, jobStatus="RUNNABLE") includes #2's jobId. After #1 reaches SUCCEEDED with container.exitCode == 0 and a container.logStreamName under the awslogs-stream-prefix, #2 reaches SUCCEEDED on its own with a DIFFERENT logStreamName holding exactly the two lines its command echoed, and that stream's first event timestamp (ms) is >= the timestamp of #1's last event.

Actual (emulator): no response captured for any of those reads. Replay verdict line, verbatim:
  [mismatch] batch__logs.batch-maxvcpus-cap-holds-second-job-runnable-then-runs-it
  Error: the check timed out: its process outlived its 60s budget and was killed
No status code, no error code and no mismatched field exists for this check because the flow produced none. The requirement is the JobStatus vocabulary and the transitions themselves (RUNNING occupancy; the second job held in RUNNABLE; both ending SUCCEEDED with exitCode 0; one log stream per attempt; non-decreasing event timestamps across the two streams). The job ids, queue/compute-environment names, log group and stream names and the timestamps any one run mints are values of that run, not part of the requirement.

## Steps to Reproduce
1. CreateLogGroup for the job definition's awslogs configuration; create a task execution role trusted by ecs-tasks.amazonaws.com allowing ecr pull plus logs:CreateLogStream / logs:PutLogEvents.
2. CreateComputeEnvironment: type=MANAGED, state=ENABLED, computeResources={type: "FARGATE", maxvCpus: 1, subnets, securityGroupIds}; poll DescribeComputeEnvironments until status VALID. CreateJobQueue over it; poll until VALID.
3. RegisterJobDefinition: type=container, platformCapabilities=["FARGATE"], resourceRequirements VCPU=1 / MEMORY=2048, command ["sh","-c","echo BEGIN=$MARKER; sleep $HOLD; echo DONE=$MARKER"], logConfiguration awslogs with a stream prefix.
4. SubmitJob #1 with containerOverrides.environment MARKER=FIRST, HOLD=<hold seconds>; poll DescribeJobs until it reads RUNNING.
   -> AWS: status RUNNING. Emulator: never observed; the check is killed at its 60s budget here.
5. SubmitJob #2 with MARKER=SECOND, HOLD=1. While #1 stays RUNNING, poll DescribeJobs on both: #2 must only ever read SUBMITTED/PENDING/RUNNABLE and must be seen at least once in RUNNABLE.
6. ListJobs(jobQueue=<queue>, jobStatus="RUNNABLE") (paginated) must include #2's jobId.
7. Wait for #1 to reach SUCCEEDED with container.exitCode == 0 and a container.logStreamName starting with the stream prefix; read that stream and find "DONE=FIRST".
8. Wait for #2 to reach SUCCEEDED; its container.logStreamName must differ from #1's and its stream must hold exactly ["BEGIN=SECOND", "DONE=SECOND"].
9. Compare event timestamps: "BEGIN=SECOND" must not predate "DONE=FIRST".
