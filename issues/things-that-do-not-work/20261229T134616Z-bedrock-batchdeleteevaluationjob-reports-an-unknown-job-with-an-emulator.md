Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock.batch-delete-never-created-job-reported-in-errors-beside-deleted-job
Issue-Shape-Id: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Key: bedrock.batch-delete-never-created-job-reported-in-errors-beside-deleted-job|run#32|AssertionError|assert answer["errors"] == [
Issue-Finder-Service: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Commit: 95575a83040054b9aaf991f1bdac476cfbb5d186

# BatchDeleteEvaluationJob reports an unknown job with an emulator-authored errors[].message instead of AWS's fixed sentence

> _Note: this issue was identified against the code base at commit `95575a83040054b9aaf991f1bdac476cfbb5d186`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchDeleteEvaluationJob

## Description
Cause 1 of 1: the per-entry failure message BatchDeleteEvaluationJob puts in `errors[]` for a job identifier that names no evaluation job is written by the emulator instead of AWS's fixed sentence.

AWS: BatchDeleteEvaluationJob is a partial-success operation (Smithy: http code 202, output members `errors` -> BatchDeleteEvaluationJobErrors and `evaluationJobs` both @required; BatchDeleteEvaluationJobError carries `jobIdentifier` @required, `code` @required (documented as "A HTTP status code of the evaluation job being deleted") and `message`). A jobIdentifier that resolves to no job in the account is reported as one entry whose `jobIdentifier` is the identifier the caller sent, whose `code` is "404", and whose `message` is the fixed sentence `Unable to locate this job to delete.` — recorded behavior only for the wording; the whole message is fixed text with no variable part, and the only request-derived value in the entry is `jobIdentifier`.
Emulator: the entry carries the right `jobIdentifier` and the right `code` ("404"), but `message` is `no evaluation job answers to <job-arn> in this account` — emulator prose that additionally interpolates the ARN into the message, which AWS does not do.
Why: a client that branches on, logs or asserts the per-entry failure text (the only place the batch API states why an identifier was skipped, since the request itself answers 202) sees a sentence that never appears in AWS and that varies with the identifier, so error-text matching written against AWS fails here and text written against the emulator fails against AWS.
Fix: the per-entry error construction in the bedrock BatchDeleteEvaluationJob handler (emit the fixed AWS sentence for a not-found identifier; leave `jobIdentifier` and `code` as they are).
Traces: bedrock.batch-delete-never-created-job-reported-in-errors-beside-deleted-job.

## Evidence
Request: BatchDeleteEvaluationJob with jobIdentifiers = [<stopped job ARN>, <ARN of a job id never created>].
Expected (AWS): HTTP 202 and errors == [{"jobIdentifier": <never-created ARN>, "code": "404", "message": "Unable to locate this job to delete."}].
Actual (emulator): errors == [{'jobIdentifier': 'arn:aws:bedrock:us-west-2:000000000000:evaluation-job/9afd7ec3dc61', 'code': '404', 'message': 'no evaluation job answers to arn:aws:bedrock:us-west-2:000000000000:evaluation-job/9afd7ec3dc61 in this account'}].
The account id, Region and the 12-character job id in that body are this run's generated values; the requirement is the fixed message text "Unable to locate this job to delete." with no interpolation.
Check assertion: AssertionError: errors was [...], expected one 404 entry naming the never-created job ARN (check_bedrock_batch_delete_never_created_job_reported_in_errors_beside_deleted_job.py line 226).

## Steps to Reproduce
1. Create an evaluation job (CreateEvaluationJob with a role and an S3 output bucket) and stop it, waiting until GetEvaluationJob reports status Stopped.
2. Build a second evaluation-job ARN in the same account/Region with a 12-character job id that was never created, and confirm GetEvaluationJob answers ResourceNotFoundException for it.
3. Call BatchDeleteEvaluationJob with jobIdentifiers = [stopped ARN, never-created ARN].
4. Read `errors[0].message`: the emulator answers 'no evaluation job answers to <arn> in this account' where AWS answers 'Unable to locate this job to delete.'
