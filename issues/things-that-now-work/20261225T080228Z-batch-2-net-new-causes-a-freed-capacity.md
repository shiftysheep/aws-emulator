Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch.job-queue-priority-scheduling-order-enforced batch.job-runs-to-succeeded-with-exit-code-and-status-sequence
Issue-Shape-Id: com.amazonaws.batch#AWSBatchV20160810
Issue-Key: batch.job-queue-priority-scheduling-order-enforced|run#18|AssertionError|assert winner["b"] is False, "the low-priority queue's job should still be waiting when the high-priority job advances"
Issue-Key: batch.job-runs-to-succeeded-with-exit-code-and-status-sequence|run#10|AssertionError|assert set(trace) & {"RUNNABLE", "STARTING", "RUNNING"}, (
Issue-Finder-Service: com.amazonaws.batch#AWSBatchV20160810
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810
Issue-Commit: 32e7305979138ab33cd7be7567daad3f831932f5

# batch: 2 net-new causes — a freed capacity slot releases every RUNNABLE job at once instead of the highest-priority queue's job, and a Fargate job teleports SUBMITTED → SUCCEEDED without ever being queued or running

> _Note: this issue was identified against the code base at commit `32e7305979138ab33cd7be7567daad3f831932f5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Two net-new root causes in the batch emulator's job placement/lifecycle, found by replaying the behavioral suite (simparity-behavioral-aws-v1). Both are in the SubmitJob/DescribeJobs job-state machine but are independent defects and must each be closed.

Neither is owned by an open issue. The nearest open batch issues — 20261217T054511Z-batch-6-causes-canceljob-stops-a-running-job.md, 20261222T043149Z-batch-4-causes-an-eks-compute-environment-reports.md and 20261206T004514Z-batch-the-disabled-compute-environment-withholding-scenario-reaches.md — carry other checks as their replay keys and do not exercise either behavior below, so closing them leaves both of these unverified.

=== Cause 1 of 2: job-queue priority is not applied when capacity frees up; every waiting job is released at once ===
Failing check: batch.job-queue-priority-scheduling-order-enforced

AWS: Batch evaluates job queues that share a compute environment in descending priority order. Smithy (com.amazonaws.batch#AWSBatchV20160810), CreateJobQueueRequest.priority: "The priority of the job queue. Job queues with a higher priority (or a higher integer value for the priority parameter) are evaluated first when associated with the same compute environment. Priority is determined in descending order. For example, a job queue with a priority value of 10 is given scheduling preference over a job queue with a priority value of 1." Combined with the compute environment's maxvCpus cap (JobDetail.statusReason documents MISCONFIGURATION:COMPUTE_ENVIRONMENT_MAX_RESOURCE for jobs whose requirements exceed maxvCpus, i.e. the cap is a real placement gate), the required behavior is: with maxvCpus sized for exactly one 1-vCPU job, when the occupying job terminates, exactly ONE waiting job is dispatched, and it is the one on the higher-priority queue. The job on the lower-priority queue stays in JobStatus RUNNABLE (Smithy JobStatus = SUBMITTED | PENDING | RUNNABLE | STARTING | RUNNING | SUCCEEDED | FAILED) until capacity frees again. Note priority is a queue-evaluation order, not a submission order: the lower-priority queue's job having been submitted FIRST must not win the slot.

Emulator: when the filler job on the priority-1 queue reaches SUCCEEDED and the single slot frees, BOTH waiting jobs leave RUNNABLE in the same observation. The check samples {b: status(B) not in (RUNNABLE,), c: status(C) not in (RUNNABLE,)} every 2 s and the first non-RUNNABLE snapshot has c == True AND b == True, failing `assert winner["b"] is False` with "the low-priority queue's job should still be waiting when the high-priority job advances". So the emulator neither holds the second job behind the maxvCpus cap nor orders the release by queue priority — it advances all RUNNABLE jobs together, and the queue's priority value has no observable effect on placement.

Why: a client relying on AWS's behavior uses queue priority as the one lever for expedited work — a low-priority bulk queue and a high-priority interactive queue on the same constrained fleet, where urgent work is expected to jump the backlog. Against this emulator priority is inert: a test or scheduler that submits to a priority-100 queue and asserts it is placed ahead of an already-queued priority-1 job cannot observe the difference, and anything that measures contention (how many jobs are concurrently non-RUNNABLE under maxvCpus) reads unbounded concurrency instead of the configured cap. Capacity-planning and fair-share logic built on either signal is silently wrong.

Fix: the Batch placement scheduler — the component that selects the next job to dispatch when a compute environment's capacity frees. It must (a) account the running jobs' resourceRequirements against the compute environment's maxvCpus and admit only as many jobs as fit, and (b) iterate the eligible job queues in descending CreateJobQueue/UpdateJobQueue priority before considering submission order within a queue. The DescribeJobs read path must then keep the unplaced job reported as RUNNABLE.

=== Cause 2 of 2: a Fargate job reaches SUCCEEDED without ever being observed RUNNABLE, STARTING or RUNNING ===
Failing check: batch.job-runs-to-succeeded-with-exit-code-and-status-sequence

AWS: a submitted job advances through the modeled status ladder before it can be terminal. Smithy JobStatus = SUBMITTED, PENDING, RUNNABLE, STARTING, RUNNING, SUCCEEDED, FAILED; JobDetail.status doc refers to jobs that "don't progress to STARTING", and JobDetail.startedAt is "when the job transitioned from the STARTING state to the RUNNING state" while stoppedAt is "when the job transitioned from the RUNNING state to a terminal state". ContainerDetail.taskArn: "Each container attempt receives a task ARN when they reach the STARTING status"; ContainerDetail.logStreamName: "Each container attempt receives a log stream name when they reach the RUNNING status". A job that reaches SUCCEEDED therefore must have passed through RUNNABLE/STARTING/RUNNING and must report startedAt and stoppedAt with createdAt <= startedAt <= stoppedAt. The real run is observable for long enough for a poller to see at least one of those states.

Emulator: DescribeJobs reports the status sequence ['SUBMITTED', 'SUCCEEDED'] for a Fargate job — the check's poller, which traces every distinct status it observes until the job is terminal, never sees RUNNABLE, STARTING or RUNNING, and `assert set(trace) & {"RUNNABLE", "STARTING", "RUNNING"}` fails with "job reached SUCCEEDED without ever being observed queued or running: ['SUBMITTED', 'SUCCEEDED']". The job is marked terminal in the same breath as it is accepted, so the intermediate states are never materialised in the state the read path serves. (The suite reports no API-level error: SubmitJob and DescribeJobs both answer 200.) Hypothesis — not stated by the model: SubmitJob writes the job straight to a terminal record instead of enqueuing it for the placement scheduler that Cause 1 also implicates.

Why: every client that waits on a Batch job polls DescribeJobs for RUNNABLE/STARTING/RUNNING — botocore waiters, Step Functions' .sync integration, CI harnesses and dashboards all key off those states to distinguish "queued", "placed" and "running", and off container.taskArn/logStreamName (populated at STARTING/RUNNING) to reach the ECS task and its log stream. A job that teleports to SUCCEEDED makes a queued job indistinguishable from a placed one, gives a client no hook to observe or cancel work in flight, and leaves nothing to correlate with the backing task or /aws/batch/job log stream.

Fix: the SubmitJob handler and the Batch job-lifecycle state machine that backs DescribeJobs — a submitted job must be recorded in SUBMITTED and advanced through PENDING/RUNNABLE/STARTING/RUNNING by the placement scheduler, with each transition observable to a DescribeJobs poller, before it is settled SUCCEEDED; the DescribeJobs serializer must report startedAt (set at STARTING -> RUNNING) and stoppedAt (set at RUNNING -> terminal), and container.taskArn/container.logStreamName from STARTING/RUNNING onward.

Traces: behavioral checks batch.job-queue-priority-scheduling-order-enforced (cause 1) and batch.job-runs-to-succeeded-with-exit-code-and-status-sequence (cause 2).

## Evidence
Behavioral suite simparity-behavioral-aws-v1: 327/357 passed (91.6%); emulator up and serving (service batch: 282/295 checks reached verdicts). bootstrap_signal false; get_bootstrap_status() reports no pending services.

Failing checks under service heading '### batch', neither marked ALREADY FILED nor OWNED:

[mismatch] batch.job-queue-priority-scheduling-order-enforced
  File "check_batch_job_queue_priority_scheduling_order_enforced.py", line 73, in run
    assert winner["b"] is False, "the low-priority queue's job should still be waiting when the high-priority job advances"
  AssertionError: the low-priority queue's job should still be waiting when the high-priority job advances

  Expected (AWS): on the first observation in which either waiting job has left RUNNABLE, {b: False, c: True} — only the job on the priority-100 queue has advanced; the job on the priority-1 queue, although submitted first, is still RUNNABLE because the single 1-vCPU slot admits exactly one job.
  Actual (emulator): {b: True, c: True} — both jobs left RUNNABLE in the same 2 s sample. The preceding assertion `winner["c"] is True` passed, so the failure is specifically that the lower-priority queue's job was NOT withheld.

[mismatch] batch.job-runs-to-succeeded-with-exit-code-and-status-sequence
  File "check_batch_job_runs_to_succeeded_with_exit_code_and_status_sequence.py", line 491, in run
    assert set(trace) & {"RUNNABLE", "STARTING", "RUNNING"}, (...)
  AssertionError: job reached SUCCEEDED without ever being observed queued or running: ['SUBMITTED', 'SUCCEEDED']

  Expected (AWS): the traced DescribeJobs status sequence for a Fargate job running ['/bin/sh','-c','exit 0'] intersects {RUNNABLE, STARTING, RUNNING} and is monotonic through JobStatus; the terminal JobDetail carries container.exitCode 0, container.taskArn, container.logStreamName, exactly one attempts[] entry with container.exitCode 0, and integer createdAt <= startedAt <= stoppedAt.
  Actual (emulator): trace == ['SUBMITTED', 'SUCCEEDED'] — no intermediate state is ever observable; the check is cut off at this assertion before the taskArn/logStreamName/attempts/timestamp assertions are reached.

Model citations (Smithy, com.amazonaws.batch#AWSBatchV20160810):
  SubmitJob -> POST /v1/submitjob, output {jobArn, jobName, jobId}, errors ClientException 400 / ServerException 500.
  DescribeJobs -> POST /v1/describejobs, output jobs: JobDetailList.
  CreateJobQueue -> POST /v1/createjobqueue, input {jobQueueName (required), state: JQState, priority (required), computeEnvironmentOrder, ...}. priority doc: "Job queues with a higher priority (or a higher integer value for the priority parameter) are evaluated first when associated with the same compute environment. Priority is determined in descending order. For example, a job queue with a priority value of 10 is given scheduling preference over a job queue with a priority value of 1."
  JobStatus = [SUBMITTED, PENDING, RUNNABLE, STARTING, RUNNING, SUCCEEDED, FAILED].
  JobDetail.startedAt: "when the job transitioned from the STARTING state to the RUNNING state"; JobDetail.stoppedAt: "when the job transitioned from the RUNNING state to a terminal state"; JobDetail.statusReason documents MISCONFIGURATION:COMPUTE_ENVIRONMENT_MAX_RESOURCE ("All compute environments have a maxVcpu setting that is smaller than the job requirements").
  ContainerDetail.taskArn: "Each container attempt receives a task ARN when they reach the STARTING status"; ContainerDetail.logStreamName: "Each container attempt receives a log stream name when they reach the RUNNING status"; ContainerDetail.exitCode: "The exit code returned upon completion".

No per-run value (job id, job ARN, task ARN, log stream name, epoch timestamp, request id, generated queue/definition name) is part of either requirement — only the statuses, their ordering, which of two jobs is admitted when one slot frees, and the presence of startedAt/stoppedAt/taskArn/logStreamName.

## Steps to Reproduce
Cause 1 — queue priority / maxvCpus release order (replay behavioral check batch.job-queue-priority-scheduling-order-enforced), or by hand:
1. Create an ECS task execution role (IAM CreateRole with an ecs-tasks.amazonaws.com trust policy + AttachRolePolicy AmazonECSTaskExecutionRolePolicy) and a VPC with one public subnet and its default security group.
2. CreateComputeEnvironment: type MANAGED, FARGATE compute resources on that subnet/security group, maxvCpus=1. Poll DescribeComputeEnvironments until status VALID.
3. CreateJobQueue twice against that one compute environment (computeEnvironmentOrder [{order:1, computeEnvironment:<ce>}], state ENABLED): one with priority=1 ("low"), one with priority=100 ("high").
4. RegisterJobDefinition twice (type container, platformCapabilities [FARGATE], resourceRequirements VCPU 1 / MEMORY 2048, the execution role): a filler definition running ['sleep','30'] and a probe definition running ['echo','probe'].
5. SubmitJob the filler to the LOW-priority queue; poll DescribeJobs until it is RUNNING — it now occupies the only 1-vCPU slot.
6. SubmitJob the probe definition to the LOW-priority queue (job B) FIRST, then to the HIGH-priority queue (job C). Poll DescribeJobs until both report RUNNABLE.
7. Poll DescribeJobs until the filler reports SUCCEEDED, then sample both B and C every 2 s and record the first sample in which either has left RUNNABLE.
8. AWS: in that sample only C has left RUNNABLE; B is still RUNNABLE (one slot, high-priority queue evaluated first). Emulator: both B and C have left RUNNABLE in the same sample.

Cause 2 — status ladder on a Fargate job (replay behavioral check batch.job-runs-to-succeeded-with-exit-code-and-status-sequence), or by hand:
1. Create the same ECS task execution role, VPC/subnet/security group, a MANAGED FARGATE compute environment (poll to status VALID) and an ENABLED job queue ordering it (poll to status VALID).
2. RegisterJobDefinition: type container, platformCapabilities [FARGATE], image public.ecr.aws/docker/library/busybox:1.36, command ['/bin/sh','-c','exit 0'], the execution role, resourceRequirements VCPU 0.25 / MEMORY 512, assignPublicIp ENABLED.
3. SubmitJob against that queue and immediately begin polling DescribeJobs, recording every distinct JobDetail.status until the job is SUCCEEDED or FAILED.
4. AWS: the recorded sequence contains at least one of RUNNABLE, STARTING, RUNNING before SUCCEEDED, and the terminal JobDetail has container.exitCode 0, container.taskArn, container.logStreamName, exactly one attempts[] entry with container.exitCode 0, and integer createdAt <= startedAt <= stoppedAt.
5. Emulator: the recorded sequence is exactly ['SUBMITTED', 'SUCCEEDED'] — no intermediate status is ever returned.
