Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock.ingested-source-document-returned-with-fidelity-report bedrock.fidelity-report-build-without-definition-rejected bedrock.second-build-workflow-while-one-runs-rejected bedrock.third-build-workflow-on-policy-rejected bedrock.refine-policy-ingest-content-annotation-rejected bedrock.prompt-optimization-job-without-output-config-rejected
Issue-Shape-Id: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Key: bedrock.ingested-source-document-returned-with-fidelity-report|_until_ended#8|AssertionError|raise AssertionError(f"build workflow still {seen['status']!r} when the check ran out of time")
Issue-Key: bedrock.fidelity-report-build-without-definition-rejected|_finish#12|AssertionError|raise AssertionError(f"fidelity build still {now!r} when time ran out")
Issue-Key: bedrock.second-build-workflow-while-one-runs-rejected|_code_and_message#6|AssertionError|raise AssertionError(f"expected a refusal, the call was accepted: {accepted!r}")
Issue-Key: bedrock.third-build-workflow-on-policy-rejected|run#14|AssertionError|assert got == ("ServiceQuotaExceededException", full), (
Issue-Key: bedrock.refine-policy-ingest-content-annotation-rejected|run#8|AssertionError|assert (code, message) == ("ValidationException", (
Issue-Key: bedrock.prompt-optimization-job-without-output-config-rejected|run#11|AssertionError|assert got == expected, (
Issue-Finder-Service: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Commit: 5cad78f432934c0934c94132b058823bbe1c5fe2

# bedrock: 5 net-new automated-reasoning build-workflow and validation causes — started builds never leave SCHEDULED, a concurrent second build is accepted, and three refusal messages are emulator-worded

> _Note: this issue was identified against the code base at commit `5cad78f432934c0934c94132b058823bbe1c5fe2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartAutomatedReasoningPolicyBuildWorkflow

## Description
Five distinct net-new defects in the bedrock control plane, all grounded in failing behavioral checks of this suite. None is marked ALREADY FILED or OWNED by the replay report. The existing open issues 20261219T092856Z-bedrock-build-workflow-result-assets-are-a-static.md and 20261219T115617Z-bedrock-automated-reasoning-build-workflow-result-assets-are.md concern the CONTENT of result assets of builds that do complete; they do not cover a build that never completes, nor any of the refusals below. 20261223T164617Z-bedrock-error-responses-diverge-in-constraint-order-message.md and 20261224T231403Z-bedrock-multi-constraint-validationexception-messages-order-length-before.md concern constraint ORDERING in multi-constraint messages, not the single-member null template in Cause 5.

Cause 1 of 5: a started automated-reasoning build workflow never leaves SCHEDULED.
AWS: Smithy — StartAutomatedReasoningPolicyBuildWorkflow (POST /automated-reasoning-policies/{policyArn}/build-workflows/{buildWorkflowType}/start) returns a buildWorkflowId, and GetAutomatedReasoningPolicyBuildWorkflow returns a required `status` of AutomatedReasoningPolicyBuildWorkflowStatus. AWS advances a started build through its scheduled/running states to a terminal status (COMPLETED, FAILED or CANCELLED) without any further client call; a successful INGEST_CONTENT or GENERATE_FIDELITY_REPORT build settles COMPLETED and its result assets become readable. Recorded behavior shows the terminal settle happening within the checks' polling budgets (300 s and 60 s respectively).
Emulator: GetAutomatedReasoningPolicyBuildWorkflow keeps answering status 'SCHEDULED' for the whole polling budget. For an INGEST_CONTENT build whose single document carries a documentDescription the status is still 'SCHEDULED' after the 300 s budget; for a GENERATE_FIDELITY_REPORT build started with sourceContent.policyDefinition plus workflowContent.generateFidelityReportContent.documents the status is still 'SCHEDULED' when the budget runs out. The build is therefore never COMPLETED and no ASSET_MANIFEST / SOURCE_DOCUMENT / FIDELITY_REPORT asset is ever reachable.
Why: a client that starts a build and polls GetAutomatedReasoningPolicyBuildWorkflow for a terminal status hangs forever, and every downstream step (reading the source document back, grounding a fidelity report, deleting the policy once idle) is unreachable. This masks the whole build-workflow surface behind a liveness bug rather than a fidelity one.
Fix: the state transition that advances a build workflow out of SCHEDULED in the StartAutomatedReasoningPolicyBuildWorkflow handler's state/progression logic — the progression must cover every buildWorkflowType and every accepted sourceContent shape, not only the ones already exercised.
Traces: bedrock.ingested-source-document-returned-with-fidelity-report ("build workflow still 'SCHEDULED' when the check ran out of time"), bedrock.fidelity-report-build-without-definition-rejected ("fidelity build still 'SCHEDULED' when time ran out").

Cause 2 of 5: a second build workflow started while one is already in progress is accepted instead of refused with ResourceInUseException.
AWS: Smithy — StartAutomatedReasoningPolicyBuildWorkflow models ResourceInUseException (client error, HTTP 400). A policy runs at most one build workflow at a time: while one build is in progress a further start on the same policyArn is refused with HTTP 400 ResourceInUseException and adds no workflow to the policy; once the running build is cancelled and has settled CANCELLED, the identical start is accepted. The message's fixed text is "Existing build workflow in progress for policy arn: " followed by the ARN of the busy policy taken from the request (its account, Region and resource id come from the policy, not from any recording).
Emulator: the second StartAutomatedReasoningPolicyBuildWorkflow on the same policy is accepted and returns a fresh buildWorkflowId (HTTP 200) — no refusal at all, leaving two concurrent build workflows on one policy.
Why: a client that relies on the single-build-at-a-time invariant (and on ResourceInUseException to serialize its own work) sees concurrent builds succeed here and fail in AWS, and its retry/back-off path for ResourceInUseException is never exercised.
Fix: a busy-policy pre-condition in the StartAutomatedReasoningPolicyBuildWorkflow handler's validation, checked against the policy's build-workflow state before a new workflow is minted.
Traces: bedrock.second-build-workflow-while-one-runs-rejected.

Cause 3 of 5: the per-policy build-workflow quota refusal message is emulator-authored.
AWS: Smithy — StartAutomatedReasoningPolicyBuildWorkflow models ServiceQuotaExceededException (client error, HTTP 400). When the policy already holds the maximum number of build workflows, the start is refused with that code and the message "Exceeded maximum number of build workflows allowed: <n>", whose fixed text is "Exceeded maximum number of build workflows allowed: " and whose only variable part is the bound <n> (the number of workflows the policy already holds).
Emulator: the code is right but the message is rewritten as "automated reasoning policy <policyArn> already holds the maximum of <n> build workflows; delete one or request a quota increase" — different fixed text, and it interpolates the policy ARN, which AWS's message does not carry.
Why: a client or operator matching on AWS's quota wording (or parsing the bound out of it) does not recognize the refusal; the quota is reported in a form no AWS SDK sample or runbook expects.
Fix: the ServiceQuotaExceededException message template in the StartAutomatedReasoningPolicyBuildWorkflow handler's validation.
Traces: bedrock.third-build-workflow-on-policy-rejected.

Cause 4 of 5: a REFINE_POLICY build carrying an ingestContent repair annotation is refused with the generic workflow-content message instead of AWS's annotation-type message.
AWS: Smithy — AutomatedReasoningPolicyAnnotation is a union whose members are the supported repair annotation types; an ingestContent annotation is not one that policy repair accepts, so StartAutomatedReasoningPolicyBuildWorkflow with buildWorkflowType=REFINE_POLICY and workflowContent.policyRepairAssets.annotations=[{ingestContent:{...}}] is refused with HTTP 400 ValidationException and the message "ingestContent is not a supported annotation type for policy repair". The fixed text names the offending annotation member ("ingestContent", taken from the request's union member) and the workflow it is unsupported for.
Emulator: the same request is refused with ValidationException but the message is the generic "Invalid content for workflow type." — it names neither the annotation member nor policy repair.
Why: a client cannot tell from the refusal WHICH annotation in its list the service rejected, so a multi-annotation repair request gives no actionable diagnosis; code matching on AWS's wording does not match.
Fix: the annotation-type validation in the StartAutomatedReasoningPolicyBuildWorkflow handler for REFINE_POLICY, which must emit a per-member message rather than falling through to the generic workflow-content template.
Traces: bedrock.refine-policy-ingest-content-annotation-rejected.

Cause 5 of 5: the missing-required-member ValidationException template inserts "null" into the subject phrase.
AWS: Smithy — CreateAdvancedPromptOptimizationJob.outputConfig is @required (target AdvancedPromptOptimizationOutputConfig); omitting it is refused with HTTP 400 ValidationException and the message "1 validation error detected: Value at 'outputConfig' failed to satisfy constraint: Member must not be null". Its fixed text is "<count> validation error(s) detected: Value at '<member>' failed to satisfy constraint: Member must not be null", whose variable parts are the error count and the member name from the request; AWS's null-member form says "Value at", with no value interpolated.
Emulator: answers ValidationException with "1 validation error detected: Value null at 'outputConfig' failed to satisfy constraint: Member must not be null" — the extra token "null" after "Value".
Why: a client comparing the refusal text to AWS's (in a test, a log matcher or a user-facing surface) sees a message AWS never produces; because the template is shared, every missing-required-member refusal of this service carries the same wrong wording.
Fix: the missing-required-member branch of the shared ValidationException message builder used by this service's request validation.
Traces: bedrock.prompt-optimization-job-without-output-config-rejected.

## Evidence
Cause 1 — bedrock.ingested-source-document-returned-with-fidelity-report:
  expected: GetAutomatedReasoningPolicyBuildWorkflow status reaches COMPLETED for the INGEST_CONTENT build
  actual:   AssertionError: build workflow still 'SCHEDULED' when the check ran out of time (300 s budget)
Cause 1 — bedrock.fidelity-report-build-without-definition-rejected:
  expected: the GENERATE_FIDELITY_REPORT build started with a policyDefinition ends COMPLETED
  actual:   AssertionError: fidelity build still 'SCHEDULED' when time ran out (60 s margin)

Cause 2 — bedrock.second-build-workflow-while-one-runs-rejected:
  expected: HTTP 400 ResourceInUseException, message "Existing build workflow in progress for policy arn: <policyArn>"
  actual:   HTTP 200, a second buildWorkflowId minted — AssertionError: expected a refusal, the call was accepted: 'edf582a8-a8af-42ac-b976-efcf1b979733' (the id itself is a per-run value; the acceptance is the defect)

Cause 3 — bedrock.third-build-workflow-on-policy-rejected:
  expected: ('ServiceQuotaExceededException', 'Exceeded maximum number of build workflows allowed: <n>')
  actual:   ('ServiceQuotaExceededException', 'automated reasoning policy <policyArn> already holds the maximum of <n> build workflows; delete one or request a quota increase')
  (the recorded run had n=2 and an ARN of the run's own policy; both are template values, not requirements)

Cause 4 — bedrock.refine-policy-ingest-content-annotation-rejected:
  expected: ('ValidationException', 'ingestContent is not a supported annotation type for policy repair')
  actual:   ('ValidationException', 'Invalid content for workflow type.')

Cause 5 — bedrock.prompt-optimization-job-without-output-config-rejected:
  expected: ('ValidationException', "1 validation error detected: Value at 'outputConfig' failed to satisfy constraint: Member must not be null")
  actual:   ('ValidationException', "1 validation error detected: Value null at 'outputConfig' failed to satisfy constraint: Member must not be null")

## Steps to Reproduce
Cause 1: CreateAutomatedReasoningPolicy, then StartAutomatedReasoningPolicyBuildWorkflow with buildWorkflowType=INGEST_CONTENT and sourceContent={workflowContent:{documents:[{document:<bytes>, documentContentType:'txt', documentName:<name>, documentDescription:<text>}]}}; poll GetAutomatedReasoningPolicyBuildWorkflow(policyArn, buildWorkflowId) — the status stays SCHEDULED and never becomes COMPLETED/FAILED/CANCELLED. Same with buildWorkflowType=GENERATE_FIDELITY_REPORT and sourceContent={policyDefinition:<definition>, workflowContent:{generateFidelityReportContent:{documents:[<document>]}}}.

Cause 2: CreateAutomatedReasoningPolicy, StartAutomatedReasoningPolicyBuildWorkflow(INGEST_CONTENT) once, then — while that build has not settled — call StartAutomatedReasoningPolicyBuildWorkflow(INGEST_CONTENT) again on the same policyArn. Expect HTTP 400 ResourceInUseException; the emulator returns 200 with a second buildWorkflowId, and ListAutomatedReasoningPolicyBuildWorkflows then lists two workflows.

Cause 3: On one policy, run StartAutomatedReasoningPolicyBuildWorkflow(IMPORT_POLICY, sourceContent={policyDefinition:<definition>}) repeatedly, waiting for each build to settle COMPLETED, until a start is refused. Inspect the ServiceQuotaExceededException message.

Cause 4: CreateAutomatedReasoningPolicy, then StartAutomatedReasoningPolicyBuildWorkflow with buildWorkflowType=REFINE_POLICY and sourceContent={policyDefinition:<definition>, workflowContent:{policyRepairAssets:{annotations:[{ingestContent:{content:'...'}}]}}}. Inspect the ValidationException message.

Cause 5: Call CreateAdvancedPromptOptimizationJob with jobName, inputConfig, modelConfigurations and tags but NO outputConfig (disable client-side parameter validation so the omission reaches the service). Inspect the ValidationException message.
