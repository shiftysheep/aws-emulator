Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__personalize__s3.dataset-export-role-without-s3-write-policy-rejected
Issue-Key: iam__personalize__s3.dataset-export-role-without-s3-write-policy-rejected|_refusal#32|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.personalize#AmazonPersonalize
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.personalize#AmazonPersonalize com.amazonaws.personalizeevents#AmazonPersonalizeEvents com.amazonaws.s3#AmazonS3
Issue-Commit: f4f0ed617c5df8ab76c3d9525a3ad0bba7f230a6

# CreateDatasetExportJob accepts an export whose role has no S3 write permission — the access-check result is discarded instead of refusing InvalidInputException

> _Note: this issue was identified against the code base at commit `f4f0ed617c5df8ab76c3d9525a3ad0bba7f230a6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDatasetExportJob

## Description
Cause 1 of 1: CreateDatasetExportJob does not refuse a submission whose roleArn cannot write to the destination bucket.

AWS: CreateDatasetExportJob requires an IAM role that gives Amazon Personalize PutObject permission on the destination bucket (Smithy: CreateDatasetExportJob.roleArn @required, pattern ^arn:([a-z\d-]+):iam::\d{12}:role/?[a-zA-Z_0-9+=,.@\-_/]+$; jobOutput @required; modeled error InvalidInputException, HTTP 400 — "Provide a valid value for the field or parameter"). Recorded behavior: when the named role carries no s3:PutObject/s3:ListBucket grant for the destination, the submission is refused with HTTP 400 InvalidInputException and the message "Insufficient privileges for writing data in S3. Please ensure that the supplied role is configured correctly." — that whole sentence is fixed text with no variable part — and no job is created (ListDatasetExportJobs does not list the job name and nothing is written under the destination prefix). Once the role gains the S3 policy, the same request is accepted.

Emulator: the call answers HTTP 200 with a datasetExportJobArn (shape arn:<partition>:personalize:<region>:<account>:dataset-export-job/<jobName>), so the check's _refusal() helper fails with "expected a refusal, but the call succeeded". The handler performs the destination access-check write and then explicitly drops its result — services/service-com-amazonaws-personalize-amazonpersonalize/src/ops/create_dataset_export_job.rs step 3 binds it to `_checked` and its own comment states "What it established is reported and acted on nowhere" — so the role's (lack of) S3 permission never affects the verdict.

Why: a client that relies on Personalize validating the export role up front sees a job accepted for a destination it can never write. Permission-differential tests (deny, then grant, then export) cannot distinguish the two states, and the caller gets an ARN for a job that produces no output instead of a 400 telling it to fix the role.

Fix: in the CreateDatasetExportJob handler's destination/role validation (create_dataset_export_job.rs, step 3): consume the access-check result and, when the role named by roleArn has no write grant for the destination bucket, return the modeled InvalidInputException with the sentence above, creating no job record and writing nothing under the destination prefix.

Traces: iam__personalize__s3.dataset-export-role-without-s3-write-policy-rejected (assertion at check line 227: "expected a refusal, but the call succeeded: {'datasetExportJobArn': ...}").

## Evidence
Expected: ('InvalidInputException', 'Insufficient privileges for writing data in S3. Please ensure that the supplied role is configured correctly.') with HTTP 400, no export job listed, nothing written under the export prefix.
Actual: HTTP 200 {'datasetExportJobArn': 'arn:aws:personalize:<region>:<account>:dataset-export-job/<jobName>'} — AssertionError: expected a refusal, but the call succeeded.

## Steps to Reproduce
1. Create an S3 bucket and a bucket policy allowing personalize.amazonaws.com to PutObject/ListBucket.
2. Create an IAM role trusting personalize.amazonaws.com with NO identity policy granting s3:PutObject/s3:ListBucket.
3. Create a dataset group, an Interactions/Users schema and a dataset; PutUsers a couple of records.
4. Call CreateDatasetExportJob(jobName, datasetArn, ingestionMode='PUT', roleArn=<that role>, jobOutput={'s3DataDestination': {'path': 's3://<bucket>/export/'}}).
5. Observe HTTP 200 with a datasetExportJobArn instead of HTTP 400 InvalidInputException "Insufficient privileges for writing data in S3. Please ensure that the supplied role is configured correctly."
