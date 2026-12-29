Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock.create-model-invocation-job-duplicate-name-rejected bedrock.create-model-invocation-job-token-replay-returns-the-first-job bedrock.create-model-invocation-job-token-reused-under-another-name-starts-a-second-job bedrock.list-model-invocation-jobs-item-matches-get-model-invocation-job bedrock.list-evaluation-jobs-item-matches-get-evaluation-job bedrock.ingest-content-composes-into-supplied-definition bedrock.ingest-content-with-existing-definition-merges-new-rules
Issue-Shape-Id: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Key: bedrock.create-model-invocation-job-duplicate-name-rejected|_wait#20|AssertionError|raise AssertionError(f"{what} did not happen within {budget_s:.0f}s; last read {last!r}")
Issue-Key: bedrock.create-model-invocation-job-token-replay-returns-the-first-job|_wait#17|AssertionError|raise AssertionError(f"{what} did not happen within {budget_s:.0f}s; last read {last!r}")
Issue-Key: bedrock.create-model-invocation-job-token-reused-under-another-name-starts-a-second-job|_wait#20|AssertionError|raise AssertionError(f"{what} did not happen within {budget_s:.0f}s; last read {last!r}")
Issue-Key: bedrock.list-model-invocation-jobs-item-matches-get-model-invocation-job|_wait#17|AssertionError|raise AssertionError(f"{what} did not happen within {budget_s:.0f}s; last read {last!r}")
Issue-Key: bedrock.list-evaluation-jobs-item-matches-get-evaluation-job|_wait#14|AssertionError|raise AssertionError(f"{what} did not happen within {budget_s:.0f}s; last read {last!r}")
Issue-Key: bedrock.ingest-content-composes-into-supplied-definition|run#19|AssertionError|assert overdue_vars, (
Issue-Key: bedrock.ingest-content-with-existing-definition-merges-new-rules|run#31|AssertionError|assert added, "the merged definition adds no variable from the new document"
Issue-Finder-Service: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Commit: c7c30a22ac6195e018032ecd859224424d3f2b0d

# bedrock: 3 net-new causes — stopped model-invocation jobs and evaluation jobs never leave 'Stopping', and an INGEST_CONTENT build extracts nothing from the submitted document

> _Note: this issue was identified against the code base at commit `c7c30a22ac6195e018032ecd859224424d3f2b0d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StopModelInvocationJob, StopEvaluationJob, StartAutomatedReasoningPolicyBuildWorkflow

## Description
Three independent net-new defects in the Amazon Bedrock control plane, each grounded in its own failing behavioral checks of this suite. None of these checks is marked ALREADY FILED or OWNED by the replay report. All three must be closed before submitting.

Related but NOT covering these: 20261225T150642Z-bedrock-3-net-new-causes-duplicate-prompt-router.md (its Cause 2 concerns an automated evaluation job that never reaches Completed on the happy path, i.e. forward progress of a RUNNING job, not the stop transition in Cause 2 below); 20261219T092856Z-bedrock-build-workflow-result-assets-are-a-static.md and 20261226T213846Z-bedrock-5-net-new-automated-reasoning-build-workflow.md (the former concerns the structure of assets of builds that do complete and the application of refine/rename ANNOTATIONS; the latter's Cause 1 concerns builds that never leave SCHEDULED). In Cause 3 below the build does reach COMPLETED and the asset IS projected from the supplied definition — what is missing is any extraction from the ingested document, which no open issue describes.

Cause 1 of 3: StopModelInvocationJob moves a batch-inference job to 'Stopping' and the job never advances to 'Stopped'.
  AWS:      Smithy (services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice): StopModelInvocationJob POST /model-invocation-job/{jobIdentifier}/stop answers 200 with an empty body; ModelInvocationJobStatus enumerates Submitted | InProgress | Completed | Failed | Stopping | Stopped | PartiallyCompleted | Expired | Validating | Scheduled, i.e. 'Stopping' is an intermediate status and 'Stopped' is the terminal one a stop request leads to. Recorded behavior: after an accepted StopModelInvocationJob, GetModelInvocationJob / ListModelInvocationJobs report the job as 'Stopped' without any further client call, within the checks' polling budgets, and the listed summary then agrees field-for-field with the Get response.
  Emulator: GetModelInvocationJob keeps answering status 'Stopping' for the whole polling budget after the stop is accepted (HTTP 200). processedRecordCount/successRecordCount/errorRecordCount stay 0 and lastModifiedTime stops advancing, so no client call can ever observe a terminal status. Across four checks the last read is always {'status': 'Stopping'} — the transition out of 'Stopping' is never performed.
  Why:      every client that stops a batch-inference job and waits for it to settle (to release its input/output prefixes, to delete the IAM role, or just to confirm the cancellation) waits forever; code that branches on the terminal set (Stopped / Completed / PartiallyCompleted / Failed / Expired) never takes any branch, and teardown paths that gate on terminality deadlock.
  Fix:      the model-invocation-job state progression behind StopModelInvocationJob in the bedrock control-plane crate — the stop must drive the job to its terminal 'Stopped' status (updating lastModifiedTime) rather than parking it in the intermediate 'Stopping' status, and GetModelInvocationJob / ListModelInvocationJobs must then report it.
  Traces:   bedrock.create-model-invocation-job-duplicate-name-rejected, bedrock.create-model-invocation-job-token-replay-returns-the-first-job, bedrock.create-model-invocation-job-token-reused-under-another-name-starts-a-second-job, bedrock.list-model-invocation-jobs-item-matches-get-model-invocation-job.

Cause 2 of 3: StopEvaluationJob moves an automated evaluation job to 'Stopping' and the job never advances to 'Stopped'.
  AWS:      Smithy: StopEvaluationJob POST /evaluation-job/{jobIdentifier}/stop answers 200 with an empty body; EvaluationJobStatus enumerates InProgress | Completed | Failed | Stopping | Stopped | Deleting, so 'Stopping' is intermediate and 'Stopped' is where a stopped job settles. Recorded behavior: after an accepted StopEvaluationJob the job reports status 'Stopped' on GetEvaluationJob, and the ListEvaluationJobs summary for it agrees on jobArn, jobName, status, creationTime, jobType ('Automated') and applicationType ('ModelEvaluation').
  Emulator: GetEvaluationJob keeps answering status 'Stopping' for the whole polling budget after the accepted stop; the job never becomes 'Stopped', so the list/get agreement assertions downstream are never reachable.
  Why:      a client that cancels a model-evaluation job cannot tell that the cancellation finished; a wait-for-terminal loop over the evaluation-job status set never exits, and any workflow that purges or re-submits after a stop is blocked.
  Fix:      the evaluation-job state progression behind StopEvaluationJob in the bedrock control-plane crate — the stop must drive the job to the terminal 'Stopped' status and both GetEvaluationJob and the ListEvaluationJobs summary must report it.
  Traces:   bedrock.list-evaluation-jobs-item-matches-get-evaluation-job.

Cause 3 of 3: an INGEST_CONTENT build workflow extracts nothing from the submitted document — the POLICY_DEFINITION asset is only the supplied starting definition.
  AWS:      Smithy: StartAutomatedReasoningPolicyBuildWorkflow POST /automated-reasoning-policies/{policyArn}/build-workflows/{buildWorkflowType}/start takes buildWorkflowType=INGEST_CONTENT with a required sourceContent (AutomatedReasoningPolicyBuildWorkflowSource) carrying an optional policyDefinition beside workflowContent.documents[{document, documentContentType, documentName, documentDescription}]; GetAutomatedReasoningPolicyBuildWorkflowResultAssets?assetType=POLICY_DEFINITION returns the built AutomatedReasoningPolicyDefinition (types, variables, rules). Per the AWS documentation for creating an Automated Reasoning policy (https://docs.aws.amazon.com/bedrock/latest/userguide/create-automated-reasoning-policy.html), ingesting source documents is what DERIVES the policy's variables and rules from natural-language content; when a starting policyDefinition is supplied as well, the build keeps that definition's types, variables and rules unchanged and adds what it extracts from the document on top of them. Recorded behavior: the completed build's POLICY_DEFINITION asset carries, besides the supplied definition, at least one new variable expressing a concept of the submitted document and at least one new rule whose expression references such a new variable.
  Emulator: the build does reach COMPLETED and the supplied definition is preserved, but the asset contains ONLY the supplied definition — not one variable or rule is derived from the document. With a starting definition of variables borrowerTier/loanPeriodDays plus one rule, and a document stating the overdue-item rules, the built definition's variables are exactly ['borrowerTier', 'loanPeriodDays'] (no variable carrying the document's concept, and consequently no added rule using one). The same happens when the policy's own exported current definition is submitted with a further document: the merged definition adds no variable from the new document.
  Why:      document ingestion is the entire purpose of INGEST_CONTENT; a client that uploads policy prose and reads the built definition back gets its own input echoed and concludes the service extracted nothing from its document, so no policy can be authored from source content against this emulator. The build reporting COMPLETED makes the silence indistinguishable from a document that genuinely contained no rules.
  Fix:      the INGEST_CONTENT branch of the StartAutomatedReasoningPolicyBuildWorkflow handler and the build-workflow state behind the POLICY_DEFINITION projection — the ingested documents must contribute types/variables/rules to the definition the asset is projected from, not just the sourceContent.policyDefinition that was passed in.
  Traces:   bedrock.ingest-content-composes-into-supplied-definition, bedrock.ingest-content-with-existing-definition-merges-new-rules.

## Evidence
Cause 1 — model-invocation jobs stay 'Stopping' (four checks, HTTP 200 on every call; only the state transition is missing):
  bedrock.create-model-invocation-job-duplicate-name-rejected:
    expected: after StopModelInvocationJob on each job, GetModelInvocationJob(jobIdentifier).status == 'Stopped'
    actual:   AssertionError: each job reaching Stopped did not happen within -90s; last read 'Stopping'
  bedrock.create-model-invocation-job-token-replay-returns-the-first-job:
    expected: GetModelInvocationJob reaches status 'Stopped'
    actual:   AssertionError: the job reaching Stopped did not happen within -60s; last read {... 'status': 'Stopping', 'processedRecordCount': 0, 'successRecordCount': 0, 'errorRecordCount': 0 ...}
  bedrock.create-model-invocation-job-token-reused-under-another-name-starts-a-second-job:
    expected: both jobs reach status 'Stopped'
    actual:   AssertionError: each job reaching Stopped did not happen within -90s; last read {... 'status': 'Stopping' ...}
  bedrock.list-model-invocation-jobs-item-matches-get-model-invocation-job:
    expected: GetModelInvocationJob reaches 'Stopped' and the ListModelInvocationJobs summary agrees with it
    actual:   AssertionError: the job reaching Stopped did not happen within -60s; last read {... 'status': 'Stopping' ...}
  (the job ARNs, names, tokens, request ids, timestamps and bucket names in those reads are per-run values; the requirement is the status reaching 'Stopped'.)

Cause 2 — evaluation job stays 'Stopping':
  bedrock.list-evaluation-jobs-item-matches-get-evaluation-job:
    expected: after StopEvaluationJob, GetEvaluationJob(jobIdentifier).status == 'Stopped' (and the ListEvaluationJobs entry agreeing on jobArn/jobName/status/creationTime/jobType='Automated'/applicationType='ModelEvaluation')
    actual:   AssertionError: the job reaching Stopped did not happen within -181s; last read {... 'status': 'Stopping', 'jobType': 'Automated' ...} — HTTP 200, status never leaves 'Stopping', so the list/get comparison is never reached.

Cause 3 — INGEST_CONTENT derives nothing from the document (build COMPLETED, HTTP 200 on the asset read):
  bedrock.ingest-content-composes-into-supplied-definition:
    submitted: sourceContent={policyDefinition: {types:[MembershipTier], variables:[borrowerTier, loanPeriodDays], rules:[LIBLOAN00001]}, workflowContent:{documents:[{document: the library overdue-rules text, documentContentType:'txt', documentName:…, documentDescription:…}]}}
    expected: the built POLICY_DEFINITION keeps the supplied types/variables/rule AND adds at least one variable carrying the document's overdue concept plus at least one rule referencing it
    actual:   AssertionError: no added variable carries the document's overdue concept; built variables ['borrowerTier', 'loanPeriodDays'] — i.e. the asset is exactly the submitted definition
  bedrock.ingest-content-with-existing-definition-merges-new-rules:
    submitted: the policy's own ExportAutomatedReasoningPolicyVersion definition plus a second document (indoor bicycle-room rules)
    expected: every existing type/variable/rule unchanged AND at least one new variable from the new document, used by at least one new rule
    actual:   AssertionError: the merged definition adds no variable from the new document

## Steps to Reproduce
Cause 1 (model-invocation job): create an S3 bucket with a 100-record .jsonl input under in/records.jsonl and an IAM role Bedrock may assume; call CreateModelInvocationJob(jobName, roleArn, clientRequestToken, modelId='arn:aws:bedrock:<region>::foundation-model/amazon.titan-embed-text-v2:0', inputDataConfig={'s3InputDataConfig':{'s3Uri':'s3://<bucket>/in/records.jsonl'}}, outputDataConfig={'s3OutputDataConfig':{'s3Uri':'s3://<bucket>/results/'}}); then StopModelInvocationJob(jobIdentifier=<jobArn>) and poll GetModelInvocationJob(jobIdentifier=<jobArn>). Observe status stays 'Stopping' indefinitely and never becomes 'Stopped'.

Cause 2 (evaluation job): create a bucket with dataset/facts.jsonl and a role; CreateEvaluationJob(jobName, roleArn, evaluationConfig={'automated':{'datasetMetricConfigs':[{'taskType':'QuestionAndAnswer','dataset':{'name':'FactsSet','datasetLocation':{'s3Uri':'s3://<bucket>/dataset/facts.jsonl'}},'metricNames':['Builtin.Accuracy']}]}}, inferenceConfig={'models':[{'bedrockModel':{'modelIdentifier':'arn:aws:bedrock:<region>::foundation-model/amazon.nova-lite-v1:0'}}]}, outputDataConfig={'s3Uri':'s3://<bucket>/report/'}); then StopEvaluationJob(jobIdentifier=<jobArn>) and poll GetEvaluationJob(jobIdentifier=<jobArn>). Observe status stays 'Stopping' and never becomes 'Stopped'.

Cause 3 (ingest): CreateAutomatedReasoningPolicy (with or without a policyDefinition), then StartAutomatedReasoningPolicyBuildWorkflow(policyArn, buildWorkflowType='INGEST_CONTENT', sourceContent={'policyDefinition': <a starting definition, or the policy's exported current definition>, 'workflowContent': {'documents': [{'document': <plain-text rules the document states>, 'documentContentType': 'txt', 'documentName': <name>, 'documentDescription': <text>}]}}); poll GetAutomatedReasoningPolicyBuildWorkflow until COMPLETED, then GetAutomatedReasoningPolicyBuildWorkflowResultAssets(policyArn, buildWorkflowId, assetType='POLICY_DEFINITION'). Compare the asset's variables/rules with the submitted definition: they are identical, with nothing derived from the document.
