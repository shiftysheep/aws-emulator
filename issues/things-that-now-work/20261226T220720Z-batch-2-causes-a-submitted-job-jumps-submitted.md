Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch.job-runs-to-succeeded-with-exit-code-and-status-sequence batch.submit-ec2-job-definition-to-ecs-managed-instances-queue-rejected
Issue-Shape-Id: com.amazonaws.batch#AWSBatchV20160810
Issue-Key: batch.job-runs-to-succeeded-with-exit-code-and-status-sequence|run#10|AssertionError|assert set(trace) & {"RUNNABLE", "STARTING", "RUNNING"}, (
Issue-Key: batch.submit-ec2-job-definition-to-ecs-managed-instances-queue-rejected|run#34|Timeout|time.sleep(pause)
Issue-Finder-Service: com.amazonaws.batch#AWSBatchV20160810
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810
Issue-Commit: 2f9fd113f0d630b817f00d042b0b889eba7a1a96

# batch: 2 causes — a submitted job jumps SUBMITTED→SUCCEEDED with no queued or running state, and the ECS_MANAGED_INSTANCES queue EC2-capability refusal scenario reaches no verdict

> _Note: this issue was identified against the code base at commit `2f9fd113f0d630b817f00d042b0b889eba7a1a96`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Two net-new root causes in the Batch job-submission/placement path, both grounded in failing behavioral checks of this run. Neither is marked ALREADY FILED or OWNED in the replay report.

Cause 1 of 2: a container job's observable status timeline collapses to SUBMITTED → SUCCEEDED, with no queued or running state ever readable.
Failing check: batch.job-runs-to-succeeded-with-exit-code-and-status-sequence.
AWS: Smithy (com.amazonaws.batch) JobStatus = SUBMITTED | PENDING | RUNNABLE | STARTING | RUNNING | SUCCEEDED | FAILED. A job accepted by SubmitJob (POST /v1/submitjob → 200 with jobId/jobArn) moves through that enum in order: it is queued (PENDING/RUNNABLE) until the compute environment can place it, then STARTING while the task is provisioned, then RUNNING for as long as the container process runs, then SUCCEEDED when the container exits 0. AttemptDetail documents the two timestamps as exactly those transitions: startedAt is "when the attempt transitioned from the STARTING state to the RUNNING state" and stoppedAt "when the attempt transitioned from the RUNNING state to a terminal state". A client polling DescribeJobs at the check's interval therefore observes at least one of RUNNABLE/STARTING/RUNNING before the terminal status.
Emulator: the poll loop records only ['SUBMITTED', 'SUCCEEDED'] — AssertionError: "job reached SUCCEEDED without ever being observed queued or running: ['SUBMITTED', 'SUCCEEDED']". The job is marked terminal immediately on submission, so no queueing state and no running window exist at all; the intermediate JobStatus values are never written to the job record.
Why: every client that waits on a Batch job reads its state machine. A waiter or dashboard that keys on RUNNABLE (backlog), STARTING (placement) or RUNNING (in-flight work) sees none of those states, so queue-depth, placement-latency and in-flight accounting are all unobservable; a job that takes zero time to succeed also makes any test of timeouts, capacity limits, cancellation or in-flight behaviour impossible, because there is no window during which the job is live.
Fix: the Batch job lifecycle/placement component behind SubmitJob — the job record's status field and the scheduler that advances it — must publish the modeled intermediate statuses and only report a terminal status when the attempt's container actually exits, setting startedAt/stoppedAt at the STARTING→RUNNING and RUNNING→terminal transitions.

Cause 2 of 2: the "a queue served only by ECS_MANAGED_INSTANCES refuses an EC2-capability job definition" scenario reaches no verdict — the sequence is cut off before any SubmitJob refusal can be read.
Failing check: batch.submit-ec2-job-definition-to-ecs-managed-instances-queue-rejected (verdict mismatch, "Check timed out after 60.0s").
AWS: recorded behavior only for the exact timings; the graded contract is the refusal. CreateComputeEnvironment with computeResources.type=ECS_MANAGED_INSTANCES and a managedInstancesProvider (infrastructureRoleArn + instanceLaunchTemplate{ec2InstanceProfileArn, networkConfiguration}) settles VALID and exposes ecsClusterArn; CreateJobQueue over it settles VALID with a job-queue ARN of the form arn:aws:batch:<region>:<account>:job-queue/<name>; SubmitJob of a `type=container` definition that carries no MANAGED_INSTANCES platform capability is then REFUSED (a ClientException-class error carrying the sentence "Job Queue is attached to Compute Environment that can not run Jobs with capability EC2."), with and without containerOverrides, creating no job and no container instance, while a MANAGED_INSTANCES ecsProperties definition on the same queue is accepted. The fixed text of that refusal is the whole sentence; it carries no request- or state-derived values.
Emulator: the whole scenario produces no verdict. The replay reports only `Error: Check timed out after 60.0s` — not a refusal and not a wrong field: the compute environment VALID / queue VALID / register / submit sequence never advances far enough for the refusal to be read, so neither the refusal nor the acceptance arm is observable. (The 60.0s figure is this runner's per-check budget, not a requirement; what is filed is that the sequence never reaches its observable states.)
Why: a client that sizes an ECS-managed-instances queue gets no signal that an EC2-capability job definition is incompatible with it. Instead of the documented refusal it can observe nothing at all, so job definitions that AWS would reject at submit time cannot be caught against the emulator, and the capability model of ECS_MANAGED_INSTANCES queues is untestable.
Fix: the Batch compute-environment provisioning path for computeResources.type=ECS_MANAGED_INSTANCES (settling the environment VALID with its backing cluster and the queue VALID over it) plus the SubmitJob validation that compares a job definition's platform capabilities against the queue's compute environments and refuses the EC2 case with the sentence above.

Traces: batch.job-runs-to-succeeded-with-exit-code-and-status-sequence (mismatch, assertion on the status trace); batch.submit-ec2-job-definition-to-ecs-managed-instances-queue-rejected (mismatch, "Check timed out after 60.0s").

## Evidence
Cause 1 — Expected: polling DescribeJobs on a submitted Fargate container job yields a status trace that contains at least one of RUNNABLE/STARTING/RUNNING before SUCCEEDED, with container.exitCode 0 and startedAt/stoppedAt set at the STARTING→RUNNING and RUNNING→terminal transitions (Smithy JobStatus = SUBMITTED|PENDING|RUNNABLE|STARTING|RUNNING|SUCCEEDED|FAILED; AttemptDetail.startedAt/stoppedAt docs).
Actual: the observed trace is exactly ['SUBMITTED', 'SUCCEEDED'] — `AssertionError: job reached SUCCEEDED without ever being observed queued or running: ['SUBMITTED', 'SUCCEEDED']`. No queued state and no running window exist.

Cause 2 — Expected: after the ECS_MANAGED_INSTANCES compute environment reads VALID and the queue over it reads VALID, SubmitJob of the no-capability `container` job definition is refused with the message "Job Queue is attached to Compute Environment that can not run Jobs with capability EC2." (fixed text, no variable parts), no job id is returned and no container instance is registered; the MANAGED_INSTANCES ecsProperties definition submitted to the same queue is accepted.
Actual: no verdict at all — `Error: Check timed out after 60.0s`. The refusal, the no-job/no-instance assertions and the acceptance arm are all unobservable.

## Steps to Reproduce
Cause 1:
1. CreateComputeEnvironment: MANAGED/FARGATE; wait until it reads VALID. CreateJobQueue over it; wait until VALID.
2. RegisterJobDefinition: type=container, a command that runs for a few seconds, resourceRequirements VCPU/MEMORY.
3. SubmitJob against that queue.
4. Poll DescribeJobs every second and collect each distinct `status` seen until a terminal status.
5. Observe the collected trace is ['SUBMITTED','SUCCEEDED'] — no PENDING, RUNNABLE, STARTING or RUNNING is ever reported.

Cause 2:
1. Create a subnet + security group, an EC2 instance profile and a Batch infrastructure role, and an ECR repository for the image.
2. CreateComputeEnvironment: MANAGED/ENABLED with computeResources{type=ECS_MANAGED_INSTANCES, maxvCpus=4, managedInstancesProvider{infrastructureRoleArn, instanceLaunchTemplate{ec2InstanceProfileArn, networkConfiguration{subnets, securityGroups}}}}; poll DescribeComputeEnvironments for VALID.
3. CreateJobQueue over that environment; poll DescribeJobQueues for VALID.
4. RegisterJobDefinition: type=container with containerProperties{image, command, resourceRequirements VCPU/MEMORY} and NO platformCapabilities.
5. SubmitJob that definition to that queue, with and without containerOverrides.
6. Observe: the sequence never reaches step 5's answer inside the per-check budget — no refusal, no acceptance, no verdict.
