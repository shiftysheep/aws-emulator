Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock.e2e-evaluation-job-runs-and-is-purged
Issue-Shape-Id: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Key: bedrock.e2e-evaluation-job-runs-and-is-purged|_poll_until#12|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Commit: e07ba2bf14c3d4e7d77ced26db019cb0f1268742

# bedrock: the end-to-end evaluation-job lifecycle is never observable — an accepted job is still InProgress on the first read, so Completed, its S3 output and the BatchDeleteEvaluationJob purge are never reached

> _Note: this issue was identified against the code base at commit `e07ba2bf14c3d4e7d77ced26db019cb0f1268742`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetEvaluationJob

## Description
One net-new root cause in the evaluation-job lifecycle; it must be closed before submitting.

Cause 1 of 1: an accepted automated evaluation job is not reported in a terminal status by the first read that follows CreateEvaluationJob, so the whole documented lifecycle (Completed -> retrievable output under outputDataConfig.s3Uri -> BatchDeleteEvaluationJob purge -> absent from GetEvaluationJob/ListEvaluationJobs) is never observed and the check is killed on the suite's 60s per-check budget.
Failing check id: bedrock.e2e-evaluation-job-runs-and-is-purged.

AWS: recorded behavior only for the timing; the model states the shape. Smithy: GetEvaluationJob.status targets EvaluationJobStatus (Completed | Deleting | Failed | InProgress | Stopped | Stopping) and is **required**; CreateEvaluationJob answers 202 with jobArn (EvaluationJobArn, ^arn:aws(-[^:]+)?:bedrock:[a-z0-9-]{1,20}:[0-9]{12}:evaluation-job/[a-z0-9]{12}$). An automated job configured with a built-in dataset (datasetMetricConfigs[].dataset.name = Builtin.<Dataset>, taskType QuestionAndAnswer, metricNames Builtin.Accuracy) and a single bedrockModel progresses InProgress -> Completed, leaves at least one retrievable object under the outputDataConfig.s3Uri prefix, and BatchDeleteEvaluationJob then reports errors: [] with evaluationJobs[].jobIdentifier echoing the BARE job id (the last ARN segment, [a-z0-9]{12}) rather than the ARN that was passed in; after the purge GetEvaluationJob answers ResourceNotFoundException (HTTP 404) and ListEvaluationJobs no longer carries the job's jobArn. Those identifiers, bucket names and prefixes are per-run values; the progression, the presence of an output object, the bare-id echo and the post-purge 404 are the requirement.

Emulator: none of that is ever observed — the check ends with "Check timed out after 60.0s" having asserted nothing past the create. Hypothesis, grounded in the checkout rather than in the replay output: CreateEvaluationJob performs the run inline (before it answers) but stores the record with status InProgress and a completion due only EVALUATION_JOB_COMPLETE_AFTER (a 3-second span) later, and GetEvaluationJob only materialises the transition the clock has already made due — so the first read taken immediately after the 202 still reports InProgress, the check's terminal-status poll sleeps its 60-second interval, and the budget expires before anything else runs. GetEvaluationJob's own handler documentation asserts the opposite of that span ("the FIRST read taken after the create reports the terminal status that run ended in"), so the handler's contract and the configured span disagree. The one other path to an identical 60s timeout is a refused create: the check retries CreateEvaluationJob for 60s on AccessDeniedException/ValidationException, so a create refused by the iam:PassRole or model-resolution step would present the same way. Either way the defect lives in the same CreateEvaluationJob/GetEvaluationJob pair and the fix must make this lifecycle observable.

Why: a client following the documented evaluation workflow — create, poll to a terminal status, read the results out of S3, batch-delete, confirm the purge — can never get past the poll against this emulator; every downstream behaviour (the Completed status, the output objects, the batch-delete response shape with its bare job id, and the post-purge ResourceNotFoundException/ListEvaluationJobs absence) is unreachable, so none of it is exercised at all. This is distinct from the already-open issue 20261216T195316Z-bedrock-s3-batch-inference-jobs-over-s3-always-end-failed.md, which covers the NAME of the scored-records object for a custom-dataset job and does not carry this check's replay key.

Fix: the evaluation job's status clock — the completion instant CreateEvaluationJob records for an accepted job and the span constant it is offset by, together with the read in GetEvaluationJob that materialises the owed transition: the run is already performed inside the create, so the terminal status that run ended in has to be reportable by the first read a client takes. If the create is instead being refused, the fix belongs in CreateEvaluationJob's model-resolution / iam:PassRole validation for an automated single-model job over a built-in dataset.

Traces: bedrock.e2e-evaluation-job-runs-and-is-purged. Relevant components in the checkout: services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice/src/ops/create_evaluation_job.rs (lines 396-470, where the record is stored InProgress with completed_due_at and the run is performed), services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice/src/state/limits.rs (line 500, EVALUATION_JOB_COMPLETE_AFTER = 3s), services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice/src/ops/get_evaluation_job.rs (lines 226-245, the overdue-run materialisation and the status it reports).

## Evidence
Expected (AWS): GetEvaluationJob on an accepted automated job settles on status "Completed"; ListObjectsV2 under the job's outputDataConfig.s3Uri prefix returns KeyCount > 0; BatchDeleteEvaluationJob answers errors: [] with an evaluationJobs entry whose jobIdentifier is the bare 12-character job id; after the purge GetEvaluationJob answers ResourceNotFoundException (HTTP 404) and the job's jobArn is absent from ListEvaluationJobs.

Actual (emulator): the check never reaches any of those assertions — the suite reports only "Error: Check timed out after 60.0s" for bedrock.e2e-evaluation-job-runs-and-is-purged. In the checkout, CreateEvaluationJob stores status = EVALUATION_JOB_STATUS_IN_PROGRESS with completed_due_at = now + EVALUATION_JOB_COMPLETE_AFTER (Duration::from_secs(3)) while performing the run inline, and GetEvaluationJob reports the stored status until that instant has passed, so the read taken straight after the 202 answers "InProgress" and the check's 60-second poll interval consumes the whole budget. The same handler's documentation states "the FIRST read taken after the create reports the terminal status that run ended in", which that span does not deliver.

## Steps to Reproduce
1. Create an S3 bucket and an IAM role trusted by bedrock.amazonaws.com with s3:PutObject/GetObject/ListBucket on that bucket and bedrock:InvokeModel.
2. CreateEvaluationJob with evaluationConfig.automated.datasetMetricConfigs = [{taskType: QuestionAndAnswer, dataset: {name: "Builtin.BoolQ"}, metricNames: ["Builtin.Accuracy"]}], inferenceConfig.models = [{bedrockModel: {modelIdentifier: arn:aws:bedrock:<region>::foundation-model/amazon.nova-lite-v1:0}}], outputDataConfig.s3Uri = s3://<bucket>/eval-output/ and the role from step 1.
3. Immediately call GetEvaluationJob(jobIdentifier=<jobArn>) once: AWS's job is asynchronous but this emulator performs the run inside the create, so the first read is expected to report a terminal status; observe that it reports "InProgress" instead, so a client polling on a long interval (the lifecycle check uses 60s) never sees the terminal status within the suite's per-check budget.
4. With the job terminal, ListObjectsV2(Bucket=<bucket>, Prefix="eval-output/") and expect KeyCount > 0.
5. BatchDeleteEvaluationJob(jobIdentifiers=[<jobArn>]) and expect errors == [] with an evaluationJobs entry whose jobIdentifier is the bare job id; then poll GetEvaluationJob to ResourceNotFoundException and confirm the jobArn is gone from ListEvaluationJobs.
