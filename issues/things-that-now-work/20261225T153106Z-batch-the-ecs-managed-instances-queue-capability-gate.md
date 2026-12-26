Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch.submit-ec2-job-definition-to-ecs-managed-instances-queue-rejected
Issue-Shape-Id: com.amazonaws.batch#AWSBatchV20160810
Issue-Key: batch.submit-ec2-job-definition-to-ecs-managed-instances-queue-rejected|run#34|Timeout|time.sleep(pause)
Issue-Finder-Service: com.amazonaws.batch#AWSBatchV20160810
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810
Issue-Commit: d84d26780f19fe3d9119c1a7648116224380adea

# batch: the ECS_MANAGED_INSTANCES queue capability gate still reaches no verdict — SubmitJob of an EC2 job definition is never graded inside the check budget

> _Note: this issue was identified against the code base at commit `d84d26780f19fe3d9119c1a7648116224380adea`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Cause 1 of 1: a job queue served only by a MANAGED compute environment of computeResources.type ECS_MANAGED_INSTANCES still produces no observable, in-budget refusal for a job definition that carries no MANAGED_INSTANCES platform capability, and the whole scenario (the two refusals, the no-job/no-instance negative space, the refusal while the environment is DISABLED, and the accepted MANAGED_INSTANCES control job) reaches no verdict at all: the check is killed at its 60s budget. Failing check: batch.submit-ec2-job-definition-to-ecs-managed-instances-queue-rejected.

NOTE ON PRIOR WORK: the resolved issue 20261223T171704Z-batch-the-ecs-managed-instances-queue-rejection-scenario.md claimed exactly this scenario and is marked fixed, yet the check still reaches no verdict in this replay. This is not a refusal of the call (nothing was answered at all), so it is reported here as the same scenario still ungraded rather than as a newly discovered behavior.

AWS: Smithy (com-amazonaws-batch-awsbatchv20160810) — SubmitJob POST /v1/submitjob, required input jobName/jobQueue/jobDefinition, modeled errors ClientException (@error client, httpError 400) and ServerException (500); DescribeJobs POST /v1/describejobs; ListJobs POST /v1/listjobs (paginated on nextToken/jobSummaryList); JobStatus enum = SUBMITTED, PENDING, RUNNABLE, STARTING, RUNNING, SUCCEEDED, FAILED. The capability gate itself is recorded behavior only: SubmitJob of a container-type definition registered WITHOUT platformCapabilities, against a queue whose only computeEnvironmentOrder entry is an ECS_MANAGED_INSTANCES environment, is refused with HTTP 400, Error.Code "ClientException" and the message "Job Queue is attached to Compute Environment that can not run Jobs with capability EC2." That sentence is entirely FIXED text — it interpolates nothing from the request or from state; the queue and definition identifiers of the request never appear in it. The refusal is the same with and without containerOverrides and the same whether the environment is ENABLED or DISABLED, it creates no job (ListJobs with a JOB_NAME filter over the submitted names stays empty), launches no EC2 instance in the environment's subnet and registers no ECS container instance in the environment's backing cluster. A definition registered with platformCapabilities=["MANAGED_INSTANCES"] and ecsProperties.taskProperties on the SAME queue is accepted, returns a UUID-shaped jobId, and DescribeJobs reports it with jobQueue/jobDefinition equal to the submitted ARNs and platformCapabilities == ["MANAGED_INSTANCES"].

Emulator: no verdict for any of the above. The replay reports the check as a mismatch whose process was killed at the 60s budget, so neither refusal assertion, nor the negative-space window, nor the DISABLED-environment refusal, nor the control job was ever graded. Nothing in the run shows the refusal being served, and nothing shows the MANAGED/ECS_MANAGED_INSTANCES compute environment and its job queue settling to VALID in time for the body to proceed. Hypothesis: the body stalls before its first assertion because the ECS_MANAGED_INSTANCES environment and/or its queue never settle to VALID promptly, so every subsequent poll runs against resources that never become usable.

Why: a client that submits an EC2-capability job definition to an ECS Managed Instances queue gets no answer it can rely on. If the emulator accepts it, the caller receives a jobId for work AWS would have refused outright and its error path is never exercised; if the environment simply never settles, a create-then-submit sequence hangs instead of erroring. Either way the Managed Instances capability gate — the one thing that keeps EC2-shaped work off such a queue — is unverifiable, as is the companion guarantee that a refused submission leaves no job, no instance and no container instance behind.

Fix: the SubmitJob handler's queue/definition capability compatibility check (resolve the queue's computeEnvironmentOrder, read each environment's computeResources.type, refuse ClientException/400 with Batch's fixed sentence when the definition's platformCapabilities do not include MANAGED_INSTANCES for an ECS_MANAGED_INSTANCES-only queue) plus the compute-environment and job-queue state machines that must take a MANAGED ECS_MANAGED_INSTANCES environment and its queue to VALID so the scenario can run at all.

Traces: behavioral check batch.submit-ec2-job-definition-to-ecs-managed-instances-queue-rejected (verdict mismatch, killed at the 60s budget). Related open issues that do NOT cover this operation: 20261217T054511Z-batch-6-causes-canceljob-stops-a-running-job.md and 20261222T043149Z-batch-4-causes-an-eks-compute-environment-reports.md carry other Batch causes; 20261217T010516Z-ecs-iam-ecs-ignores-iam-authorization-mis-reports-managed-instances.md is an ECS-side capacity-provider issue, not Batch's SubmitJob capability gate.

## Evidence
Expected (AWS): SubmitJob(jobQueue=<ECS_MANAGED_INSTANCES-only queue>, jobDefinition=<container definition with no platformCapabilities>) -> HTTP 400, Error.Code = "ClientException", Error.Message = "Job Queue is attached to Compute Environment that can not run Jobs with capability EC2." (fixed text, no interpolation), identically with and without containerOverrides and while the environment is DISABLED; no job created (ListJobs JOB_NAME filter empty), no instance in the environment's subnet, no ECS container instance in its cluster. SubmitJob of a platformCapabilities=["MANAGED_INSTANCES"] ecsProperties definition on the same queue -> 200 with a UUID jobId, and DescribeJobs reports platformCapabilities == ["MANAGED_INSTANCES"].

Actual (emulator): no verdict at all. Replay reports `[mismatch] batch.submit-ec2-job-definition-to-ecs-managed-instances-queue-rejected` with `Error: Check timed out after 60.0s` — the process was killed before any refusal, negative-space or control-job assertion executed. The HTTP status, error code and message the emulator serves for this submission remain unobserved, as does whether a refused submission leaves residue.

## Steps to Reproduce
1. Create a subnet and an ingress-free security group in a VPC; create an EC2 instance profile holding the ECS container-agent actions and an ecs.amazonaws.com infrastructure role with the EC2 fleet/launch-template actions plus iam:PassRole on the node role.
2. CreateComputeEnvironment: type=MANAGED, state=ENABLED, computeResources={type: "ECS_MANAGED_INSTANCES", maxvCpus: 4, managedInstancesProvider: {infrastructureRoleArn, instanceLaunchTemplate: {ec2InstanceProfileArn, networkConfiguration: {subnets, securityGroups}}}}. Poll DescribeComputeEnvironments until status is VALID.
3. CreateJobQueue with that environment as the only computeEnvironmentOrder entry; poll DescribeJobQueues until status VALID.
4. RegisterJobDefinition type=container with containerProperties (image, command, resourceRequirements VCPU=1/MEMORY=512) and NO platformCapabilities; DescribeJobDefinitions must read it back with no platformCapabilities member.
5. SubmitJob(jobQueue, jobDefinition=<that ARN>, jobName=...) once bare and once with containerOverrides={command:[...]}: each must raise ClientException, HTTP 400, message "Job Queue is attached to Compute Environment that can not run Jobs with capability EC2."
6. Confirm ListJobs (filter JOB_NAME=<prefix>*) is empty, DescribeInstances filtered to the subnet shows no pending/running instance, and ListContainerInstances on the environment's ecsClusterArn is empty.
7. UpdateComputeEnvironment state=DISABLED, wait for VALID/DISABLED, repeat the SubmitJob: same 400 ClientException and message.
8. RegisterJobDefinition with platformCapabilities=["MANAGED_INSTANCES"] and ecsProperties.taskProperties and SubmitJob it on the same queue: accepted with a UUID jobId, DescribeJobs reports platformCapabilities == ["MANAGED_INSTANCES"].
Each of steps 2-8 must complete inside the check's budget; today the replay is killed at 60s before step 5 is graded.
