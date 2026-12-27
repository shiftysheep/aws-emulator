Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch.cancel-running-job-requires-terminate batch.concurrent-consumable-resource-allocation-enforces-capacity batch.container-insights-disabled-by-update-reaches-the-ecs-cluster batch.fargate-compute-environment-stores-image-type-past-model-length batch.eks-compute-environment-defaults-to-al2023-image-and-activates-access-entry batch.jq-service-queue-rejects-compute-environment-order
Issue-Shape-Id: com.amazonaws.batch#AWSBatchV20160810
Issue-Key: batch.cancel-running-job-requires-terminate|run#11|AssertionError|assert status == "RUNNING", f"CancelJob must not affect a RUNNING job, but status became {status}"
Issue-Key: batch.concurrent-consumable-resource-allocation-enforces-capacity|run#24|AssertionError|assert (status_a in running_statuses) != (status_b in running_statuses), (
Issue-Key: batch.container-insights-disabled-by-update-reaches-the-ecs-cluster|_until#15|AssertionError|raise AssertionError(f"{what} never held; last read {last!r}")
Issue-Key: batch|CreateComputeEnvironment|ClientException
Issue-Key: batch.eks-compute-environment-defaults-to-al2023-image-and-activates-access-entry|run#26|AssertionError|assert access == {"desiredState": "DISABLED", "status": "INACTIVE"}, (
Issue-Finder-Service: com.amazonaws.batch#AWSBatchV20160810
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810
Issue-Commit: 835d9048498e92936632bb4d757b2c108fae73b2

# batch: 6 causes — CancelJob stops a RUNNING job, consumable capacity is not enforced, containerInsights never reaches the cluster, a Fargate imageType past 256 chars is refused, accessEntry.status is never reported, and the service-queue scenario reaches no verdict

> _Note: this issue was identified against the code base at commit `835d9048498e92936632bb4d757b2c108fae73b2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CancelJob, SubmitJob, CreateComputeEnvironment, UpdateComputeEnvironment, DescribeComputeEnvironments, CreateJobQueue

## Description
Six net-new root causes in the Batch job runtime and compute-environment projection, all in the `batch` service, separate from the refusal-contract bundle filed alongside this one.

Cause 1 of 6: CancelJob stops a job that has already reached RUNNING.
AWS: CancelJob (Smithy: input jobId required, reason required; errors ClientException 400 / ServerException 500) only affects jobs that have not started — a job in SUBMITTED/PENDING/RUNNABLE/STARTING. The recording shows a RUNNING job unaffected by CancelJob: it stays RUNNING and runs to its own completion; only TerminateJob stops it. (Positive control in the same recording: CancelJob on a job held in RUNNABLE does move it to FAILED.)
Emulator: CancelJob on a RUNNING job changes the job's state — the job's status became SUCCEEDED right after the cancel instead of staying RUNNING for the rest of its program.
Why: a client calling CancelJob defensively silently ends work AWS would have kept running, and the CancelJob/TerminateJob distinction every Batch operator relies on does not exist.
Fix: CancelJob's handler/job-state machine — restrict the transition to pre-STARTING states.
Traces: batch.cancel-running-job-requires-terminate

Cause 2 of 6: a consumable resource's quantity does not gate concurrent placement.
AWS: two jobs that each claim more units of a fixed-quantity consumable resource than remain are admitted one at a time — the in-use quantity never exceeds the total, and the second job stays RUNNABLE until the first releases its unit.
Emulator: both jobs progress past RUNNABLE concurrently (one SUCCEEDED while the other was already RUNNING), so the resource's totalQuantity bounds nothing.
Why: a client using consumable resources as a concurrency limit (license seats, external-system slots) gets over-subscription with no error. The fixed issues 20261212T025335Z-batch-job-placement-is-not-gated-on-consumable.md and 20261204T204046Z-batch-a-consumable-resource-s-totalquantity-does-not.md claimed this behavior; the concurrent two-job case still diverges.
Fix: the scheduler/placement state that reserves consumableResourceProperties quantities before admitting a job.
Traces: batch.concurrent-consumable-resource-allocation-enforces-capacity

Cause 3 of 6: ecsSettings.containerInsights is never applied to the compute environment's ECS cluster.
AWS: Smithy EcsSettings.containerInsights (ENABLED | ENHANCED | DISABLED) on CreateComputeEnvironment/UpdateComputeEnvironment sets the CloudWatch Container Insights setting on the ECS cluster Batch runs for that environment — a cluster created with ENABLED reads containerInsights `enabled` in ECS, and an UpdateComputeEnvironment to DISABLED turns it off.
Emulator: the cluster's containerInsights setting reads `disabled` from creation and never becomes `enabled`, so the setting never reaches ECS at all.
Why: a client cannot verify (or turn off) Container Insights for its Batch environments; the ECS-side projection of a Batch setting is simply absent.
Fix: CreateComputeEnvironment/UpdateComputeEnvironment's ecsSettings handling and the ECS cluster state it writes.
Traces: batch.container-insights-disabled-by-update-reaches-the-ecs-cluster

Cause 4 of 6: a Fargate ec2Configuration.imageType longer than the modelled maximum is refused instead of stored.
AWS: Smithy Ec2Configuration.imageType declares @length min 1 max 256, but the recording shows CreateComputeEnvironment on a FARGATE environment ACCEPTING ec2Configuration entries whose imageType is 256 and 257 characters long, settling VALID and reading both values back verbatim from DescribeComputeEnvironments — the service does not enforce that bound here.
Emulator: refuses the create with HTTP 400 ClientException `1 validation error detected: Value '<value>' at 'computeResources.ec2Configuration.2.member.imageType' failed to satisfy constraint: Member must have length less than or equal to 256` (fixed text, with the echoed value and the member path from the request).
Why: a request AWS accepts is rejected, so the environment is never created and nothing can be read back.
Fix: CreateComputeEnvironment's validation of computeResources.ec2Configuration[].imageType (drop the length enforcement for this member).
Traces: batch.fargate-compute-environment-stores-image-type-past-model-length

Cause 5 of 6: eksConfiguration.accessEntry is reported without its `status`, and an update to ENABLED never becomes ACTIVE.
AWS: Smithy EksConfiguration.accessEntry doc — in a DescribeComputeEnvironments response `desiredState` is the value Batch recorded and `status` is the observed state of the access entry on the cluster. For an environment created with desiredState DISABLED the response carries both members (`desiredState: DISABLED`, `status: INACTIVE`) and the cluster holds no access entry for Batch's service-linked role; after UpdateComputeEnvironment sets desiredState ENABLED the environment reports `status: ACTIVE` and the entry appears on the cluster.
Emulator: DescribeComputeEnvironments returns `accessEntry: {'desiredState': 'DISABLED'}` with no `status` member at all, so the observed state is never reported and the ENABLED transition can never be seen.
Why: a client cannot tell whether the access entry Batch manages actually exists on the cluster; the member it polls is absent.
Fix: the DescribeComputeEnvironments serializer/state for eksConfiguration.accessEntry.status and the update path that drives it. (The open issue 20261217T004949Z-batch-eks-createcomputeenvironment-validates-nothing-about-its-eksconfiguration.md covers the eksConfiguration VALIDATION gaps for the `batch__eks` checks; this reporting gap under `batch` is not in it.)
Traces: batch.eks-compute-environment-defaults-to-al2023-image-and-activates-access-entry

Cause 6 of 6: the SAGEMAKER_TRAINING service-queue rejection scenario reaches no verdict — the run never completes.
AWS: a job queue of type SAGEMAKER_TRAINING is defined by serviceEnvironmentOrder (Smithy CreateJobQueue input: computeEnvironmentOrder | serviceEnvironmentOrder | jobQueueType), and CreateJobQueue naming computeEnvironmentOrder for such a queue is refused; the recorded run reaches that verdict and tears down inside its budget.
Emulator: the check's process outlived its 60 s budget and was killed before any verdict — the create/settle/teardown sequence it drives never completes against the emulator, so this contract is ungradeable. The open issue 20261216T173305Z-batch-createjobqueue-accepts-a-sagemaker-training-job-queue.md describes the earlier mismatch (the queue being accepted); the check now reaches no verdict at all, which that issue does not cover.
Why: a client scripting service-queue creation gets neither the refusal nor a settled queue in bounded time.
Fix: CreateJobQueue's jobQueueType/serviceEnvironmentOrder validation and the queue state machine's settle timing.
Traces: batch.jq-service-queue-rejects-compute-environment-order

## Evidence
Replay output, one line per cause:
1. AssertionError: CancelJob must not affect a RUNNING job, but status became SUCCEEDED.
2. AssertionError: exactly one job should have progressed past RUNNABLE, got a=SUCCEEDED b=RUNNING.
3. AssertionError: Container Insights enabled on the environment's cluster never held; last read 'disabled'.
4. botocore.errorfactory.ClientException: An error occurred (ClientException) when calling the CreateComputeEnvironment operation: 1 validation error detected: Value 'BBBB...' at 'computeResources.ec2Configuration.2.member.imageType' failed to satisfy constraint: Member must have length less than or equal to 256 — where the recording accepts the 256- and 257-character values and reads both back.
5. AssertionError: accessEntry was {'desiredState': 'DISABLED'}, expected desiredState DISABLED and status INACTIVE.
6. Error: the check timed out: its process outlived its 60s budget and was killed.

## Steps to Reproduce
Replay the checks in trace_ids. (1) Submit a Fargate job that sleeps, wait for RUNNING, call CancelJob and re-read DescribeJobs. (2) Submit two jobs that each claim the only unit of a totalQuantity=1 consumable resource and poll both statuses. (3) Create a compute environment with ecsSettings.containerInsights ENABLED and read the ECS cluster's containerInsights setting. (4) CreateComputeEnvironment with type FARGATE and ec2Configuration entries whose imageType is 256 and 257 characters. (5) Create an EKS compute environment with eksConfiguration.accessEntry.desiredState DISABLED and read DescribeComputeEnvironments, then UpdateComputeEnvironment to ENABLED and poll accessEntry.status. (6) Create a SAGEMAKER_TRAINING job queue naming computeEnvironmentOrder and observe the call plus teardown within the check budget.
