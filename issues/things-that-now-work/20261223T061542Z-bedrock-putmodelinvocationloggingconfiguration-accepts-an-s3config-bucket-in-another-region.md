Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock.bedrock-model-invocation-logging-with-a-cross-region-bucket-rejected
Issue-Key: bedrock.bedrock-model-invocation-logging-with-a-cross-region-bucket-rejected|_error#11|_UnexpectedSuccess|raise _UnexpectedSuccess(
Issue-Finder-Service: com.amazonaws.bedrockruntime#AmazonBedrockFrontendService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService com.amazonaws.bedrockruntime#AmazonBedrockFrontendService
Issue-Commit: d1cc2b4672635fa241fa94268e1593ba6e304f44

# PutModelInvocationLoggingConfiguration accepts an s3Config bucket in another region instead of refusing it with ValidationException

> _Note: this issue was identified against the code base at commit `d1cc2b4672635fa241fa94268e1593ba6e304f44`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutModelInvocationLoggingConfiguration

## Description
Cause 1 of 1: the model-invocation-logging destination is never validated against the bucket it names, so a bucket that lives in a different region than the Bedrock endpoint is accepted. Failing check: bedrock.bedrock-model-invocation-logging-with-a-cross-region-bucket-rejected.

AWS: Bedrock validates the s3Config destination when the configuration is written — it must be reachable and writable from the same region as the Bedrock control-plane endpoint serving the call. A bucket created in another region fails that probe and the call is refused with the modelled client error ValidationException (Smithy: PutModelInvocationLoggingConfiguration errors = AccessDeniedException 403, InternalServerException 500, ThrottlingException 429, ValidationException 400; input loggingConfig -> LoggingConfig required; http PUT /logging/modelinvocations, success code 200). Recorded behavior shows the refusal is HTTP 400 with Error.Code "ValidationException" and the message template "Failed to validate permissions for bucket: <bucketName>. Verify the S3 bucket policy is correct." — the fixed text is "Failed to validate permissions for bucket: " and ". Verify the S3 bucket policy is correct."; the only variable part is <bucketName>, taken verbatim from the request's loggingConfig.s3Config.bucketName (the generated bucket name in any one run only fills that slot and is not part of the requirement). AWS blames the bucket, not the region, so the message is the same whether the bucket is in the wrong region or merely unwritable. Hypothesis: the same permission probe (s3:GetBucketAcl / a probe PutObject under the keyPrefix) is what fails across a region boundary.

Emulator: the Put is accepted. The replay records HTTPStatusCode 200 with an empty JSON body ({}) for a loggingConfig whose s3Config.bucketName is a bucket created in us-east-2 while the check ran against another region, holding the bucket policy identical to the accepted same-region bucket so the policy cannot be the difference. No ValidationException is raised and the configuration is overwritten with the unreachable destination.

Why: a client that relies on the refusal to catch a misconfigured log destination gets a success instead. It believes invocation logging is enabled while the destination is in another region, and no record will ever be delivered; in addition, the accepted-then-overwritten configuration silently replaces a working same-region destination, so logging stops with no error anywhere for the operator to see. Negative-path tooling that asserts on ValidationException/400 passes against the emulator and fails against AWS.

Fix: the PutModelInvocationLoggingConfiguration handler's validation stage in the bedrock control-plane crate — it must resolve loggingConfig.s3Config.bucketName, compare the bucket's location to the request's region (and perform the write/ACL probe), and on failure return ValidationException (400) carrying the message template above with the requested bucket name interpolated, leaving the stored configuration unchanged.

Traces: bedrock.bedrock-model-invocation-logging-with-a-cross-region-bucket-rejected (mismatch — _UnexpectedSuccess: "the call was expected to be refused but returned {... 'HTTPStatusCode': 200 ...}").

Related but not covering this: the open issues 20261109T011501Z-bedrock-model-invocation-logging-delivers-no-record-to.md and 20261123T235920Z-bedrock-model-invocation-logging-delivers-no-record-to-805db4.md concern delivery to an ACCEPTED destination, not the refusal of an invalid one.

## Evidence
Expected (AWS): PutModelInvocationLoggingConfiguration with loggingConfig.s3Config.bucketName naming a bucket in a region other than the endpoint's -> HTTP 400, Error.Code "ValidationException", Error.Message "Failed to validate permissions for bucket: <bucketName>. Verify the S3 bucket policy is correct." (fixed text as shown; <bucketName> echoed from the request). The previously stored same-region configuration remains byte-identical on a subsequent GetModelInvocationLoggingConfiguration.

Actual (emulator): HTTP 200 with body `{}` and no error:
{'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/json', 'content-length': '2', ...}, 'RetryAttempts': 0}}
The check's helper raised _UnexpectedSuccess: "the call was expected to be refused but returned {...'HTTPStatusCode': 200...}". The cross-region bucket carried the same wide-open bedrock.amazonaws.com write policy as the accepted same-region bucket, so the bucket policy is ruled out as the difference — only the region differs.

## Steps to Reproduce
1. Pick region R (the endpoint's region) and a different region R2 (e.g. us-east-2).
2. Create bucket A in R and bucket B in R2; put the identical bucket policy on both allowing bedrock.amazonaws.com s3:PutObject/s3:GetBucketAcl/s3:ListBucket on the bucket and its objects.
3. bedrock:PutModelInvocationLoggingConfiguration with loggingConfig={'s3Config': {'bucketName': A, 'keyPrefix': 'sim2real'}, 'textDataDeliveryEnabled': True, 'imageDataDeliveryEnabled': False, 'embeddingDataDeliveryEnabled': False} -> accepted; GetModelInvocationLoggingConfiguration reports bucket A.
4. Repeat the Put with bucketName B (the R2 bucket).
   Expected: ClientError ValidationException, HTTP 400, message "Failed to validate permissions for bucket: B. Verify the S3 bucket policy is correct."
   Actual: HTTP 200, empty body, configuration replaced.
5. GetModelInvocationLoggingConfiguration -> expected to still report bucket A unchanged.
