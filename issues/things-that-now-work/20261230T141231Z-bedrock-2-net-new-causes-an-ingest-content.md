Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock.list-model-invocation-jobs-item-matches-get-model-invocation-job
Issue-Shape-Id: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Key: bedrock.list-model-invocation-jobs-item-matches-get-model-invocation-job|run#27|AssertionError|assert echoed == expected, f"the job echoes {echoed!r}, expected {expected!r}"
Issue-Finder-Service: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Commit: fafbb986658609baf3362f3425358b05882afecc

# bedrock: batch-inference job S3 configs are echoed without the s3BucketOwner the service records (cause 2 of 2 of the original bundle)

> _Note: this issue was identified against the code base at commit `fafbb986658609baf3362f3425358b05882afecc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

> _Split: this report was filed for TWO causes. Cause 2 (`CreateModelInvocationJob` storing the S3 configurations without the bucket-owning account) is fixed, and only its `Issue-Key` and trace id stay here, with only its account of the defect below. Cause 1 (an INGEST_CONTENT build workflow deriving nothing from its source documents) is UNFIXED and is re-filed in full under `issues/things-that-do-not-work/20261231T000000Z-bedrock-an-ingest-content-build-derives-nothing-from-its-source-documents.md`, with its two `Issue-Key` lines and both of its trace ids, so it is not recorded as working._

## Operation
CreateModelInvocationJob / GetModelInvocationJob / ListModelInvocationJobs

## Description
CreateModelInvocationJob stores inputDataConfig/outputDataConfig exactly as sent, so the bucket-owner account the service records is never present on later reads. Failing check: bedrock.list-model-invocation-jobs-item-matches-get-model-invocation-job.
  AWS: Smithy ModelInvocationJobS3InputDataConfig.s3BucketOwner and ModelInvocationJobS3OutputDataConfig.s3BucketOwner (target AccountId, pattern ^[0-9]{12}$) are documented as "The ID of the Amazon Web Services account that owns the S3 bucket containing the input/output data". Recorded behavior: when the caller omits s3BucketOwner, GetModelInvocationJob and the ListModelInvocationJobs summary both report the job with s3BucketOwner resolved to the account that owns the bucket — the caller's own account for a bucket in that account — beside each s3Uri.
  Emulator: the job echoes inputDataConfig {'s3InputDataConfig': {'s3Uri': 's3://<bucket>/in/records.jsonl'}} and outputDataConfig {'s3OutputDataConfig': {'s3Uri': 's3://<bucket>/results/'}} with s3BucketOwner absent from both, where AWS reports the same URIs plus 's3BucketOwner': '<caller account id>'. (The bucket name and account id in the replay output are per-run values filling that template; the requirement is that the member is present and is the owning account's 12-digit id.)
  Why: s3BucketOwner is how a client confirms which account's bucket a batch job reads and writes — the cross-account confirmation an operator audits. A client reading the job back finds the member missing and cannot tell whether the job was bound to its own bucket or someone else's; code that round-trips a Get/List result back into a new CreateModelInvocationJob also loses the binding.
  Fix: the CreateModelInvocationJob handler's state write (services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice/src/ops/create_model_invocation_job.rs, where input.input_data_config / input.output_data_config are moved into the record verbatim) must default s3BucketOwner to the owning account of the named bucket when the request omits it, so the record GetModelInvocationJob and ListModelInvocationJobs project carries it.

## Evidence
bedrock.list-model-invocation-jobs-item-matches-get-model-invocation-job, AssertionError at check line 201. The Get and List representations agree with each other; both diverge from AWS:
  actual   inputDataConfig = {'s3InputDataConfig': {'s3Uri': 's3://<bucket>/in/records.jsonl'}}
  expected inputDataConfig = {'s3InputDataConfig': {'s3Uri': 's3://<bucket>/in/records.jsonl', 's3BucketOwner': '<caller account id>'}}
  actual   outputDataConfig = {'s3OutputDataConfig': {'s3Uri': 's3://<bucket>/results/'}}
  expected outputDataConfig = {'s3OutputDataConfig': {'s3Uri': 's3://<bucket>/results/', 's3BucketOwner': '<caller account id>'}}
Every other echoed field (jobName, roleArn, modelId, timeoutDurationInHours, status 'Stopped') matched. The bucket name, role name and account id above are per-run values; the divergence is the missing s3BucketOwner member itself. All calls answered HTTP 200 — only the body diverges.

## Steps to Reproduce
1. Boot the emulator.
2. Create an S3 bucket and upload a 100-record .jsonl input, create a batch-inference service role, then CreateModelInvocationJob with inputDataConfig={'s3InputDataConfig': {'s3Uri': 's3://<bucket>/in/records.jsonl'}} and outputDataConfig={'s3OutputDataConfig': {'s3Uri': 's3://<bucket>/results/'}} (no s3BucketOwner). StopModelInvocationJob, wait for status 'Stopped', then call GetModelInvocationJob and ListModelInvocationJobs(nameContains=<jobName>). Observe both report the S3 configs with s3BucketOwner absent instead of resolved to the bucket-owning account id.

