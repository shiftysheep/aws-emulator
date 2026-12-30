Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3__sagemaker.sagemaker-processing-job-missing-s3-list-permission-negative
Issue-Key: s3__sagemaker.sagemaker-processing-job-missing-s3-list-permission-negative|_create_processing_job_with_retry#11|Timeout|time.sleep(5)
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3 com.amazonaws.sagemaker#SageMaker
Issue-Commit: c447a02a2fabced19249cdfadfb3a31824b3e99e

# s3__sagemaker: CreateProcessingJob never enumerates its S3 input with the execution role and the accepted job never settles, so the missing-s3:ListBucket refusal is never graded

> _Note: this issue was identified against the code base at commit `c447a02a2fabced19249cdfadfb3a31824b3e99e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateProcessingJob

## Description
Cause 1 of 1: the processing-job permission-boundary scenario reaches no verdict — the positive-control job never reaches a terminal status and the negative CreateProcessingJob (a role that can GetObject but not ListBucket the input prefix) is never refused.

AWS: Smithy (sagemaker): CreateProcessingJob requires ProcessingJobName, ProcessingResources, AppSpecification and RoleArn (@length 20..2048, @pattern ^arn:aws[a-z\-]*:iam::\d{12}:role/?[a-zA-Z_0-9+=,.@\-_/]+$) and returns ProcessingJobArn; DescribeProcessingJob's ProcessingJobStatus is @required, so an accepted job always carries a status and settles on a terminal one (Completed / Failed / Stopped). Recorded behavior: SageMaker enumerates the S3Prefix input channel with the execution role at CreateProcessingJob time, so a role carrying s3:GetObject but no s3:ListBucket on the input bucket makes the control-plane call itself fail with error code ValidationException and the message:
  No S3 objects found under S3 URL "s3://<inputBucket>/<inputPrefix>/" given in input data source. Please ensure that the bucket exists in the selected region (<region>), that objects exist under that S3 prefix, and that the role "<roleArn>" has "s3:ListBucket" permissions on bucket "<inputBucket>". Error message from S3: User: arn:aws:sts::<account>:assumed-role/<roleName>/AnalyticsValidation is not authorized to perform: s3:ListBucket on resource: "arn:aws:s3:::<inputBucket>" because no identity-based policy allows the s3:ListBucket action
Everything outside the angle brackets is that error class's fixed text; <inputBucket>, <inputPrefix> and <roleArn> come from the request, <region> and <account> from the caller's endpoint/identity, and <roleName> is the last path segment of <roleArn>. The positive-control job, whose role does hold s3:ListBucket, reaches ProcessingJobStatus 'Completed' and its container copies the input bytes to the declared output key; the refused job writes nothing under the negative output prefix.

Emulator: the replayed check never reached any of those assertions — 'Error: Check timed out after 60.0s'. The scenario stalled, so neither the positive control's Completed terminal status and delivered output object nor the negative call's ValidationException refusal was ever observed.

Why: a client that submits a processing job and waits on DescribeProcessingJob never sees a terminal status, so no SageMaker processing workload ever finishes or produces its output object; and a job whose execution role cannot list its input prefix is accepted instead of being refused at create time, so the misconfiguration surfaces (if at all) only as a job that hangs, with no error code or message to act on.

Fix: the sagemaker CreateProcessingJob handler's validation (enumerate each ProcessingInput S3Prefix with the execution role and raise the ValidationException above when s3:ListBucket is not granted) and the processing-job execution/state transition that advances an accepted job to a terminal ProcessingJobStatus and writes its ProcessingOutputConfig objects.

Note: open issue 20261024T160943Z-sagemaker-runs-no-job-work-processing-pipeline-step.md describes a related gap in processing-job execution, but the replay did not mark this check as owned by it, so it is filed here and that issue is named for the fixer.

Traces: s3__sagemaker.sagemaker-processing-job-missing-s3-list-permission-negative.

## Evidence
Expected: CreateProcessingJob with a role holding s3:GetObject but not s3:ListBucket on the input bucket is refused with ('ValidationException', 'No S3 objects found under S3 URL "s3://<inputBucket>/<inputPrefix>/" given in input data source. Please ensure that the bucket exists in the selected region (<region>), that objects exist under that S3 prefix, and that the role "<roleArn>" has "s3:ListBucket" permissions on bucket "<inputBucket>". Error message from S3: User: arn:aws:sts::<account>:assumed-role/<roleName>/AnalyticsValidation is not authorized to perform: s3:ListBucket on resource: "arn:aws:s3:::<inputBucket>" because no identity-based policy allows the s3:ListBucket action'); the positive-control job reaches ProcessingJobStatus 'Completed' and its output object holds the input bytes; nothing is written under the refused job's output prefix.
Actual: 'Check timed out after 60.0s' — the check's process was killed before any of it was observed; no terminal processing-job status was reached.

## Steps to Reproduce
Replay behavioral check s3__sagemaker.sagemaker-processing-job-missing-s3-list-permission-negative: create input/output buckets, seed the input key, create one execution role with s3:GetObject+s3:ListBucket and one with s3:GetObject only, then CreateProcessingJob with each (S3Prefix input channel) and poll DescribeProcessingJob for a terminal status.
