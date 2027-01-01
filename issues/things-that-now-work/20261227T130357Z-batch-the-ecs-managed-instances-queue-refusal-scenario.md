Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch.submit-ec2-job-definition-to-ecs-managed-instances-queue-rejected
Issue-Shape-Id: com.amazonaws.batch#AWSBatchV20160810
Issue-Key: batch.submit-ec2-job-definition-to-ecs-managed-instances-queue-rejected|run#34|Timeout|time.sleep(pause)
Issue-Finder-Service: com.amazonaws.batch#AWSBatchV20160810
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810
Issue-Commit: 24404eff6b9d7f7021b62ac29e478bf65614c1c9

# batch: the ECS_MANAGED_INSTANCES queue refusal scenario reaches no verdict — SubmitJob of an EC2 job definition is never graded inside the check budget

> _Note: this issue was identified against the code base at commit `24404eff6b9d7f7021b62ac29e478bf65614c1c9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Cause 1 of 1: a job queue served only by an ECS_MANAGED_INSTANCES compute environment never produces the documented platform-capability refusal for SubmitJob, because the scenario never reaches that call's verdict inside the check's budget.

AWS: a job queue whose only compute environment has computeResources.type = ECS_MANAGED_INSTANCES refuses SubmitJob of a container job definition registered WITHOUT platformCapabilities (the default EC2 capability) with HTTP 400 and error code ClientException, message "Job Queue is attached to Compute Environment that can not run Jobs with capability EC2." — that sentence is entirely fixed text, it carries no values from the request or from state. The refusal is unconditional on containerOverrides (bare submission and a submission carrying containerOverrides.command are both refused identically) and still applies when the compute environment has been moved to state DISABLED. Smithy: SubmitJob errors are ClientException (errorKind client, httpError 400) and ServerException (500); SubmitJob input carries jobQueue/jobDefinition/jobName as required. The same queue ACCEPTS a definition registered with platformCapabilities=["MANAGED_INSTANCES"] and ecsProperties, returning a UUID jobId, and DescribeJobs then reports platformCapabilities=["MANAGED_INSTANCES"] for it. Reference: https://docs.aws.amazon.com/batch/latest/userguide/ecs-managed-instances-job-definitions.html (remaining details: recorded behavior only).

Emulator: the check is killed at its 60s budget having reached no verdict at all — neither the refusal (code/message/status), the "no job, no EC2 instance, no ECS container instance was created" negative space, nor the accepted MANAGED_INSTANCES control job is ever observed. Everything the refusal depends on is served by the emulator and must settle first: CreateComputeEnvironment with computeResources.type=ECS_MANAGED_INSTANCES (managedInstancesProvider.infrastructureRoleArn + instanceLaunchTemplate) settling to status VALID and publishing ecsClusterArn, and CreateJobQueue settling to status VALID over that environment. The replay shows that prelude plus the refusal never completing, so the environment/queue settle path is the first place to look.

Why: a client that relies on Batch rejecting an EC2-capability job definition on an ECS Managed Instances queue gets no answer in bounded time instead of a deterministic 400 ClientException; anything that polls an ECS_MANAGED_INSTANCES compute environment or its queue to VALID before submitting hangs rather than proceeding, and a caller cannot distinguish "refused" from "accepted and silently queued".

Fix: the CreateComputeEnvironment/DescribeComputeEnvironments state machine for computeResources.type=ECS_MANAGED_INSTANCES (settle CREATING -> VALID, publish the backing ecsClusterArn) and the CreateJobQueue settle path, plus the SubmitJob handler's compatibility gate that compares the job definition's platformCapabilities against the capabilities of the compute environments behind the named queue and emits the ClientException above.

Traces: batch.submit-ec2-job-definition-to-ecs-managed-instances-queue-rejected (verdict: mismatch, "Check timed out after 60.0s").

## Evidence
Expected (AWS): SubmitJob(jobQueue=<ECS_MANAGED_INSTANCES queue>, jobDefinition=<container definition with no platformCapabilities>) -> HTTP 400, Error.Code "ClientException", Error.Message "Job Queue is attached to Compute Environment that can not run Jobs with capability EC2." for the bare submission, for the submission with containerOverrides, and again after the environment is set to DISABLED; no job appears in ListJobs, no EC2 instance appears in the environment's subnet and no ECS container instance appears in the backing cluster. A MANAGED_INSTANCES/ecsProperties definition on the same queue is accepted with a UUID jobId and DescribeJobs reports platformCapabilities=["MANAGED_INSTANCES"].
Actual (emulator): no verdict — the check's process reached its 60s budget and was killed before any of the above was observed; replay reports "[mismatch] batch.submit-ec2-job-definition-to-ecs-managed-instances-queue-rejected / Error: Check timed out after 60.0s". The scenario's prelude (CE VALID + ecsClusterArn, job queue VALID) and the refusal itself are all served by the emulator.

## Steps to Reproduce
1. CreateComputeEnvironment: type=MANAGED, state=ENABLED, computeResources={type: ECS_MANAGED_INSTANCES, maxvCpus: 4, managedInstancesProvider: {infrastructureRoleArn, instanceLaunchTemplate: {ec2InstanceProfileArn, networkConfiguration: {subnets, securityGroups}}}}; poll DescribeComputeEnvironments until status is VALID or INVALID and read ecsClusterArn.
2. CreateJobQueue over that environment (priority 1, state ENABLED); poll DescribeJobQueues until status VALID.
3. RegisterJobDefinition type=container with containerProperties (image, command, resourceRequirements VCPU=1/MEMORY=512) and NO platformCapabilities.
4. SubmitJob to the queue with that definition, once bare and once with containerOverrides.command — expect HTTP 400 ClientException "Job Queue is attached to Compute Environment that can not run Jobs with capability EC2." both times.
5. UpdateComputeEnvironment state=DISABLED, wait for VALID/DISABLED, SubmitJob again — same refusal.
6. Register a definition with platformCapabilities=["MANAGED_INSTANCES"] and ecsProperties and SubmitJob it to the same queue — expect acceptance with a UUID jobId.
Replay: run_behavioral_suite and re-run check batch.submit-ec2-job-definition-to-ecs-managed-instances-queue-rejected.
