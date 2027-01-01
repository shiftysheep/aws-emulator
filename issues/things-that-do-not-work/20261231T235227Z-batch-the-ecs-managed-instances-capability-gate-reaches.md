Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch.submit-ec2-job-definition-to-ecs-managed-instances-queue-rejected
Issue-Shape-Id: com.amazonaws.batch#AWSBatchV20160810
Issue-Key: batch.submit-ec2-job-definition-to-ecs-managed-instances-queue-rejected|run#34|Timeout|time.sleep(pause)
Issue-Finder-Service: com.amazonaws.batch#AWSBatchV20160810
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810
Issue-Commit: 3f43fae84de8c91f62b221b84b38db09948708a8

# batch: the ECS_MANAGED_INSTANCES capability gate reaches no verdict — a queue served only by an ECS_MANAGED_INSTANCES compute environment never gets to refuse an EC2 job definition (1 cause)

> _Note: this issue was identified against the code base at commit `3f43fae84de8c91f62b221b84b38db09948708a8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
One net-new root cause in the batch emulator, grounded in the one failing behavioral check the suite lists under `### batch` that it marks neither ALREADY FILED nor OWNED. The check is killed by the per-check budget (`Error: Check timed out after 60.0s`) before it reaches any assertion, so the whole ECS-managed-instances capability differential it exists to grade is unexercised against the emulator. No individual API call is reported as erroring or refused; the sequence simply never converges.

Related but NOT covering this check (none of them carries its replay key, and none exercises the ECS_MANAGED_INSTANCES capability gate): 20261206T004514Z-batch-the-disabled-compute-environment-withholding-scenario-reaches.md, 20261227T194155Z-batch-a-fargate-job-teleports-from-submitted-straight.md, 20261229T084656Z-batch-job-queue-priority-is-never-applied-a.md.

=== Cause 1 of 1: the ECS_MANAGED_INSTANCES compute-environment/queue estate and the platform-capability gate on SubmitJob never produce the scenario's observables ===

AWS: Smithy (com.amazonaws.batch#AWSBatchV20160810): `CRType` = [EC2, SPOT, FARGATE, FARGATE_SPOT, ECS_MANAGED_INSTANCES]; `PlatformCapability` = [EC2, FARGATE, MANAGED_INSTANCES]; `SubmitJob` POST /v1/submitjob -> {jobArn, jobName, jobId}, errors ClientException (client, httpError 400) / ServerException (500); `DescribeJobs` POST /v1/describejobs -> jobs: JobDetailList; `JobStatus` = [SUBMITTED, PENDING, RUNNABLE, STARTING, RUNNING, SUCCEEDED, FAILED]. Documented behavior under test (AWS Batch user guide, ECS-managed-instances job definitions): a MANAGED compute environment whose computeResources.type is ECS_MANAGED_INSTANCES settles status VALID with a backing ecsClusterArn, a queue ordering only that environment settles status VALID, and a `container` job definition registered WITHOUT platformCapabilities (that is, the EC2 default — DescribeJobDefinitions reports no platformCapabilities member for it) submitted to that queue is REFUSED, 400, error code `ClientException`, message exactly "Job Queue is attached to Compute Environment that can not run Jobs with capability EC2." — fixed text with no variable part. The refusal holds identically with and without containerOverrides, and whether the environment is ENABLED or DISABLED (the capability check precedes placement), and it creates nothing: ListJobs on the queue reports no such job, no EC2 instance appears in the environment's subnet and no ECS container instance registers in its cluster. A definition carrying platformCapabilities [MANAGED_INSTANCES] with ecsProperties.taskProperties on the SAME queue is ACCEPTED: SubmitJob returns a UUID-shaped jobId, DescribeJobs reports its jobQueue/jobDefinition and platformCapabilities [MANAGED_INSTANCES], and after TerminateJob it reads FAILED.

Emulator: none of that is gradeable. The check never reaches its first assertion on the refusal — the run is terminated at the harness budget — so the emulator does not, inside a timescale a client can wait on, produce the chain of observables the scenario needs: an ECS_MANAGED_INSTANCES compute environment that settles VALID with an ecsClusterArn, a queue on it that settles VALID, the ClientException/400 capability refusal of the EC2 definition, the absence of any created job/instance/container-instance after the refusal, and the acceptance of the MANAGED_INSTANCES ecsProperties definition. Hypothesis (stated neither by the model nor by a recording): the stall is in the ECS_MANAGED_INSTANCES compute-environment lifecycle (status never settling out of CREATING, or the queue never following it to VALID) rather than in a single refusal — the same emulator is already reported as leaving Batch control-plane/job state machines unsettled by 20261206T004514Z and 20261229T084656Z. Note for the fixer: this check also holds an unconditional ~120 s no-launch observation window, so the timeout alone does not localise the stall; after the estate settles, re-replay this check to grade the refusal itself.

Why: a client that adopts ECS managed instances relies on Batch rejecting, at submit time and with a specific message, work whose definition cannot run on that capability — that is how a deploy pipeline catches a mis-tagged job definition before it silently queues forever. Against this emulator the submit neither succeeds nor is refused on any timescale a client can wait on, so a caller cannot distinguish "rejected for capability" from "accepted and waiting", and the whole managed-instances onboarding path is unusable.

Fix: the ECS_MANAGED_INSTANCES compute-environment lifecycle (CreateComputeEnvironment status transitions to VALID plus the backing ECS cluster) and the job-queue status that follows it, together with the platform-capability pre-flight in the SubmitJob handler that must refuse a definition whose capability the queue's compute environments cannot run with ClientException/400 and the exact sentence above, before any job record is created.

Traces: behavioral check batch.submit-ec2-job-definition-to-ecs-managed-instances-queue-rejected.

## Evidence
Behavioral suite simparity-behavioral-aws-v1: 358/375 passed (95.5%); service heading `### batch` 305/309 (99%), 4 failed — three OWNED by existing issues, this one marked neither ALREADY FILED nor OWNED. The emulator was up and serving (the other 305 batch checks reached verdicts).

  [mismatch] batch.submit-ec2-job-definition-to-ecs-managed-instances-queue-rejected
  Error: Check timed out after 60.0s

Expected (AWS), from the check body — no assertion was reached, so there is no per-field actual:
  - CreateComputeEnvironment(type=MANAGED, computeResources.type=ECS_MANAGED_INSTANCES, maxvCpus=4, managedInstancesProvider{infrastructureRoleArn, instanceLaunchTemplate{ec2InstanceProfileArn, networkConfiguration{subnets, securityGroups}}}) settles status VALID and reports an ecsClusterArn;
  - CreateJobQueue ordering only that environment returns a jobQueueArn matching arn:aws:batch:<region>:<account>:job-queue/<name> and settles status VALID;
  - DescribeJobDefinitions of the definition registered without platformCapabilities reports NO platformCapabilities member;
  - SubmitJob of that definition to that queue (bare, and again with containerOverrides.command) is refused with (code, message, HTTP status) == ("ClientException", "Job Queue is attached to Compute Environment that can not run Jobs with capability EC2.", 400) — fixed text, no variable part;
  - after the refusals: ListJobs(jobQueue, filters JOB_NAME=<prefix>*) == [], no EC2 instance in pending/running state in the environment's subnet, ListContainerInstances(cluster) == [];
  - after UpdateComputeEnvironment(state='DISABLED') settles (status VALID, state DISABLED), the same SubmitJob is refused with the identical (ClientException, same sentence, 400);
  - SubmitJob of a definition with platformCapabilities ['MANAGED_INSTANCES'] and ecsProperties.taskProperties is ACCEPTED with a UUID-shaped jobId; DescribeJobs reports its jobQueue == the queue ARN, jobDefinition == the definition ARN and platformCapabilities == ['MANAGED_INSTANCES']; after TerminateJob it reads FAILED and still no container instance registered.
  Actual: the check process is killed at the harness budget before the first of those assertions, so the emulator produced none of these observables within it.

The 60 s figure is this run's harness budget and the maxvCpus/vCPU/subnet values are the check's inputs; the requirement is that the ECS_MANAGED_INSTANCES estate settles at all and that the EC2-capability submit is refused with that status, code and sentence while creating nothing.

## Steps to Reproduce
1. Create a VPC with one subnet and a security group, an EC2 instance profile + node role, and a Batch infrastructure role (IAM), and an ECR repository for the job image.
2. CreateComputeEnvironment: type MANAGED, state ENABLED, computeResources {type: ECS_MANAGED_INSTANCES, maxvCpus: 4, managedInstancesProvider{infrastructureRoleArn, instanceLaunchTemplate{ec2InstanceProfileArn, networkConfiguration{subnets:[<subnet>], securityGroups:[<sg>]}}}}. Poll DescribeComputeEnvironments until status is VALID or INVALID — in AWS it reaches VALID with an ecsClusterArn; against the emulator this poll does not converge inside the run budget.
3. CreateJobQueue (state ENABLED, priority 1) ordering only that environment; poll DescribeJobQueues until status VALID.
4. RegisterJobDefinition type `container` with NO platformCapabilities, containerProperties {image: <ecr image>, command: [echo, ok], resourceRequirements VCPU 1 / MEMORY 512}. DescribeJobDefinitions must report no platformCapabilities member.
5. SubmitJob that definition to that queue, once bare and once with containerOverrides.command. AWS refuses both: HTTP 400, Error.Code `ClientException`, Error.Message "Job Queue is attached to Compute Environment that can not run Jobs with capability EC2."
6. Confirm nothing was created: ListJobs on the queue filtered by JOB_NAME returns [], DescribeInstances in the subnet returns no pending/running instance, ListContainerInstances on the environment's ECS cluster returns [].
7. UpdateComputeEnvironment(state='DISABLED'), wait for status VALID / state DISABLED, and SubmitJob again — the same ClientException/400 refusal.
8. RegisterJobDefinition with platformCapabilities ['MANAGED_INSTANCES'] and ecsProperties.taskProperties, SubmitJob it to the same queue: accepted, DescribeJobs reports platformCapabilities ['MANAGED_INSTANCES'], and TerminateJob leaves it FAILED with no container instance ever registered.
Against the emulator the run is killed by the check budget before step 5 can be graded.
