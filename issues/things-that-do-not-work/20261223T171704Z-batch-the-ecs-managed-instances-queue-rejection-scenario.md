Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch.submit-ec2-job-definition-to-ecs-managed-instances-queue-rejected
Issue-Shape-Id: com.amazonaws.batch#AWSBatchV20160810
Issue-Key: batch.submit-ec2-job-definition-to-ecs-managed-instances-queue-rejected|run#34|Timeout|time.sleep(pause)
Issue-Finder-Service: com.amazonaws.batch#AWSBatchV20160810
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810
Issue-Commit: 396c96947aa3576486f255fcb90199ecd105118a

# batch: the ECS_MANAGED_INSTANCES queue rejection scenario reaches no verdict — SubmitJob of an EC2 job definition is never graded inside the check budget

> _Note: this issue was identified against the code base at commit `396c96947aa3576486f255fcb90199ecd105118a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Cause 1 of 1: a job queue served only by an ECS_MANAGED_INSTANCES compute environment does not produce an observable, in-budget refusal for a job definition that carries no MANAGED_INSTANCES platform capability, and the whole scenario (refusal, no-job/no-instance negative space, accepted MANAGED_INSTANCES control job) never reaches a verdict — the check is killed at its 60s budget with no assertion result at all.

AWS: Smithy (com-amazonaws-batch-awsbatchv20160810) — SubmitJob POST /v1/submitjob, required input members jobName/jobQueue/jobDefinition, modeled errors ClientException (@error client, httpError 400) and ServerException (500). Recorded behavior: SubmitJob of a `container`-type job definition registered WITHOUT platformCapabilities, against a job queue whose only computeEnvironmentOrder entry is a MANAGED compute environment of computeResources.type ECS_MANAGED_INSTANCES, is refused with HTTP 400, error code `ClientException`, and the message `Job Queue is attached to Compute Environment that can not run Jobs with capability EC2.` That sentence is entirely FIXED text — it interpolates nothing from the request or from state; the only request-derived parts of the exchange are the queue and definition identifiers, which do not appear in the message. The refusal is identical with and without `containerOverrides`, and identical whether the compute environment is ENABLED or DISABLED. The refusal must create no job (ListJobs with a JOB_NAME filter over the submitted names stays empty), launch no EC2 instance in the environment's subnet, and register no ECS container instance in the environment's backing cluster. A job definition registered with platformCapabilities=["MANAGED_INSTANCES"] and ecsProperties.taskProperties on the SAME queue is ACCEPTED, returns a UUID-shaped jobId, and DescribeJobs reports that job with jobQueue/jobDefinition equal to the submitted ARNs and platformCapabilities == ["MANAGED_INSTANCES"].

Emulator: the replay produced no verdict for any of the above. The check's process was killed at the 60s budget ("Check timed out after 60.0s"), so neither the two refusal assertions, nor the negative-space window, nor the DISABLED-environment refusal, nor the accepted MANAGED_INSTANCES control job were ever graded. Nothing in the run shows the refusal being served, and nothing shows the ECS_MANAGED_INSTANCES environment reaching VALID and its queue reaching VALID fast enough for the body to proceed. Hypothesis: the scenario stalls before its first assertion because the MANAGED/ECS_MANAGED_INSTANCES compute environment and/or its job queue never settle to VALID promptly, so every subsequent poll in the body runs against resources that never become usable; the check's own fixed no-launch observation window also contributes wall-clock to the kill.

Why: a client that submits an EC2-capability job definition to an ECS Managed Instances queue gets no answer it can rely on. If the emulator accepts the submission it hands back a jobId for a job AWS refuses outright, so a caller's error path is never exercised and the caller believes work is queued that AWS would never have taken; if it instead never settles the environment, a caller's create-then-submit sequence hangs forever rather than erroring. Either way the ECS Managed Instances capability gate — the one thing that keeps EC2-shaped work off a Managed Instances queue — is unverifiable, and so is the companion guarantee that a refused submission leaves no job, no instance and no container instance behind.

Fix: the SubmitJob handler's queue/definition capability compatibility check (it must resolve the queue's computeEnvironmentOrder, read each environment's computeResources.type, and refuse ClientException/400 with Batch's fixed sentence when the definition's platformCapabilities do not include MANAGED_INSTANCES for an ECS_MANAGED_INSTANCES-only queue), plus the compute-environment and job-queue state machines that must take a MANAGED ECS_MANAGED_INSTANCES environment and its queue to VALID so the scenario can run at all.

Traces: behavioral check batch.submit-ec2-job-definition-to-ecs-managed-instances-queue-rejected (verdict mismatch, killed at the 60s budget). Related open issues that do NOT cover this operation: 20261217T054511Z-batch-6-causes-canceljob-stops-a-running-job.md and 20261222T043149Z-batch-4-causes-an-eks-compute-environment-reports.md cover other Batch causes; 20261217T010516Z-ecs-iam-ecs-ignores-iam-authorization-mis-reports-managed-instances.md is an ECS-side managed-instances capacity-provider issue, not Batch's SubmitJob capability gate.

## Evidence
Expected (AWS): SubmitJob(jobQueue=<ECS_MANAGED_INSTANCES-only queue>, jobDefinition=<container definition with no platformCapabilities>) -> HTTP 400, Error.Code = "ClientException", Error.Message = "Job Queue is attached to Compute Environment that can not run Jobs with capability EC2." (fixed text, no interpolation), with and without containerOverrides, and also while the environment is DISABLED. No job is created (ListJobs JOB_NAME filter empty), no instance appears in the environment's subnet, no ECS container instance registers. SubmitJob of a platformCapabilities=["MANAGED_INSTANCES"] ecsProperties definition on the same queue -> 200 with a UUID jobId; DescribeJobs reports platformCapabilities == ["MANAGED_INSTANCES"].

Actual (emulator): no verdict at all. Replay reports `[mismatch] batch.submit-ec2-job-definition-to-ecs-managed-instances-queue-rejected` / `Error: Check timed out after 60.0s` — the process was killed before any of the refusal, negative-space or control-job assertions executed. The error code, HTTP status and message the emulator serves for this submission are therefore unobserved, as is whether a refused submission leaves residue.

## Steps to Reproduce
1. Create a VPC subnet and an ingress-free security group; create an EC2 instance profile with the ECS container-agent actions and an ecs.amazonaws.com infrastructure role with the EC2 fleet/launch-template actions and iam:PassRole on the node role.
2. CreateComputeEnvironment: type=MANAGED, state=ENABLED, computeResources={type: "ECS_MANAGED_INSTANCES", maxvCpus: 4, managedInstancesProvider: {infrastructureRoleArn, instanceLaunchTemplate: {ec2InstanceProfileArn, networkConfiguration: {subnets, securityGroups}}}}. Poll DescribeComputeEnvironments until status is VALID.
3. CreateJobQueue with that environment as the only computeEnvironmentOrder entry; poll DescribeJobQueues until status VALID.
4. RegisterJobDefinition type=container with containerProperties (image, command, resourceRequirements VCPU=1/MEMORY=512) and NO platformCapabilities. DescribeJobDefinitions must read it back without a platformCapabilities member.
5. SubmitJob(jobQueue, jobDefinition=<that ARN>, jobName=...) — once bare, once with containerOverrides={command: [...]}. Each must raise ClientException with HTTP 400 and the message "Job Queue is attached to Compute Environment that can not run Jobs with capability EC2."
6. Confirm ListJobs (filter JOB_NAME=<prefix>*) is empty, DescribeInstances filtered to the subnet shows no pending/running instance, and ListContainerInstances on the environment's ecsClusterArn is empty.
7. UpdateComputeEnvironment state=DISABLED, wait VALID/DISABLED, and repeat the SubmitJob — same 400 ClientException and message.
8. RegisterJobDefinition with platformCapabilities=["MANAGED_INSTANCES"] and ecsProperties.taskProperties, SubmitJob it on the same queue: it must be accepted with a UUID jobId and DescribeJobs must report platformCapabilities == ["MANAGED_INSTANCES"].
