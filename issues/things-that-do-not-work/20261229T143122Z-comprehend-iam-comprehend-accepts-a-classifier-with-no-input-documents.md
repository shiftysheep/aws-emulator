Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: comprehend__iam.native-document-classifier-without-documents-rejected comprehend__iam.pii-job-caller-without-pass-role-rejected
Issue-Key: comprehend__iam.native-document-classifier-without-documents-rejected|_refusal#20|AssertionError|raise AssertionError(f"the request was accepted: {accepted!r}")
Issue-Key: comprehend__iam.pii-job-caller-without-pass-role-rejected|_refused#36|AssertionError|raise AssertionError(f"the start was expected to be refused but returned {answer!r}")
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.comprehend#Comprehend_20171127 com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 5d88a9efd25df46410906272f24209c8504087bd

# Comprehend accepts a classifier with no input documents and a PII job without iam:PassRole

> _Note: this issue was identified against the code base at commit `5d88a9efd25df46410906272f24209c8504087bd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDocumentClassifier, StartPiiEntitiesDetectionJob

## Description
Cause 1 of 2: CreateDocumentClassifier for native documents is accepted when the input location holds no documents.
AWS: recorded behavior only. AWS validates the training input before creating the classifier and refuses the request when the configured S3 input contains no documents; nothing is created and no classifier ARN is returned.
Emulator: the request is served with a 200 carrying DocumentClassifierArn, so a classifier exists with nothing to train on.
Why: a client gets a resource AWS would never have created, and the validation error it is written to handle never arrives.
Fix: the CreateDocumentClassifier handler's input validation, before the classifier is recorded.
Traces: comprehend__iam.native-document-classifier-without-documents-rejected.

Cause 2 of 2: StartPiiEntitiesDetectionJob accepts a DataAccessRoleArn the caller may not pass.
AWS: recorded behavior only — PassRole is not in the Smithy model. Starting a Comprehend job with a data-access role requires iam:PassRole on that role (https://docs.aws.amazon.com/comprehend/latest/dg/security-iam.html); without it the start is refused with AccessDeniedException naming the caller, iam:PassRole and the role ARN from the request, and no job is created.
Emulator: the start is served — 200 with JobId, JobArn and JobStatus 'SUBMITTED'.
Why: a caller that cannot lend the role still runs a job as it, reading and writing the buckets that role reaches.
Fix: the StartPiiEntitiesDetectionJob handler's authorization step (the same check belongs on the other Start*Job operations that take DataAccessRoleArn).
Traces: comprehend__iam.pii-job-caller-without-pass-role-rejected.

## Evidence
Cause 1: "the request was accepted: {'DocumentClassifierArn': 'arn:aws:comprehend:<region>:<account>:document-classifier/<name>'}" where a refusal was required.
Cause 2: "the start was expected to be refused but returned {'JobId': ..., 'JobArn': 'arn:aws:comprehend:<region>:<account>:pii-entities-detection-job/<id>', 'JobStatus': 'SUBMITTED'}".

## Steps to Reproduce
Cause 1: point CreateDocumentClassifier (native document input) at an empty S3 prefix — it is accepted.
Cause 2: create a role trusting comprehend.amazonaws.com; as a principal without iam:PassRole on it, call StartPiiEntitiesDetectionJob with that DataAccessRoleArn — it is accepted.
