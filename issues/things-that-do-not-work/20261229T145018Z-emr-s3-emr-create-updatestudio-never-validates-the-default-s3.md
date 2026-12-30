Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: emr__s3.create-studio-default-location-in-missing-bucket-rejected emr__s3.create-studio-rejects-a-location-whose-bucket-policy-denies-the-role emr__s3.update-studio-default-location-without-role-access-rejected
Issue-Key: emr__s3.create-studio-default-location-in-missing-bucket-rejected|run#33|AssertionError|assert accepted is None, f"CreateStudio accepted a location in a missing bucket: {accepted!r}"
Issue-Key: emr__s3.create-studio-rejects-a-location-whose-bucket-policy-denies-the-role|run#26|AssertionError|assert code == "InvalidRequestException", (
Issue-Key: emr__s3.update-studio-default-location-without-role-access-rejected|run#28|AssertionError|assert updated is None, f"UpdateStudio accepted a location its role cannot use: {updated!r}"
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.emr#ElasticMapReduce com.amazonaws.s3#AmazonS3
Issue-Commit: e6cf1d14cf56983e8e7fe83a4d5502d0ee8296e2

# EMR Create/UpdateStudio never validates the default S3 location: missing bucket and denied role accepted

> _Note: this issue was identified against the code base at commit `e6cf1d14cf56983e8e7fe83a4d5502d0ee8296e2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStudio

## Description
Three net-new root causes in the studio default-location pre-flight.

Cause 1 of 3: CreateStudio accepts a DefaultS3Location whose bucket does not exist.
AWS: CreateStudio resolves the DefaultS3Location bucket and refuses with a 400 InvalidRequestException naming the location when the bucket does not exist. Smithy: CreateStudio declares InvalidRequestException; the pre-flight is recorded behavior only.
Emulator: the call returns HTTP 200 with StudioId and Url.
Why: a client gets a studio whose workspace storage does not exist; the typo surfaces only when a workspace is opened.
Fix: the CreateStudio handler's DefaultS3Location pre-flight — resolve the bucket in S3 state.
Traces: emr__s3.create-studio-default-location-in-missing-bucket-rejected.

Cause 2 of 3: CreateStudio accepts a location whose bucket policy denies the studio role.
AWS: the same pre-flight evaluates the bucket policy for the ServiceRole and refuses with InvalidRequestException when the role is denied.
Emulator: the call is accepted ('acceptance').
Why: the studio is created against storage its own role cannot use.
Fix: the same pre-flight — evaluate the bucket policy for the ServiceRole.
Traces: emr__s3.create-studio-rejects-a-location-whose-bucket-policy-denies-the-role.

Cause 3 of 3: UpdateStudio accepts a new DefaultS3Location the role cannot use.
AWS: UpdateStudio applies the same pre-flight to a changed DefaultS3Location and refuses with InvalidRequestException.
Emulator: the call returns HTTP 200 with an empty body and the studio keeps the unusable location.
Why: a studio that was valid at create time can be silently moved to storage it cannot reach.
Fix: the UpdateStudio handler — run the same DefaultS3Location pre-flight on update.
Traces: emr__s3.update-studio-default-location-without-role-access-rejected.

## Evidence
create-studio-default-location-in-missing-bucket-rejected: AssertionError: CreateStudio accepted a location in a missing bucket: {'StudioId': 'es-0000000000002', 'Url': ..., 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}.
create-studio-rejects-a-location-whose-bucket-policy-denies-the-role: AssertionError: CreateStudio on a bucket denying the role gave 'acceptance', expected InvalidRequestException.
update-studio-default-location-without-role-access-rejected: AssertionError: UpdateStudio accepted a location its role cannot use: {'ResponseMetadata': {'HTTPStatusCode': 200, ...}}.

## Steps to Reproduce
1. Call emr CreateStudio with DefaultS3Location naming a bucket that was never created; observe HTTP 200 with a StudioId.
2. Create a bucket whose policy denies the studio ServiceRole and call CreateStudio against it; observe acceptance.
3. Create a valid studio, then UpdateStudio with a DefaultS3Location in a bucket the role cannot use; observe HTTP 200.
