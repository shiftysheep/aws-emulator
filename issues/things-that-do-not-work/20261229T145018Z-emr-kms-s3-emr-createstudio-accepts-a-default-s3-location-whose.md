Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: emr__kms__s3.create-studio-on-bucket-default-key-role-cannot-use-rejected
Issue-Key: emr__kms__s3.create-studio-on-bucket-default-key-role-cannot-use-rejected|run#39|AssertionError|assert (code, value) == ("InvalidRequestException", _LOCATION_REFUSED), (
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.emr#ElasticMapReduce com.amazonaws.kms#TrentService com.amazonaws.s3#AmazonS3
Issue-Commit: e6cf1d14cf56983e8e7fe83a4d5502d0ee8296e2

# EMR CreateStudio accepts a default S3 location whose bucket default KMS key the studio role cannot use

> _Note: this issue was identified against the code base at commit `e6cf1d14cf56983e8e7fe83a4d5502d0ee8296e2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStudio

## Description
Cause 1 of 1: CreateStudio does not check that the studio's service role may use the default-encryption KMS key of the DefaultS3Location bucket.
AWS: CreateStudio pre-flights the DefaultS3Location bucket with the ServiceRole, including the bucket's default SSE-KMS key — when the role may not kms:GenerateDataKey/kms:Decrypt with that key the call is refused with a 400 InvalidRequestException naming the location. Smithy: CreateStudio declares InternalServerException and InvalidRequestException; the pre-flight is recorded behavior only.
Emulator: the call is accepted and returns a StudioId (the check read back ('', 'es-0000000000002'), i.e. no error code and a minted studio).
Why: a client relying on the pre-flight gets a studio whose workspace storage can never be written or read, with no error at create time.
Fix: the CreateStudio handler's DefaultS3Location pre-flight — resolve the bucket's default encryption configuration and evaluate the key policy for the ServiceRole.
Traces: emr__kms__s3.create-studio-on-bucket-default-key-role-cannot-use-rejected.

## Evidence
AssertionError: CreateStudio on a bucket whose default key the role may not use answered ('', 'es-0000000000002') — no error code, a studio id was minted. AWS answers a 400 InvalidRequestException naming the default S3 location.

## Steps to Reproduce
1. Create a KMS key whose policy does not allow the EMR studio service role, and an S3 bucket whose default encryption uses that key.
2. Call emr CreateStudio with DefaultS3Location pointing at that bucket and the role as ServiceRole.
3. Observe a StudioId is returned instead of InvalidRequestException.
