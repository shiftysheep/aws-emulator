Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock__s3.batch-inference-input-folder-is-matched-case-sensitively bedrock__s3.batch-inference-records-with-invalid-model-input-rejected-beside-successes
Issue-Key: bedrock__s3.batch-inference-input-folder-is-matched-case-sensitively|run#17|AssertionError|assert job["status"] == "Completed", f"job ended {job['status']!r}: {job.get('message')!r}"
Issue-Key: bedrock__s3.batch-inference-records-with-invalid-model-input-rejected-beside-successes|run#17|AssertionError|assert job["status"] == "Completed", (
Issue-Finder-Service: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService com.amazonaws.s3#AmazonS3
Issue-Commit: 95575a83040054b9aaf991f1bdac476cfbb5d186

# Bedrock batch inference over S3 diverges on two counts: a folder-form input s3Uri with upper-case characters is unreadable, and a job with refused records ends PartiallyCompleted instead of Completed (2 causes)

> _Note: this issue was identified against the code base at commit `95575a83040054b9aaf991f1bdac476cfbb5d186`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateModelInvocationJob

## Description
Two net-new root causes in the batch model-invocation (batch inference) data plane, both reached through CreateModelInvocationJob + GetModelInvocationJob over an S3 bucket the job's service role may read and write.

Cause 1 of 2 — a job whose inputDataConfig.s3InputDataConfig.s3Uri names a folder (prefix) containing upper-case characters cannot read its input at all. Failing check: bedrock__s3.batch-inference-input-folder-is-matched-case-sensitively.
AWS: an input s3Uri ending in `/` is a folder, and the job reads every `.jsonl` object under exactly that key prefix, matched case-sensitively — a sibling folder differing only in letter case contributes no record, and the named folder's own records are all processed. With 100 well-formed records under the named folder the job ends `Completed`, GetModelInvocationJob echoes the input s3Uri with its original case, and one `<file>.jsonl.out` plus a manifest counting totalRecordCount=successRecordCount=100, errorRecordCount=0 are written under `<output prefix>/<jobId>/`. Recorded behavior only (the model constrains only the URI shape; it says nothing about prefix matching).
Emulator: the job ends `Failed` with message `The input data at s3://<bucket>/<Folder>/ could not be read. Make sure that the object exists and that the service role has access to it, then submit the job again.` — even though S3 itself lists both case-distinct keys (`<Folder>/batch.jsonl` and `<folder>/batch.jsonl`) in that bucket and the role's inline policy allows s3:ListBucket/GetObject/PutObject on the bucket and its contents. No output object and no manifest are produced. Hypothesis: the input resolver case-folds or otherwise normalises the key prefix, so the upper-case folder key is never found; the message is AWS's own "input could not be read" sentence, so the defect is the resolution, not the wording.
Why: every batch job whose input prefix is not all lower-case fails outright on the emulator, so the documented folder form of batch inference is unusable, and the case-sensitivity contract (two folders differing only in case are two different inputs) cannot be exercised at all.
Fix: the input-object resolution of the bedrock CreateModelInvocationJob/batch-inference job runner (list and match the input key prefix byte-exactly, as S3 does).

Cause 2 of 2 — a job in which some records are refused by the model ends PartiallyCompleted where AWS ends Completed. Failing check: bedrock__s3.batch-inference-records-with-invalid-model-input-rejected-beside-successes.
AWS: records whose modelInput the model refuses come back as error rows beside the successful ones and do not change the job's terminal status: with 97 valid records and 3 whose `dimensions` the embedding model rejects, GetModelInvocationJob reports status `Completed` (Smithy: ModelInvocationJobStatus includes both Completed and PartiallyCompleted, so both are wire-legal; recorded behavior puts a per-record refusal under Completed) together with totalRecordCount=processedRecordCount=100, successRecordCount=97, errorRecordCount=3, and the output `.jsonl.out` carries one row per input record where the refused ones carry an `error` object (errorCode 400, errorMessage `Malformed input request: #: only 1 subschema matches out of 2, please reformat your input and try again.`, retryable false, expired false) and no modelOutput.
Emulator: the job's terminal status is `PartiallyCompleted` (with no `message`), so a client distinguishing "the job ran" from "the job only partly ran" is told the wrong thing; because the check stops at that status assertion, the per-record error rows, the per-record error code/message and the manifest and job counters this scenario also pins are not confirmed and should be re-checked with the same trace once the status is fixed.
Why: terminal status is the signal every batch orchestration branches on. A pipeline that treats PartiallyCompleted as a partial failure (retry, alarm, hold the downstream step) fires on the emulator for a job AWS calls Completed, and the inverse test written here would wrongly pass.
Fix: the terminal-status computation of the bedrock batch model-invocation job runner (per-record refusals belong in errorRecordCount and in the output rows, not in the job's terminal status).

## Evidence
Cause 1 — expected: GetModelInvocationJob status 'Completed' for an input s3Uri of s3://<bucket>/Harvest/ holding one batch.jsonl of 100 records, with a sibling s3://<bucket>/harvest/ that must contribute nothing. Actual: AssertionError: job ended 'Failed': 'The input data at s3://sim2real-xsvc-brcase-382ad9a02b0e/Harvest/ could not be read. Make sure that the object exists and that the service role has access to it, then submit the job again.' — the preceding ListObjectsV2 in the same check confirms S3 holds both 'Harvest/batch.jsonl' and 'harvest/batch.jsonl'. The bucket name and the folder name 'Harvest' are this run's values; the requirement is byte-exact prefix matching for any input folder.
Cause 2 — expected: status 'Completed' with manifest/job counters totalRecordCount=100, processedRecordCount=100, successRecordCount=97, errorRecordCount=3 and three error rows. Actual: AssertionError: expected a job with some refused records to end Completed, got 'PartiallyCompleted': None. The record counts (100 records, 3 bad 'dimensions' values) are the check's own figures; the requirement is that per-record refusals do not move the terminal status off Completed.

## Steps to Reproduce
Cause 1: create a bucket; PutObject 'Harvest/batch.jsonl' and 'harvest/batch.jsonl', each 100 JSON lines of {recordId, modelInput} for amazon.titan-embed-text-v2:0; create a role trusting bedrock.amazonaws.com with s3:GetObject/PutObject/ListBucket on that bucket; call CreateModelInvocationJob with inputDataConfig.s3InputDataConfig.s3Uri = s3://<bucket>/Harvest/ and outputDataConfig s3://<bucket>/results/; poll GetModelInvocationJob — it ends Failed with the input-unreadable message instead of Completed.
Cause 2: in a second bucket PutObject 'in/mixed.jsonl' with 97 records whose modelInput has dimensions 256 and 3 whose dimensions is 7 (a value the model rejects); submit CreateModelInvocationJob for amazon.titan-embed-text-v2:0 with that file as input and s3://<bucket>/out/ as output; poll GetModelInvocationJob — the terminal status is PartiallyCompleted where AWS reports Completed.
