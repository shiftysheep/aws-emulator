Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__logs.batch-maxvcpus-cap-holds-second-job-runnable-then-runs-it batch__logs.batch-sequential-array-children-run-one-at-a-time-in-index-order
Issue-Finder-Service: com.amazonaws.batch#AWSBatchV20160810
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: 32e7305979138ab33cd7be7567daad3f831932f5

# batch__logs: the maxvCpus=1 placement-serialisation scenario still reaches no verdict — two 1-vCPU jobs are never serialised into a RUNNING window, a RUNNABLE hold and a per-attempt log stream inside the check budget

> _Note: this issue was identified against the code base at commit `32e7305979138ab33cd7be7567daad3f831932f5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
One net-new root cause in the batch (+logs) emulator, found by replaying the behavioral suite (simparity-behavioral-aws-v1). The failing check reaches no assertion at all: its process is killed by the 60 s per-check budget, so the entire capacity-serialisation contract it exists to grade is unexercised against the emulator.

This check is NOT owned by any open issue — the replay report marks it neither ALREADY FILED nor OWNED. Several open batch__logs issues describe a similar-looking maxvCpus stall (20261203T014434Z-batch-logs-the-maxvcpus-capacity-cap-scenario-reaches.md, 20261221T203115Z-batch-logs-the-maxvcpus-capacity-cap-scenario-still.md, 20261223T031010Z-batch-logs-the-maxvcpus-capacity-cap-never-serialises.md, 20261223T155548Z-batch-logs-a-maxvcpus-1-compute-environment-never.md, 20261223T171704Z-batch-logs-the-maxvcpus-1-placement-serialisation-scenario.md, 20261223T192956Z / 20261223T223035Z / 20261224T010239Z / 20261224T160041Z / 20261225T020606Z batch__logs entries) but none of them carries this check's replay key, so this check stays ungraded even after all of them are closed and it must be closed against THIS check.

Cause 1 of 1: a Batch job's placement lifecycle never becomes observable on a timescale a client can wait on, so the maxvCpus=1 serialisation of two 1-vCPU jobs — RUNNING for the first, a RUNNABLE hold for the second, its release on the first's SUCCEEDED, and the per-attempt CloudWatch log stream — reaches no verdict.

AWS: Batch advances a submitted job through the modeled status ladder and gates placement on the compute environment's vCPU cap. Smithy (com.amazonaws.batch#AWSBatchV20160810): JobStatus = SUBMITTED, PENDING, RUNNABLE, STARTING, RUNNING, SUCCEEDED, FAILED; SubmitJob POST /v1/submitjob -> {jobArn, jobName, jobId}; DescribeJobs POST /v1/describejobs -> jobs: JobDetailList; ListJobs POST /v1/listjobs, input {jobQueue, jobStatus: JobStatus, ...} -> {jobSummaryList (required), nextToken}. Concretely, for the behavior under test with maxvCpus=1 and a 1-vCPU job definition:
  - the first submitted job is placed and DescribeJobs reports it RUNNING, with ContainerDetail.taskArn ("Each container attempt receives a task ARN when they reach the STARTING status") and ContainerDetail.logStreamName ("Each container attempt receives a log stream name when they reach the RUNNING status");
  - a second 1-vCPU job submitted while the first runs cannot be placed: it stays RUNNABLE for the whole window, with no attempts and no startedAt, and is listed by ListJobs(jobQueue=<q>, jobStatus='RUNNABLE'). JobDetail.statusReason documents MISCONFIGURATION:COMPUTE_ENVIRONMENT_MAX_RESOURCE precisely because maxvCpus is a real placement gate;
  - when the first job reaches SUCCEEDED the held job is released with no resubmission and runs to SUCCEEDED itself, reporting JobDetail.startedAt ("when the job transitioned from the STARTING state to the RUNNING state") no earlier than the first job's stoppedAt ("when the job transitioned from the RUNNING state to a terminal state");
  - each job's container writes to its OWN CloudWatch Logs stream under the configured log group, so the second job's stream holds exactly the two lines its own container emitted and its first event timestamp is no earlier than the first container's last.
All of the above is modeled/documented behavior; the concrete job ids, task ARNs, stream names and epoch timestamps a run produces are per-run values and are not part of the requirement.

Emulator: none of the sequence is gradeable. The check is killed with 'the check timed out: its process outlived its 60s budget and was killed' before it reaches its first assertion, so the emulator never produced, inside that budget, the chain of observables the scenario needs: a compute environment and job queue that settle VALID, a first job that reads RUNNING, a second job held in RUNNABLE and listed by ListJobs, that job released to SUCCEEDED after the first SUCCEEDS, and two disjoint per-job log streams. The suite reports no error from any individual API call — the sequence simply never converges. Hypothesis (not stated by the model or the recording): the stall is in the Fargate job placement lifecycle rather than in a single refusal; the same emulator is independently observed to report a Fargate job's status as only ['SUBMITTED','SUCCEEDED'] with no RUNNING window at all (behavioral check batch.job-runs-to-succeeded-with-exit-code-and-status-sequence), which would make every wait in this check unsatisfiable.

Why: a client relying on AWS's behavior uses maxvCpus as the concurrency control for a Batch fleet — submit more work than the environment can run and expect the surplus to queue in RUNNABLE, visible via ListJobs(jobStatus='RUNNABLE'), then drain one job at a time as capacity frees. Against this emulator that control loop has no observable effect to wait on: a poller waiting for the first job's RUNNING, for the second job to appear in the RUNNABLE backlog, or for it to reach SUCCEEDED after the first finishes, hangs until its own timeout. A user also cannot distinguish 'held because the environment is full' from 'never placed at all', and cannot correlate a job attempt with its own /aws/batch log stream, which is the only way to read a container's output.

Fix: the Batch job-lifecycle state machine and its placement scheduler (the SubmitJob/DescribeJobs/ListJobs job-state advance for platformCapabilities FARGATE, including the maxvCpus accounting that must hold a surplus job in RUNNABLE while the environment is saturated and release it when a running job goes terminal), the compute-environment and job-queue status transitions that must settle VALID promptly, and the DescribeJobs serializer that must then report container.taskArn, container.logStreamName, attempts[] and startedAt/stoppedAt — plus the per-attempt CloudWatch Logs stream creation under the job definition's configured log group. The sequence must converge on a timescale a client can wait on, not only eventually.

Traces: behavioral check batch__logs.batch-maxvcpus-cap-holds-second-job-runnable-then-runs-it.

## Evidence
Behavioral suite simparity-behavioral-aws-v1: 327/357 passed (91.6%); emulator up and serving (service batch: 282/295 checks reached verdicts). bootstrap_signal false; get_bootstrap_status() reports no pending services.

Failing check under service heading '### batch__logs', marked neither ALREADY FILED nor OWNED:
  [mismatch] batch__logs.batch-maxvcpus-cap-holds-second-job-runnable-then-runs-it
  Error: the check timed out: its process outlived its 60s budget and was killed

The check never reached an assertion, so there is no per-field expected/actual pair; the divergence is that the emulator does not produce the scenario's observables at all. What the check would have graded, had the sequence converged (from its own body and docstring — "With maxvCpus=1, a second 1-vCPU job waits in RUNNABLE (listed by ListJobs, never placed) while the first runs, then runs to SUCCEEDED once the first SUCCEEDS: its own log stream holds exactly BEGIN=SECOND, DONE=SECOND, and its first line is no earlier than the first container's last"):
  - a MANAGED FARGATE compute environment created with max_vcpus=1 and an ENABLED job queue ordering it both settle to status VALID;
  - the first job (containerOverrides environment MARKER=FIRST, HOLD=150) is awaited to RUNNING or a terminal status — AWS reports RUNNING;
  - the second job (MARKER=SECOND) is observed for a window of _OBSERVE_S=75 s (at least _MIN_WINDOW_S=45 s) during which it must stay RUNNABLE, never placed, and must appear in ListJobs(jobQueue=<queue>, jobStatus='RUNNABLE');
  - after the first job reaches SUCCEEDED the second is released without resubmission and reaches SUCCEEDED, with startedAt no earlier than the first job's stoppedAt;
  - the second job's own CloudWatch Logs stream under the configured log group holds exactly 'BEGIN=SECOND' and 'DONE=SECOND', and its first event is no earlier than the first container's last.
Against the emulator the run is killed at the 60 s budget before the first of these can be graded.

Model citations (Smithy, com.amazonaws.batch#AWSBatchV20160810): SubmitJob -> POST /v1/submitjob, output {jobArn, jobName, jobId}, errors ClientException 400 / ServerException 500; DescribeJobs -> POST /v1/describejobs, output jobs: JobDetailList; ListJobs -> POST /v1/listjobs, input {jobQueue, jobStatus: JobStatus, maxResults, nextToken, filters}, output {jobSummaryList (required), nextToken}, paginated by nextToken; JobStatus = [SUBMITTED, PENDING, RUNNABLE, STARTING, RUNNING, SUCCEEDED, FAILED]; JobDetail.{status, statusReason, attempts: AttemptDetails, startedAt, stoppedAt, container}; JobDetail.statusReason enumerates MISCONFIGURATION:COMPUTE_ENVIRONMENT_MAX_RESOURCE ("All compute environments have a maxVcpu setting that is smaller than the job requirements"); JobDetail.startedAt "when the job transitioned from the STARTING state to the RUNNING state"; JobDetail.stoppedAt "when the job transitioned from the RUNNING state to a terminal state"; ContainerDetail.taskArn "Each container attempt receives a task ARN when they reach the STARTING status"; ContainerDetail.logStreamName "Each container attempt receives a log stream name when they reach the RUNNING status".

No per-run value (job id, job ARN, task ARN, log stream name, epoch timestamp, request id, generated log-group/queue/definition name) is part of the requirement — only the statuses, the RUNNABLE hold under maxvCpus, the ListJobs backlog membership, the release ordering startedAt(second) >= stoppedAt(first), and the per-job log-stream contents.

## Steps to Reproduce
Replay behavioral check batch__logs.batch-maxvcpus-cap-holds-second-job-runnable-then-runs-it, or reproduce by hand against the emulator:
1. CreateLogGroup (CloudWatch Logs) for the job definition's awslogs configuration.
2. Create an ECS task execution role (IAM CreateRole with an ecs-tasks.amazonaws.com trust policy + the ECS task-execution and logs permissions) and a VPC with one public subnet and its default security group.
3. CreateComputeEnvironment: type MANAGED, FARGATE compute resources on that subnet/security group, maxvCpus=1. Poll DescribeComputeEnvironments until status VALID. CreateJobQueue (state ENABLED) ordering it; poll DescribeJobQueues until status VALID.
4. RegisterJobDefinition: type container, platformCapabilities [FARGATE], command ['sh','-c','echo BEGIN=$MARKER; sleep $HOLD; echo DONE=$MARKER'], the execution role, resourceRequirements VCPU 1 / MEMORY 2048, logConfiguration awslogs pointing at the log group.
5. SubmitJob #1 with containerOverrides environment MARKER=FIRST, HOLD=150. Poll DescribeJobs until it reports RUNNING — AWS places it; the emulator's poll does not converge inside the budget.
6. SubmitJob #2 with containerOverrides environment MARKER=SECOND, HOLD=1. For ~75 s poll DescribeJobs on it and call ListJobs(jobQueue=<queue>, jobStatus='RUNNABLE'): AWS keeps it RUNNABLE with no attempts and no startedAt, and lists it in the RUNNABLE backlog, because maxvCpus=1 is fully consumed by job #1.
7. Poll DescribeJobs until job #1 reports SUCCEEDED, then poll job #2: AWS releases it with no resubmission to SUCCEEDED, with startedAt >= job #1's stoppedAt.
8. Read each job's container.logStreamName from DescribeJobs and GetLogEvents on it: AWS gives job #2 its own stream holding exactly 'BEGIN=SECOND' and 'DONE=SECOND', with its first event no earlier than job #1's last.
Against the emulator the whole run is killed by the 60 s per-check budget before step 6 can be graded.
