Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: personalize__s3.dataset-import-job-without-dataset-arn-rejected personalize__s3.dataset-import-job-without-job-name-source-or-role-rejected
Issue-Key: personalize__s3.dataset-import-job-without-dataset-arn-rejected|run#28|AssertionError|assert ghost_absent == expected_absent, (
Issue-Key: personalize__s3.dataset-import-job-without-job-name-source-or-role-rejected|run#28|AssertionError|assert got == _absent(member), (
Issue-Finder-Service: com.amazonaws.personalize#AmazonPersonalize
Issue-Trace-Services: com.amazonaws.personalize#AmazonPersonalize com.amazonaws.s3#AmazonS3
Issue-Commit: f4f0ed617c5df8ab76c3d9525a3ad0bba7f230a6

# CreateDatasetImportJob missing-member refusals read "Value null at '<member>'" where AWS writes "Value at '<member>'"

> _Note: this issue was identified against the code base at commit `f4f0ed617c5df8ab76c3d9525a3ad0bba7f230a6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDatasetImportJob

## Description
Cause 1 of 1: the boundary validator reproduces the absent value in its message.

AWS: CreateDatasetImportJob declares jobName, datasetArn and dataSource as @required (Smithy: CreateDatasetImportJob.jobName @required length 1..63 pattern ^[a-zA-Z0-9][a-zA-Z0-9\-_]*$; datasetArn @required; dataSource @required). Recorded behavior: a request omitting one of them is refused — before any dataset lookup — with error code ValidationException and the message "1 validation error detected: Value at '<member path>' failed to satisfy constraint: Member must not be null". The fixed text is "1 validation error detected: Value at '" / "' failed to satisfy constraint: Member must not be null"; the single variable part is the member path taken from the request's missing member. The value that was (not) sent is never named.

Emulator: the same refusal reads "1 validation error detected: Value null at '<member path>' failed to satisfy constraint: Member must not be null" — the literal token "null" is inserted where AWS writes nothing. Seen for both 'jobName' and 'datasetArn', with and without a live dataset and S3 source in place, so it is one wording rule, not a per-member bug. This is the shared constraint-violation renderer (aws-smithy-schema-server constraints / smithy_server_runtime::render_refusal) as surfaced for Personalize; the same renderer produces the same divergence on CreateDatasetGroup.domain and CreateMetricAttribution.metricsOutputConfig.roleArn, filed separately under the `personalize` heading.

Why: a client that matches, logs or alarms on AWS's validation text (or asserts it in a contract test) sees a message AWS never emits; the code and status are right, so the divergence is invisible until the text is compared.

Fix: the shared boundary validator's violation-message builder used by this service (the required-member/"Member must not be null" rule) — emit "Value at '<path>' failed to satisfy constraint: Member must not be null" with no value token.

Traces: personalize__s3.dataset-import-job-without-dataset-arn-rejected (check line 195), personalize__s3.dataset-import-job-without-job-name-source-or-role-rejected (check line 211).

## Evidence
Expected: ('ValidationException', "1 validation error detected: Value at 'datasetArn' failed to satisfy constraint: Member must not be null")
Actual:   ('ValidationException', "1 validation error detected: Value null at 'datasetArn' failed to satisfy constraint: Member must not be null")
Same divergence for jobName: expected "Value at 'jobName' …", actual "Value null at 'jobName' …".

## Steps to Reproduce
1. With a personalize client built with Config(parameter_validation=False), call CreateDatasetImportJob omitting datasetArn (jobName, dataSource supplied).
2. Read the error: code ValidationException, message contains "Value null at 'datasetArn'" instead of "Value at 'datasetArn'".
3. Repeat omitting jobName — same extra "null" token — both before and after a real dataset plus S3 source exist.
