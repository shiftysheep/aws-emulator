Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kms__personalize__s3.dataset-export-unknown-kms-key-rejected
Issue-Key: kms__personalize__s3.dataset-export-unknown-kms-key-rejected|_refusal#42|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.personalize#AmazonPersonalize
Issue-Trace-Services: com.amazonaws.kms#TrentService com.amazonaws.personalize#AmazonPersonalize com.amazonaws.personalizeevents#AmazonPersonalizeEvents com.amazonaws.s3#AmazonS3
Issue-Commit: f4f0ed617c5df8ab76c3d9525a3ad0bba7f230a6

# CreateDatasetExportJob accepts a jobOutput kmsKeyArn that names no existing KMS key instead of refusing InvalidInputException

> _Note: this issue was identified against the code base at commit `f4f0ed617c5df8ab76c3d9525a3ad0bba7f230a6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDatasetExportJob

## Description
Cause 1 of 1: the destination's kmsKeyArn is never resolved against KMS, so an export naming a key that does not exist is accepted.

AWS: jobOutput.s3DataDestination.kmsKeyArn names the KMS key Amazon Personalize encrypts the exported objects with (Smithy: CreateDatasetExportJob.jobOutput @required, target DatasetExportJobOutput → S3DataConfig{path @required, kmsKeyArn}; modeled error InvalidInputException, HTTP 400). Recorded behavior: a well-formed key ARN in the caller's own account and region that identifies no key is refused with HTTP 400 InvalidInputException and the message "The KMS key used in the S3 bucket can not be found" — the whole sentence is fixed text, with no variable part — and no job is created (the job name is not listed by ListDatasetExportJobs and nothing is written under the destination prefix). The same request naming a key that does exist is accepted and the job describes its destination as {path, kmsKeyArn}.

Emulator: the call answers HTTP 200 with a datasetExportJobArn (arn:<partition>:personalize:<region>:<account>:dataset-export-job/<jobName>). The handler in services/service-com-amazonaws-personalize-amazonpersonalize/src/ops/create_dataset_export_job.rs validates ingestionMode and parses the destination path (step 1) and then performs an access-check write whose outcome it discards (step 3); kmsKeyArn is never looked up in KMS at all, so an unknown key is indistinguishable from a real one.

Why: a client encrypting its exports gets an accepted job for a key that cannot exist, so a typo'd or deleted CMK surfaces as a silently unencrypted/failed export rather than as the documented 400 at submit time. An encryption-negative test can never observe a refusal.

Fix: in the CreateDatasetExportJob handler's destination validation (create_dataset_export_job.rs, alongside the path/ingestionMode checks): resolve jobOutput.s3DataDestination.kmsKeyArn against the KMS service state and, when no key with that ARN exists, return the modeled InvalidInputException with the sentence above, creating no job record and writing nothing under the destination prefix.

Traces: kms__personalize__s3.dataset-export-unknown-kms-key-rejected (assertion at check line 279/53: "expected a refusal, but the call succeeded").

## Evidence
Expected: ('InvalidInputException', 'The KMS key used in the S3 bucket can not be found') with HTTP 400; the job absent from ListDatasetExportJobs and nothing written under the export prefix.
Actual: HTTP 200 {'datasetExportJobArn': 'arn:aws:personalize:<region>:<account>:dataset-export-job/<jobName>'} — AssertionError: expected a refusal, but the call succeeded.

## Steps to Reproduce
1. Create a KMS key, an S3 bucket and an IAM role trusting personalize.amazonaws.com with S3 write and KMS use grants.
2. Create a dataset group, a Users schema and a dataset; PutUsers a couple of records.
3. Call CreateDatasetExportJob(jobName, datasetArn, ingestionMode='PUT', roleArn, jobOutput={'s3DataDestination': {'path': 's3://<bucket>/export/', 'kmsKeyArn': 'arn:aws:kms:<region>:<account>:key/<random-uuid-that-exists-nowhere>'}}).
4. Observe HTTP 200 with a datasetExportJobArn instead of HTTP 400 InvalidInputException "The KMS key used in the S3 bucket can not be found".
