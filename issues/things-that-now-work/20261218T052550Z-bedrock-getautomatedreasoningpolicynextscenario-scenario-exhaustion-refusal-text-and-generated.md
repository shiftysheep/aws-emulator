Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-automated-reasoning-import-build-assets-and-annotations
Issue-Step: task#9
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-automated-reasoning-import-build-assets-and-annotations bedrock-automated-reasoning-policy-build-workflow bedrock-automated-reasoning-scenarios-and-test-results
Issue-Shape-Id: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Key: bedrock|GetAutomatedReasoningPolicyNextScenario|4xx->4xx|$.message
Issue-Key: bedrock|GetAutomatedReasoningPolicyNextScenario|2xx->2xx|$.scenario.alternateExpression
Issue-Key: bedrock|GetAutomatedReasoningPolicyNextScenario|2xx->2xx|$.scenario.expectedResult
Issue-Key: bedrock|GetAutomatedReasoningPolicyNextScenario|2xx->2xx|$.scenario.expression
Issue-Finder-Service: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Commit: c3a66816dc13d0161bbe145daf07dbca7ca3a8b3

# bedrock GetAutomatedReasoningPolicyNextScenario: scenario-exhaustion refusal text and generated scenario payload diverge (2 causes)

> _Note: this issue was identified against the code base at commit `c3a66816dc13d0161bbe145daf07dbca7ca3a8b3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAutomatedReasoningPolicyNextScenario

## Description
Two net-new causes on bedrock GetAutomatedReasoningPolicyNextScenario (GET /automated-reasoning-policies/{policyArn}/build-workflows/{buildWorkflowId}/scenarios). Both are emulator-authored response content: the operation's not-found refusal carries the emulator's own sentence, and the scenario it hands back on the success path is a hard-coded placeholder rather than a scenario derived from the build workflow. There are 2 causes in this issue and both must be closed before submitting.

Cause 1 of 2 — the no-scenarios 404 message is the emulator's own sentence, not AWS's.
AWS: Smithy (services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice) binds GetAutomatedReasoningPolicyNextScenario to GET /automated-reasoning-policies/{policyArn}/build-workflows/{buildWorkflowId}/scenarios with errors AccessDeniedException(403), InternalServerException(500), ResourceNotFoundException(404), ThrottlingException(429), ValidationException(400). The model does not state the message text, so for the wording this is recorded behavior only: when the named build workflow carries no scenario assets AWS answers HTTP 404 with the message "No scenario assets found. Scenarios are no longer generated as part of INGEST_CONTENT, REFINE_POLICY, and IMPORT_POLICY build workflows. Please start a separate build workflow with buildWorkflowType GENERATE_POLICY_SCENARIOS to generate scenarios." Every word of that message is fixed text for this error class — it interpolates nothing from the request or from state, so it is reproducible verbatim and is the requirement.
Emulator: answers the correct status (404) but with the message 'No scenarios found'.
Why: the whole informational content of AWS's message is the instruction that scenarios are no longer a side effect of INGEST_CONTENT / REFINE_POLICY / IMPORT_POLICY workflows and must be produced by a separate GENERATE_POLICY_SCENARIOS build workflow. A caller that polls for scenarios after an import or refine workflow is told only that there are none, learns nothing about how to obtain them, and retries forever; anything matching on AWS's sentence (runbooks, operator tooling, tests) does not match.
Fix: the not-found path of the GetAutomatedReasoningPolicyNextScenario handler — it must emit AWS's fixed ResourceNotFoundException sentence for the "workflow produced no scenario assets" case.
Traces: bedrock-automated-reasoning-import-build-assets-and-annotations#task#9; bedrock-automated-reasoning-policy-build-workflow#task#6 (same cluster, 2 affected steps).

Cause 2 of 2 — the returned scenario is a hard-coded placeholder: the wrong expectedResult and one constant expression duplicated into both expression members.
AWS: Smithy shape AutomatedReasoningPolicyScenario requires expression (@length max 1024, sensitive), alternateExpression (@length max 1024, sensitive), expectedResult (enum AutomatedReasoningCheckResult = VALID | INVALID | SATISFIABLE | IMPOSSIBLE | TRANSLATION_AMBIGUOUS | TOO_COMPLEX | NO_TRANSLATION) and ruleIds. Per the model, expression is "the logical expression or condition that defines this test scenario" and alternateExpression is "an alternative way to express the same test scenario, used for validation and comparison purposes" — i.e. they are two DIFFERENT renderings of one scenario, not one value repeated. For the values themselves this is recorded behavior only: on a GENERATE_POLICY_SCENARIOS build workflow the recorded 200 response carries expectedResult = SATISFIABLE and expression / alternateExpression that each match the recorded scenario-expression shape for that policy's rules.
Emulator: returns HTTP 200 with $.scenario.expectedResult = 'VALID' where the recording has 'SATISFIABLE', and returns the single constant '(=> isOverdue lateFeeCharged)' as BOTH $.scenario.expression and $.scenario.alternateExpression, neither of which satisfies the recorded expression shape. The constant is independent of the policy and of the build workflow, so the same text comes back whatever policy is being built. Hypothesis: scenario generation is not implemented at all and a fixed sample scenario is returned from the handler.
Why: a client validating a policy walks the generated scenarios and compares each scenario's expectedResult against the result the policy actually yields. Reading VALID where AWS says SATISFIABLE inverts that comparison, and because alternateExpression is a byte-for-byte copy of expression the client cannot perform the primary-vs-alternate comparison the member exists for. Scenario-driven policy validation therefore passes or fails for reasons unrelated to the policy under test.
Fix: the scenario projection/generation behind GetAutomatedReasoningPolicyNextScenario (its state for the build workflow) — scenarios must be derived from the policy's rules, carry the check result the scenario actually implies, and render two distinct expressions.
Traces: bedrock-automated-reasoning-scenarios-and-test-results#task#6.

Related but not covering these: the open issues 20261216T195316Z-bedrock-automated-reasoning-policies-build-workflow-validation-progression.md and 20261217T172103Z-bedrock-getautomatedreasoningpolicytestresult-never-evaluates-the-test-case-every-finding.md cover neighbouring automated-reasoning behaviour; neither carries the replay key for either step above, so neither closes these.

## Evidence
Cause 1 (fixture bedrock-automated-reasoning-import-build-assets-and-annotations, step task#9; also bedrock-automated-reasoning-policy-build-workflow#task#6):
  status: expected 404, actual 404 (status agrees)
  $.message expected: 'No scenario assets found. Scenarios are no longer generated as part of INGEST_CONTENT, REFINE_POLICY, and IMPORT_POLICY build workflows. Please start a separate build workflow with buildWorkflowType GENERATE_POLICY_SCENARIOS to generate scenarios.'
  $.message actual:   'No scenarios found'
  divergence_key: service=bedrock|GetAutomatedReasoningPolicyNextScenario|status=404->404|keys=$.message

Cause 2 (fixture bedrock-automated-reasoning-scenarios-and-test-results, step task#6):
  status: expected 200, actual 200
  $.scenario.expectedResult: expected 'SATISFIABLE', actual 'VALID'
  $.scenario.expression: expected <recorded scenario-expression shape>, actual '(=> isOverdue lateFeeCharged)'
  $.scenario.alternateExpression: expected <recorded scenario-expression shape>, actual '(=> isOverdue lateFeeCharged)' (identical to expression)
  divergence_key: service=bedrock|GetAutomatedReasoningPolicyNextScenario|status=200->200|keys=$.scenario.alternateExpression,$.scenario.expectedResult,$.scenario.expression

Smithy consulted: GetAutomatedReasoningPolicyNextScenario (http GET /automated-reasoning-policies/{policyArn}/build-workflows/{buildWorkflowId}/scenarios; errors ResourceNotFoundException 404, ValidationException 400); shapes AutomatedReasoningPolicyScenario (expression/alternateExpression/expectedResult/ruleIds all @required) and AutomatedReasoningCheckResult (VALID, INVALID, SATISFIABLE, IMPOSSIBLE, TRANSLATION_AMBIGUOUS, TOO_COMPLEX, NO_TRANSLATION).

## Steps to Reproduce
Cause 1:
1. Create an automated-reasoning policy and start a build workflow whose type is not GENERATE_POLICY_SCENARIOS (the fixtures use an IMPORT_POLICY / policy-build workflow).
2. GET /automated-reasoning-policies/{policyArn}/build-workflows/{buildWorkflowId}/scenarios for that workflow (GetAutomatedReasoningPolicyNextScenario).
3. Observe HTTP 404 with $.message = 'No scenarios found' instead of AWS's fixed sentence 'No scenario assets found. Scenarios are no longer generated as part of INGEST_CONTENT, REFINE_POLICY, and IMPORT_POLICY build workflows. Please start a separate build workflow with buildWorkflowType GENERATE_POLICY_SCENARIOS to generate scenarios.'
   Replay: fixture bedrock-automated-reasoning-import-build-assets-and-annotations, step task#9 (and bedrock-automated-reasoning-policy-build-workflow#task#6).

Cause 2:
1. Create an automated-reasoning policy with rules and start a GENERATE_POLICY_SCENARIOS build workflow.
2. Call GetAutomatedReasoningPolicyNextScenario on that workflow.
3. Observe HTTP 200 whose $.scenario.expectedResult is 'VALID' (recording: 'SATISFIABLE') and whose $.scenario.expression and $.scenario.alternateExpression are both the constant '(=> isOverdue lateFeeCharged)', regardless of the policy's rules.
   Replay: fixture bedrock-automated-reasoning-scenarios-and-test-results, step task#6.
