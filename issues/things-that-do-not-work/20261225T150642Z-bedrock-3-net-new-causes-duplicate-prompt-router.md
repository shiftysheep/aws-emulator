Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock.create-prompt-router-duplicate-name-conflict-rejected bedrock.e2e-evaluation-job-runs-and-is-purged bedrock.test-results-list-pages-each-run-test-case
Issue-Shape-Id: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Key: bedrock.create-prompt-router-duplicate-name-conflict-rejected|run#8|AssertionError|assert code == "ValidationException", f"expected ValidationException, got {code!r}"
Issue-Key: bedrock.e2e-evaluation-job-runs-and-is-purged|_poll_until#12|Timeout|time.sleep(interval_s)
Issue-Key: bedrock.test-results-list-pages-each-run-test-case|run#20|AssertionError|assert finding == expected, f"test case {case_id} found {finding!r}, the policy forces {expected!r}"
Issue-Finder-Service: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Commit: d84d26780f19fe3d9119c1a7648116224380adea

# bedrock: 3 net-new causes — duplicate prompt-router name refused as ConflictException, the automated evaluation-job end-to-end flow never reaches a verdict, and test-result findings are not projected from the policy

> _Note: this issue was identified against the code base at commit `d84d26780f19fe3d9119c1a7648116224380adea`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePromptRouter, CreateEvaluationJob, ListAutomatedReasoningPolicyTestResults

## Description
Three independent defects in the Amazon Bedrock control plane, each grounded in its own failing behavioral check. They are listed here as one work item for the one service; all three must be closed before submitting.

Cause 1 of 3: CreatePromptRouter refuses a duplicate router name with the wrong modelled error and the wrong message.
  AWS:      Smithy: CreatePromptRouter (POST /prompt-routers) models both ConflictException (400) and ValidationException (400); promptRouterName is @required with @length 1..64 and @pattern ^([0-9a-zA-Z][ _-]?)+$. Recorded behavior: creating a router whose promptRouterName is already taken is refused with error code ValidationException and the message "Failed to create the resource because the prompt router with name <promptRouterName> already exists." — the fixed text is "Failed to create the resource because the prompt router with name " + " already exists.", and the only variable part is the promptRouterName taken verbatim from the request. The refusal leaves exactly one router under that name, unchanged (its routingCriteria keeps the first create's value).
  Emulator: the second create is refused with error code 'ConflictException' instead of 'ValidationException' (the check asserted on the code and never reached the message assertion, so the message is unverified and must be made to match the sentence above as well).
  Why:      a client that branches on the error code — retrying or renaming on ValidationException, and treating ConflictException as a transient/racing condition to retry — takes the wrong branch, and botocore error-code matchers written against AWS never fire.
  Fix:      the duplicate-name pre-condition in the CreatePromptRouter handler / its validation: select the ValidationException variant with AWS's "already exists" sentence rather than ConflictException.
  Traces:   bedrock.create-prompt-router-duplicate-name-conflict-rejected

Cause 2 of 3: the automated evaluation-job end-to-end flow never reaches a verdict — CreateEvaluationJob → Completed → S3 output → BatchDeleteEvaluationJob purge stalls until the check's budget expires.
  AWS:      Smithy: CreateEvaluationJob (POST /evaluation-jobs, 202) takes an automated evaluationConfig (datasetMetricConfigs with taskType QuestionAndAnswer, dataset Builtin.BoolQ, metricNames Builtin.Accuracy), an inferenceConfig naming a foundation-model ARN, an outputDataConfig.s3Uri, and answers a jobArn matching ^arn:aws(-[^:]+)?:bedrock:[a-z0-9-]{1,20}:[0-9]{12}:evaluation-job/[a-z0-9]{12}$; the submission is accepted (202) and the job then progresses InProgress → Completed, writes result objects under the output prefix, and BatchDeleteEvaluationJob purges it so GetEvaluationJob answers ResourceNotFoundException and ListEvaluationJobs stops returning it. Recorded behavior only for the per-stage timing; AWS accepts the submission promptly and does not refuse it with ValidationException/AccessDeniedException.
  Emulator: the check makes no progress and is killed at the 60s harness budget. The two stages that can hold it are (a) CreateEvaluationJob being refused with a retryable ValidationException/AccessDeniedException, which the check re-submits in a bounded loop, so the submission never returns a jobArn, and (b) an accepted job that never leaves its non-terminal status, so the poll for Completed/Failed/Stopped never settles. Hypothesis: the foundation-model identifier arn:aws:bedrock:<region>::foundation-model/amazon.nova-lite-v1:0 does not resolve in the published catalog this handler checks before accepting the submission, so every re-submission is refused — compare the open issue 20261224T140434Z-bedrock-the-published-foundation-model-catalog-offers-no.md, which records the same catalog gap for batch inference; neither that issue nor any other open issue is recorded as owning this check.
  Why:      every client that runs a model evaluation — submit, wait for Completed, read the results from S3, then purge with BatchDeleteEvaluationJob — hangs or is refused on the very first call against this emulator; no evaluation workflow can be exercised at all.
  Fix:      CreateEvaluationJob's model-resolution/validation step and the evaluation-job state in the control-plane crate (the clock that moves a job out of its non-terminal status and the run that writes the output objects), so an automated QuestionAndAnswer evaluation over a catalogued on-demand text model is accepted with 202 and settles Completed with retrievable output.
  Traces:   bedrock.e2e-evaluation-job-runs-and-is-purged

Cause 3 of 3: a test workflow's results are not projected from the policy's rules — every aggregatedTestFindingsResult is NO_TRANSLATION.
  AWS:      Smithy: AutomatedReasoningPolicyTestResult.aggregatedTestFindingsResult targets AutomatedReasoningCheckResult, whose values are VALID | INVALID | SATISFIABLE | IMPOSSIBLE | TRANSLATION_AMBIGUOUS | TOO_COMPLEX | NO_TRANSLATION; testRunResult is AutomatedReasoningPolicyTestRunResult. After StartAutomatedReasoningPolicyTestWorkflow runs a policy's test cases, each listed result carries the finding the policy's own rules force for that guard content: guard content that contradicts a rule aggregates INVALID, content consistent with but not entailed by it aggregates SATISFIABLE, and a result whose finding equals the test case's expectedAggregatedFindingsResult has testRunResult PASSED.
  Emulator: for a policy holding the single rule (=> mayRide hasHelmet) over BOOL variables hasHelmet/mayRide, the test case "A cyclist without a helmet was allowed to ride on the track." (expected INVALID) comes back with aggregatedTestFindingsResult 'NO_TRANSLATION' — the emulator never translates the guard content against the policy definition, so no test case can ever match its expectation and testRunResult can never be PASSED.
  Why:      Automated Reasoning exists to tell a client whether its policy actually forces the conclusions it claims; a constant NO_TRANSLATION makes every policy look untranslatable and turns every regression test suite built on test cases red regardless of the policy.
  Fix:      the test-result projection/state behind StartAutomatedReasoningPolicyTestWorkflow, ListAutomatedReasoningPolicyTestResults and GetAutomatedReasoningPolicyTestResult: derive each finding from the stored policy definition and the test case's guard content and confidenceThreshold instead of emitting a constant. The open issues 20261217T172103Z-bedrock-getautomatedreasoningpolicytestresult-never-evaluates-the-test-case-every-finding.md and 20261224T231403Z-bedrock-read-responses-are-emulator-authored-rather-than.md describe neighbouring symptoms, but neither is recorded as owning this check's replay key.
  Traces:   bedrock.test-results-list-pages-each-run-test-case

## Evidence
Cause 1 — bedrock.create-prompt-router-duplicate-name-conflict-rejected:
  expected: error code 'ValidationException' with message "Failed to create the resource because the prompt router with name <name> already exists."
  actual:   AssertionError: expected ValidationException, got 'ConflictException'

Cause 2 — bedrock.e2e-evaluation-job-runs-and-is-purged:
  expected: CreateEvaluationJob accepted (202) with a jobArn, GetEvaluationJob reaching status 'Completed', objects under the s3Uri prefix, BatchDeleteEvaluationJob purging the job (GetEvaluationJob → ResourceNotFoundException, job absent from ListEvaluationJobs).
  actual:   Check timed out after 60.0s — the flow never gets past the submit/complete stage, so none of the later assertions were ever reached.

Cause 3 — bedrock.test-results-list-pages-each-run-test-case:
  policy definition: variables hasHelmet (BOOL), mayRide (BOOL); rule RULEHELMET01 = (=> mayRide hasHelmet)
  test case guard content: "A cyclist without a helmet was allowed to ride on the track.", expectedAggregatedFindingsResult=INVALID, confidenceThreshold=0.6
  expected: aggregatedTestFindingsResult 'INVALID' and testRunResult 'PASSED'
  actual:   AssertionError: test case 0000016S21ZX found 'NO_TRANSLATION', the policy forces 'INVALID'

## Steps to Reproduce
Cause 1: bedrock.list_prompt_routers(type='default') to borrow a default router's models/fallbackModel; create_prompt_router(promptRouterName=N, models=..., routingCriteria={'responseQualityDifference': 10.0}, fallbackModel=...); call create_prompt_router again with the SAME promptRouterName and routingCriteria={'responseQualityDifference': 20.0}. Observe the error code and message of the refusal.

Cause 2: create an S3 bucket and an IAM role Bedrock may assume; create_evaluation_job(jobName=..., roleArn=..., evaluationConfig={'automated': {'datasetMetricConfigs': [{'taskType': 'QuestionAndAnswer', 'dataset': {'name': 'Builtin.BoolQ'}, 'metricNames': ['Builtin.Accuracy']}]}}, inferenceConfig={'models': [{'bedrockModel': {'modelIdentifier': 'arn:aws:bedrock:<region>::foundation-model/amazon.nova-lite-v1:0'}}]}, outputDataConfig={'s3Uri': 's3://<bucket>/eval-output/'}); then poll get_evaluation_job for a terminal status, list the output prefix, and batch_delete_evaluation_job. Observe that the submission is refused (or the job never settles) so the flow never completes.

Cause 3: create_automated_reasoning_policy with a definition holding BOOL variables hasHelmet/mayRide and the rule (=> mayRide hasHelmet); start_automated_reasoning_policy_build_workflow(buildWorkflowType='IMPORT_POLICY', sourceContent={'policyDefinition': ...}) and wait for COMPLETED; create_automated_reasoning_policy_test_case(guardContent='A cyclist without a helmet was allowed to ride on the track.', expectedAggregatedFindingsResult='INVALID', confidenceThreshold=0.6) and a second consistent case expecting SATISFIABLE; start_automated_reasoning_policy_test_workflow(policyArn=..., buildWorkflowId=...) with no testCaseIds; page list_automated_reasoning_policy_test_results(maxResults=1) and read aggregatedTestFindingsResult/testRunResult on each result.
