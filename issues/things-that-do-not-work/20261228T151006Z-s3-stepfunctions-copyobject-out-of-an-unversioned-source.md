Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3__stepfunctions.sdk-s3-copy-object-task-output-is-the-copy-object-response
Issue-Key: s3__stepfunctions.sdk-s3-copy-object-task-output-is-the-copy-object-response|run#19|AssertionError|assert set(out) == {"CopyObjectResult", "ServerSideEncryption"}, (
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3 com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: db54bb5d10200bec2fa98ae560bdaffc8387ba7d

# s3__stepfunctions: CopyObject out of an unversioned source bucket returns CopySourceVersionId, so an aws-sdk:s3:copyObject Task output carries a key AWS omits

> _Note: this issue was identified against the code base at commit `db54bb5d10200bec2fa98ae560bdaffc8387ba7d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CopyObject

## Description
Cause 1 of 1: CopyObject whose source object lives in a bucket that has never had versioning enabled still answers with x-amz-copy-source-version-id, so the Step Functions `arn:aws:states:::aws-sdk:s3:copyObject` Task output carries a CopySourceVersionId member AWS does not emit. Failing check: s3__stepfunctions.sdk-s3-copy-object-task-output-is-the-copy-object-response.

AWS:      Smithy (s3 2006-03-01) CopyObject -> CopyObjectOutput models CopySourceVersionId on header x-amz-copy-source-version-id and VersionId on x-amz-version-id, both optional: the copy-source version id identifies the *version* of the source object that was copied, so it exists only where the source bucket is versioned. The recording of a copy between unversioned buckets shows the response carrying only the CopyObjectResult payload and x-amz-server-side-encryption, with neither x-amz-copy-source-version-id nor x-amz-version-id; the Step Functions SDK integration passes the service response through verbatim, so the Task result is exactly {CopyObjectResult, ServerSideEncryption}.
Emulator: the response additionally carries CopySourceVersionId, so the Task output keys are ['CopyObjectResult', 'CopySourceVersionId', 'ServerSideEncryption'] — a version id invented for a source object that has no version.
Why:      a state machine or client that branches on the presence of CopySourceVersionId (the standard way to tell a versioned copy from an unversioned one, and the value a workflow would carry forward to address the exact source version) is told every copy came from a versioned source; JSONPath selectors and output-schema assertions over the Task result see a member that is absent on AWS, and any downstream GetObject(VersionId=<that value>) addresses a version that does not exist.
Fix:      the CopyObject response serializer / the object-version state it reads in the s3 crate — emit x-amz-copy-source-version-id only when the source object actually has a version id (its bucket is versioning-enabled or suspended with versioned objects) and omit it otherwise, the same way x-amz-version-id is omitted for an unversioned destination.
Traces:   s3__stepfunctions.sdk-s3-copy-object-task-output-is-the-copy-object-response.

## Evidence
Check s3__stepfunctions.sdk-s3-copy-object-task-output-is-the-copy-object-response [mismatch]:
  File "check_s3__stepfunctions_sdk_s3_copy_object_task_output_is_the_copy_object_response.py", line 180, in run
    assert set(out) == {"CopyObjectResult", "ServerSideEncryption"}
  AssertionError: copyObject output keys were ['CopyObjectResult', 'CopySourceVersionId', 'ServerSideEncryption'] (an unversioned bucket returns no VersionId)

Expected: a Task with Resource 'arn:aws:states:::aws-sdk:s3:copyObject' copying an object between buckets with no versioning configuration produces output whose keys are exactly CopyObjectResult and ServerSideEncryption — the service response carries no x-amz-copy-source-version-id and no x-amz-version-id.
Actual:   the output also carries CopySourceVersionId, i.e. CopyObject emitted x-amz-copy-source-version-id for a source object that has no version.

## Steps to Reproduce
1. CreateBucket a source and a destination bucket, leaving versioning unconfigured on both; PutObject a key into the source bucket.
2. Create a state machine with a Task whose Resource is 'arn:aws:states:::aws-sdk:s3:copyObject', passing Bucket=<destination>, Key=<dest key>, CopySource='<source bucket>/<source key>', and a role allowed to call it.
3. StartExecution and read the execution's Task output (or call CopyObject directly and inspect the response headers).
4. AWS returns only the CopyObjectResult payload and x-amz-server-side-encryption; the emulator also returns x-amz-copy-source-version-id, adding CopySourceVersionId to the Task output.
