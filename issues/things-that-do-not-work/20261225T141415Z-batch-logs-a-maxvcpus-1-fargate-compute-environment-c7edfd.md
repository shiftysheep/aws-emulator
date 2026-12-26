Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__logs.batch-maxvcpus-cap-holds-second-job-runnable-then-runs-it batch__logs.batch-sequential-array-children-run-one-at-a-time-in-index-order
Issue-Finder-Service: com.amazonaws.batch#AWSBatchV20160810
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: f5962c0d81e6c25d3b0b738e50bc5fad32aeec3c

# batch__logs: a maxvCpus=1 Fargate compute environment never serialises two 1-vCPU jobs — the RUNNING occupancy, the RUNNABLE hold, the ListJobs backlog and the release are never observable

> _Note: this issue was identified against the code base at commit `f5962c0d81e6c25d3b0b738e50bc5fad32aeec3c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Cause 1 of 1: a MANAGED/FARGATE compute environment created with computeResources.maxvCpus=1 does not drive two 1-vCPU jobs through an observable, serialised placement lifecycle. The check batch__logs.batch-maxvcpus-cap-holds-second-job-runnable-then-runs-it reaches none of its assertions: its process consumes the whole 60s budget and is killed, so neither the first job's RUNNING occupancy, the second job's RUNNABLE wait, the ListJobs(jobStatus=RUNNABLE) backlog membership, nor the released job's own awslogs stream is ever produced for grading. Failing check id: batch__logs.batch-maxvcpus-cap-holds-second-job-runnable-then-runs-it.

AWS: Smithy (com.amazonaws.batch#AWSBatchV20160810) models JobStatus as the enum SUBMITTED | PENDING | RUNNABLE | STARTING | RUNNING | SUCCEEDED | FAILED, and ListJobs takes jobQueue plus jobStatus so a queue's backlog is enumerable per status; DescribeJobs reports JobDetail.container.logStreamName and container.exitCode. ComputeResource.maxvCpus is the environment's vCPU ceiling. AWS Batch places a submitted job against that ceiling: with maxvCpus=1 and a job definition requesting VCPU=1, the first job is placed and reads RUNNING, a second identical job WAITS in RUNNABLE (and is returned by ListJobs with jobStatus=RUNNABLE on that queue) for as long as the first holds the only vCPU, and is placed and run to SUCCEEDED only after the first goes terminal. Each container writes its own awslogs stream named from the job definition's awslogs-stream-prefix (a 'batch/...' name) and that name is reported as container.logStreamName. Beyond those model facts this is recorded behavior only: the recording shows both jobs reaching RUNNING and then SUCCEEDED with container.exitCode 0, each with a distinct 'batch/' stream, and the second container's first log event timestamp not preceding the first container's last.

Emulator: the replay reports for this check 'the check timed out: its process outlived its 60s budget and was killed' — no assertion was ever evaluated. Within the budget the Batch estate (compute environment reaching VALID, queue reaching VALID, job placed, job reaching RUNNING, job reaching terminal) never advances far enough for the check to read a status, so no RUNNING window, no RUNNABLE backlog, no ListJobs membership and no log stream exist to compare. The emulator exposes no observable capacity-gated placement sequence at all.

Why: a client that submits more work than a compute environment's maxvCpus can hold relies on Batch to queue the excess in RUNNABLE and release it as capacity frees. Against this emulator such a client sees an estate that never reaches a readable placement outcome inside any reasonable client timeout, so concurrency-capped fan-out, workers polling DescribeJobs/ListJobs for a RUNNABLE backlog, and log consumers keyed on container.logStreamName all hang instead of progressing, and no maxvCpus accounting can be exercised.

Fix: the Batch job lifecycle/scheduler in the batch service crate — the SubmitJob handler and the state that advances a job through SUBMITTED → PENDING → RUNNABLE → STARTING → RUNNING → terminal against the compute environment's maxvCpus accounting, together with the DescribeJobs/ListJobs read paths that must expose RUNNING occupancy and the per-status backlog, and the container/awslogs stream a job reports. Each observable state must be reached promptly enough that a polling client can read the transitions.

Similar open issues exist in this family — for example 20261225T114950Z-batch-logs-the-maxvcpus-1-capacity-serialisation-scenario.md, 20261225T100900Z-batch-logs-a-maxvcpus-1-fargate-compute-environment-fadb8b.md and 20261225T080228Z-batch-logs-the-maxvcpus-1-placement-serialisation-scenario-e06bf1.md — but the replay report does not mark this check as owned by any of them, so it is filed on its own and those issues are named here for context.

Traces: batch__logs.batch-maxvcpus-cap-holds-second-job-runnable-then-runs-it.

## Evidence
Expected (AWS): first SubmitJob → DescribeJobs reports status RUNNING while it holds the single vCPU; second SubmitJob → DescribeJobs reports only SUBMITTED/PENDING/RUNNABLE for the whole observation window with RUNNABLE seen at least once, and ListJobs(jobQueue=<queue>, jobStatus='RUNNABLE') includes that jobId; when the first job reaches SUCCEEDED with container.exitCode 0 the held job is placed and also reaches SUCCEEDED, with its own distinct container.logStreamName starting 'batch/'; the released container's first log event timestamp >= the first container's last.

Actual (emulator): no assertion is ever reached. The suite reports for batch__logs.batch-maxvcpus-cap-holds-second-job-runnable-then-runs-it: 'the check timed out: its process outlived its 60s budget and was killed'. No RUNNING status, no RUNNABLE status, no ListJobs backlog membership and no log stream were produced inside the budget.

## Steps to Reproduce
1. Create an IAM task-execution role and a network (VPC, public subnet, internet gateway with default route, default security group).
2. CreateComputeEnvironment: type=MANAGED, state=ENABLED, computeResources.type=FARGATE, maxvCpus=1, with that subnet/security group; poll DescribeComputeEnvironments until status=VALID.
3. CreateJobQueue (state=ENABLED, priority 1) referencing the compute environment; poll DescribeJobQueues until status=VALID.
4. RegisterJobDefinition with containerProperties resourceRequirements VCPU=1 and MEMORY=2048, command ['sh','-c','echo BEGIN=$MARKER; sleep $HOLD; echo DONE=$MARKER'], logConfiguration awslogs with a stream prefix into a log group.
5. SubmitJob with containerOverrides.environment MARKER=FIRST, HOLD=150; poll DescribeJobs until status=RUNNING.
6. SubmitJob a second job with MARKER=SECOND, HOLD=1; poll DescribeJobs on both: the first must stay RUNNING and the second must be seen only in SUBMITTED/PENDING/RUNNABLE (RUNNABLE at least once) and must appear in ListJobs(jobQueue, jobStatus='RUNNABLE').
7. Wait for the first job to reach SUCCEEDED, then for the second to be placed and reach SUCCEEDED; read each job's container.logStreamName and its events from CloudWatch Logs.
Observed: none of these reads ever yields the expected state — the check process is killed at its 60s budget with no assertion evaluated.
