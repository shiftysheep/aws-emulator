Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3__translate.batch-job-applies-custom-terminology-to-s3-output s3__translate.batch-job-input-at-bucket-top-level-rejected s3__translate.batch-translation-writes-prefixed-documents-under-account-job-folder s3__translate.translation-job-role-without-input-read-rejected
Issue-Key: s3__translate|GetObject|NoSuchKey
Issue-Key: s3__translate.batch-job-input-at-bucket-top-level-rejected|_refusal#19|AssertionError|raise AssertionError(f"expected a refusal, but the call was accepted: {answer!r}")
Issue-Key: s3__translate.batch-translation-writes-prefixed-documents-under-account-job-folder|run#15|AssertionError|assert described_out == f"s3://{bucket}/{folder}", (
Issue-Key: s3__translate.translation-job-role-without-input-read-rejected|run#23|AssertionError|raise AssertionError(f"a role without input read started job {started['JobStatus']!r}")
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3 com.amazonaws.translate#AWSShineFrontendService_20170701
Issue-Commit: e6cf1d14cf56983e8e7fe83a4d5502d0ee8296e2

# Translate batch jobs: wrong output location, no terminology output, and no input validation or role pre-flight

> _Note: this issue was identified against the code base at commit `e6cf1d14cf56983e8e7fe83a4d5502d0ee8296e2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartTextTranslationJob

## Description
Four net-new root causes in the batch text-translation path.

Cause 1 of 4: the described output location is not the per-account/per-job folder AWS mints.
AWS: DescribeTextTranslationJob reports OutputDataConfig.S3Uri as the configured output prefix plus a folder named <account-id>-TranslateText-<job id>/, and the translated documents are written under that folder preserving the input prefix structure. Smithy: OutputDataConfig.S3Uri; the folder convention is recorded behavior only.
Emulator: the described location is the bare configured prefix ('s3://<bucket>/output/').
Why: a client that locates its results by the described output URI (or by the documented folder name) looks in the wrong place and finds nothing.
Fix: the StartTextTranslationJob/DescribeTextTranslationJob handlers' output-location construction.
Traces: s3__translate.batch-translation-writes-prefixed-documents-under-account-job-folder.

Cause 2 of 4: a job that applies a custom terminology writes no output object.
AWS: the translated document produced with a TerminologyNames entry is written to the job's output folder with the terminology's target terms substituted, and GetObject on it succeeds.
Emulator: reading the expected output object fails with NoSuchKey — nothing was written.
Why: the custom-terminology feature produces no result at all; a client waiting on the output object never gets one.
Fix: the batch-translation job runner's output writer and terminology application.
Traces: s3__translate.batch-job-applies-custom-terminology-to-s3-output.

Cause 3 of 4: an input S3Uri at the bucket top level is accepted.
AWS: InputDataConfig.S3Uri must name a folder (prefix), not the bucket root; a top-level input is refused with a 400 InvalidRequestException.
Emulator: the call returns HTTP 200 with a JobId and JobStatus SUBMITTED.
Why: a misconfigured job is accepted and silently produces nothing.
Fix: the StartTextTranslationJob handler's InputDataConfig validation.
Traces: s3__translate.batch-job-input-at-bucket-top-level-rejected.

Cause 4 of 4: a DataAccessRoleArn that cannot read the input is accepted.
AWS: StartTextTranslationJob pre-flights the data-access role against the input location and refuses with a 400 InvalidRequestException/AccessDeniedException when the role cannot read it.
Emulator: the job is accepted and reports SUBMITTED.
Why: the job never produces output and the client is never told the role is wrong.
Fix: the same handler's role pre-flight against the input prefix.
Traces: s3__translate.translation-job-role-without-input-read-rejected.

## Evidence
batch-translation-writes-prefixed-documents-under-account-job-folder: AssertionError: described output location was 's3://<bucket>/output/', expected the job folder 'output/<account>-TranslateText-<job id>/'.
batch-job-applies-custom-terminology-to-s3-output: botocore.errorfactory.NoSuchKey: An error occurred (NoSuchKey) when calling the GetObject operation: The specified key does not exist.
batch-job-input-at-bucket-top-level-rejected: AssertionError: expected a refusal, but the call was accepted: {'JobId': ..., 'JobStatus': 'SUBMITTED', 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}.
translation-job-role-without-input-read-rejected: AssertionError: a role without input read started job 'SUBMITTED'.

## Steps to Reproduce
1. Start a batch text-translation job with a valid input prefix and output prefix; DescribeTextTranslationJob reports the bare output prefix rather than the <account>-TranslateText-<job id>/ folder.
2. Import a custom terminology, run a job with TerminologyNames set, and GetObject the expected output document: NoSuchKey.
3. Start a job whose InputDataConfig.S3Uri is the bucket root; observe SUBMITTED.
4. Start a job with a DataAccessRoleArn that cannot read the input prefix; observe SUBMITTED.
