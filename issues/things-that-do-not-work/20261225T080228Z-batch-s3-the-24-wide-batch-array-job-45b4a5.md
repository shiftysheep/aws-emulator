Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
Issue-Finder-Service: com.amazonaws.batch#AWSBatchV20160810
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.s3#AmazonS3
Issue-Commit: 32e7305979138ab33cd7be7567daad3f831932f5

# batch__s3: the 24-wide Batch array job still reaches no verdict — children never settle, so the per-shard S3 writes, the wave draining under maxvCpus and the jobRole out-of-scope PUT denial are never graded

> _Note: this issue was identified against the code base at commit `32e7305979138ab33cd7be7567daad3f831932f5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
One net-new root cause in the batch (+s3/iam) emulator, found by replaying the behavioral suite (simparity-behavioral-aws-v1). The failing check reaches no assertion at all: its process is killed by the 60 s per-check budget, so the entire array-job fan-out and jobRole-scoping contract it exists to grade is unexercised against the emulator.

This check is NOT owned by any open issue — the replay report marks it neither ALREADY FILED nor OWNED. Several open batch__s3 issues describe a similar-looking 24-shard array stall (20261217T035410Z, 20261217T054511Z-batch-s3-the-24-shard-array-job-still.md, 20261217T061836Z, 20261219T071916Z, 20261219T205745Z, 20261220T071055Z, 20261221T021835Z, 20261223T155152Z, 20261223T171704Z, 20261224T151410Z, 20261224T160041Z, 20261224T231527Z) but none of them carries this check's replay key, so this check stays ungraded even after all of them are closed and it must be closed against THIS check.

Cause 1 of 1: an array job's children are never expanded, placed and settled on a timescale a client can wait on, so the per-child S3 writes, the maxvCpus wave draining and the jobRole prefix-scope denial reach no verdict.

AWS: SubmitJob with arrayProperties.size=N creates a parent array job that spawns N child jobs, each advancing through the modeled status ladder and each receiving its own index. Smithy (com.amazonaws.batch#AWSBatchV20160810): SubmitJob POST /v1/submitjob, input {jobName (required), jobQueue (required), jobDefinition (required), arrayProperties, containerOverrides, ...} -> {jobArn, jobName, jobId}; DescribeJobs POST /v1/describejobs -> jobs: JobDetailList; JobStatus = SUBMITTED, PENDING, RUNNABLE, STARTING, RUNNING, SUCCEEDED, FAILED; JobDetail.arrayProperties (ArrayPropertiesDetail) and JobDetail.createdAt documents that "For array child jobs, this is when the child job was spawned by its parent and entered the PENDING state" — i.e. children are real jobs with their own lifecycle. ListJobs POST /v1/listjobs accepts arrayJobId to enumerate them. Concretely, for the behavior under test: all 24 children run (draining in waves bounded by the compute environment's maxvCpus, since JobDetail.statusReason documents MISCONFIGURATION:COMPUTE_ENVIRONMENT_MAX_RESOURCE as the maxvCpus placement gate), each child reads only its own index's input object and writes exactly one output object, leaving exactly 24 correct objects and nothing else; and a job running under a jobRole scoped to s3:PutObject on out/* only is refused AccessDenied by S3 on a PUT outside that prefix while its in-scope PUT succeeds. All of the above is modeled/documented behavior; the concrete job ids, bucket names, shard digests and epoch timestamps a run produces are per-run values and are not part of the requirement.

Emulator: none of the sequence is gradeable. The check is killed with 'the check timed out: its process outlived its 60s budget and was killed' before it reaches its first assertion, so the emulator never produced, inside that budget, the chain of observables the scenario needs: a compute environment and job queue that settle VALID, a parent array job that expands into 24 children, children that are placed and reach terminal statuses, the 24 resulting S3 objects, and the AccessDenied/success pair from the jobRole-scoped probe job. The suite reports no error from any individual API call — the fan-out simply never converges. Hypothesis (not stated by the model or the recording): the stall is in the Batch job placement lifecycle rather than in a single refusal; the same emulator is independently observed to leave a Fargate job's observable status sequence as only ['SUBMITTED','SUCCEEDED'] with no placement at all (behavioral check batch.job-runs-to-succeeded-with-exit-code-and-status-sequence), which would mean no child container ever runs and therefore no S3 object is ever written.

Why: array jobs are the core Batch fan-out primitive — a client submits one job with arrayProperties.size=N and relies on N children each doing the slice of work keyed by its own index, draining within the fleet's vCPU budget. Against this emulator that primitive produces no observable result at all: a poller waiting on the parent's terminal status or on the children enumerated by ListJobs(arrayJobId=...) hangs until its own timeout, and the side effects the fan-out exists for — one object per shard, and nothing else in the bucket — never appear, so a user cannot tell a correct fan-out from one that silently did nothing, nor from one that wrote the wrong shard. The jobRole arm is a security property: a client that scopes a jobRole to a prefix and verifies that an out-of-prefix PUT is refused AccessDenied gets no confirmation either way, so an over-permissive jobRole would pass unnoticed.

Fix: the Batch job-lifecycle state machine and its placement scheduler (the SubmitJob array-job expansion that must spawn arrayProperties.size children into PENDING with their own indexes, and the DescribeJobs/ListJobs state advance that must place them in waves bounded by the compute environment's maxvCpus and settle each one), together with the compute-environment and job-queue status transitions that must settle VALID promptly, the per-child container execution that produces the S3 side effects, and the jobRole credential scoping that must make S3 refuse an out-of-prefix PutObject with AccessDenied while allowing the in-scope one. The fan-out must converge on a timescale a client can wait on, not only eventually.

Traces: behavioral check batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.

## Evidence
Behavioral suite simparity-behavioral-aws-v1: 327/357 passed (91.6%); emulator up and serving (service batch: 282/295 checks reached verdicts; batch__s3: 2/3). bootstrap_signal false; get_bootstrap_status() reports no pending services.

Failing check under service heading '### batch__s3', marked neither ALREADY FILED nor OWNED:
  [mismatch] batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
  Error: the check timed out: its process outlived its 60s budget and was killed

The check never reached an assertion, so there is no per-field expected/actual pair; the divergence is that the emulator does not produce the scenario's observables at all. What the check would have graded, had the fan-out converged (from its own body and docstring — "Each child of a 24-wide Batch array job writes the SHA-256 of its own index's shard, leaving exactly 24 correct objects and nothing else, draining in waves under maxvCpus; a job under the same jobRole gets AccessDenied on a PUT outside the role's prefix; its in-scope PUT works"):
  - 24 input objects in/shard-<i> are PUT by the check, each body containing its own index, and the per-index SHA-256 recorded;
  - an IAM jobRole scoped to exactly s3:GetObject on arn:aws:s3:::<bucket>/in/* and s3:PutObject on arn:aws:s3:::<bucket>/out/* (so out/ is in scope and other/ is deliberately not), plus an ECS task execution role and a CloudWatch log group;
  - a MANAGED FARGATE compute environment with a maxvCpus smaller than 24x the per-child vCPU (so the children must drain in waves) and an ENABLED job queue ordering it, both settling status VALID;
  - SubmitJob with arrayProperties={'size': 24} plus a second SubmitJob of a 'probe' definition under the same jobRole;
  - AWS: every child settles, leaving exactly 24 objects under out/ whose contents are the correct per-index digests and nothing else in the bucket beyond the inputs; the probe job's in-scope PUT under out/ succeeds and its PUT under other/ is refused by S3 with AccessDenied.
Against the emulator the run is killed at the 60 s budget before the first of these can be graded.

Model citations (Smithy, com.amazonaws.batch#AWSBatchV20160810): SubmitJob -> POST /v1/submitjob, input {jobName (required), jobQueue (required), jobDefinition (required), arrayProperties, containerOverrides, tags, ...}, output {jobArn, jobName, jobId}, errors ClientException 400 / ServerException 500; DescribeJobs -> POST /v1/describejobs, output jobs: JobDetailList; ListJobs -> POST /v1/listjobs, input {jobQueue, arrayJobId, jobStatus: JobStatus, ...}, output {jobSummaryList (required), nextToken}; JobStatus = [SUBMITTED, PENDING, RUNNABLE, STARTING, RUNNING, SUCCEEDED, FAILED]; JobDetail.arrayProperties: ArrayPropertiesDetail; JobDetail.createdAt: "For array child jobs, this is when the child job was spawned by its parent and entered the PENDING state"; JobDetail.statusReason enumerates MISCONFIGURATION:COMPUTE_ENVIRONMENT_MAX_RESOURCE ("All compute environments have a maxVcpu setting that is smaller than the job requirements"); ContainerDetail.taskArn "Each container attempt receives a task ARN when they reach the STARTING status".

No per-run value (bucket name, job id, job ARN, task ARN, shard digest, epoch timestamp, request id) is part of the requirement — only the fan-out into arrayProperties.size children, their settling under the maxvCpus wave gate, the exact set of 24 out/ objects with each child reading only its own index's input, and the AccessDenied-vs-success pair from the prefix-scoped jobRole.

## Steps to Reproduce
Replay behavioral check batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied, or reproduce by hand against the emulator:
1. CreateBucket and PutObject 24 input objects in/shard-<i> (i = 0..23), each body containing its own index plus random bytes; record the SHA-256 of each body.
2. IAM CreateRole for the jobRole with an ecs-tasks.amazonaws.com trust policy and an inline policy allowing ONLY s3:GetObject on arn:aws:s3:::<bucket>/in/* and s3:PutObject on arn:aws:s3:::<bucket>/out/*. CreateRole for the ECS task execution role with the task-execution/logs permissions. CreateLogGroup.
3. Create a VPC with one public subnet and its default security group; CreateComputeEnvironment (type MANAGED, FARGATE, maxvCpus smaller than 24x the per-child vCPU so children must drain in waves); poll DescribeComputeEnvironments to status VALID. CreateJobQueue (state ENABLED) ordering it; poll DescribeJobQueues to status VALID.
4. RegisterJobDefinition twice (type container, platformCapabilities [FARGATE], image AL2023, command ['python3','-c',<shard program>], the execution role AND the scoped jobRole, awslogs to the log group, environment BUCKET/REGION/MODE): MODE=shard for the array and MODE=probe for the negative arm.
5. SubmitJob the shard definition with arrayProperties={'size': 24}, and SubmitJob the probe definition.
6. Poll DescribeJobs on the parent array job and ListJobs(arrayJobId=<parent job id>): AWS expands it into 24 children that drain in waves and all settle terminal. The emulator's poll does not converge inside the budget.
7. ListObjectsV2 on the bucket: AWS leaves exactly 24 objects under out/, each holding the digest of its own index's in/shard-<i> input, and nothing else beyond the inputs.
8. Inspect the probe job's result: AWS has S3 refuse its PutObject under other/ with AccessDenied, while its PutObject under out/ succeeds.
Against the emulator the whole run is killed by the 60 s per-check budget before step 6 can be graded.
