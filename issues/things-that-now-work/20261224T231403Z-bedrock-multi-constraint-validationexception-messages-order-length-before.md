Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-get-build-workflow-id-length-bound
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-get-build-workflow-id-length-bound bedrock-reasoning-test-case-get-id-length-max prompt-router-create-name-and-token-length-edges reasoning-policy-version-create-length-edges reasoning-test-result-get-id-length-edges reasoning-test-results-list-id-length-edges bedrock-evaluation-job-lifecycle
Issue-Shape-Id: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Key: bedrock|GetAutomatedReasoningPolicyBuildWorkflow|4xx->4xx|$.message
Issue-Key: bedrock|GetAutomatedReasoningPolicyTestCase|4xx->4xx|$.message
Issue-Key: bedrock|CreatePromptRouter|4xx->4xx|$.message
Issue-Key: bedrock|CreateAutomatedReasoningPolicyVersion|4xx->4xx|$.message
Issue-Key: bedrock|GetAutomatedReasoningPolicyTestResult|4xx->4xx|$.message
Issue-Key: bedrock|ListAutomatedReasoningPolicyTestResults|4xx->4xx|$.message
Issue-Key: bedrock|CreateEvaluationJob|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Commit: a18a01610c9fca519258f358c2e0437c9e0dea91

# Bedrock multi-constraint ValidationException messages order length before pattern and interpolate the rejected value (7 causes)

> _Note: this issue was identified against the code base at commit `a18a01610c9fca519258f358c2e0437c9e0dea91`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAutomatedReasoningPolicyBuildWorkflow

## Description
Seven net-new causes in the Bedrock control plane's ValidationException message composition. Causes 1-6 are the same ordering defect on six distinct operations; cause 7 is a message-template defect on CreateEvaluationJob. All seven return the correct HTTP status (400) and the correct error code (ValidationException); only the `message` text diverges. A fixer must close all seven before submitting.

General rule for causes 1-6: when ONE input member violates BOTH its @length and its @pattern constraint, AWS emits the aggregate template "<n> validation errors detected: " followed by the per-violation clauses joined with "; ", and it reports the PATTERN violation first and the LENGTH violation second. Each clause is "Value at '<memberName>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>" and "Value at '<memberName>' failed to satisfy constraint: Member must have length less than or equal to <max>". The fixed text is the template and the clause prose; the variable parts are <n>, <memberName>, <pattern> and <max>, all taken from the request's member and the model's constraints. The emulator emits exactly the same two clauses with the LENGTH clause first and the PATTERN clause second, i.e. the violation order is reversed.

Cause 1 of 7: GetAutomatedReasoningPolicyBuildWorkflow, member buildWorkflowId.
AWS: Smithy - GetAutomatedReasoningPolicyBuildWorkflow input member buildWorkflowId targets AutomatedReasoningPolicyBuildWorkflowId with @length max 36 and @pattern ^[a-f0-9]{8}-?[a-f0-9]{4}-?4[a-f0-9]{3}-?[89ab][a-f0-9]{3}-?[a-f0-9]{12}$; error ValidationException (httpError 400). The recorded response is 400 with message "2 validation errors detected: Value at 'buildWorkflowId' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>; Value at 'buildWorkflowId' failed to satisfy constraint: Member must have length less than or equal to 36".
Emulator: 400 ValidationException with the two clauses in the reverse order (length clause first, pattern clause second).
Why: a client that parses or asserts on the first reported violation sees a length failure where AWS reports a pattern failure, so diagnostics and any message-order-sensitive assertions are wrong even though the request was rejected.
Fix: the shared request-validation/error-message builder for this service - the stage that aggregates per-member constraint violations must emit them in AWS's violation order (pattern before length), not in the order the validators happen to run.
Traces: bedrock-get-build-workflow-id-length-bound#task#2.

Cause 2 of 7: GetAutomatedReasoningPolicyTestCase, member testCaseId.
AWS: Smithy - testCaseId carries @length max 12 and @pattern ^[0-9A-Z]{12}$; error ValidationException (400). Recorded: "2 validation errors detected: Value at 'testCaseId' failed to satisfy constraint: Member must satisfy regular expression pattern: [0-9A-Z]{12}; Value at 'testCaseId' failed to satisfy constraint: Member must have length less than or equal to 12".
Emulator: same two clauses, length first, pattern second.
Why: as cause 1.
Fix: same aggregation stage.
Traces: bedrock-reasoning-test-case-get-id-length-max#task#2.

Cause 3 of 7: CreatePromptRouter, member clientRequestToken.
AWS: Smithy - CreatePromptRouter.clientRequestToken targets IdempotencyToken with @length min 1 max 256 and @pattern ^[a-zA-Z0-9]([-a-zA-Z0-9]{0,254}[a-zA-Z0-9])?$; error ValidationException (400). Recorded message reports the pattern clause first, the "length less than or equal to 256" clause second.
Emulator: the two clauses are reversed.
Why: as cause 1.
Fix: same aggregation stage.
Traces: prompt-router-create-name-and-token-length-edges#task#2.

Cause 4 of 7: CreateAutomatedReasoningPolicyVersion, member clientRequestToken.
AWS: Smithy - clientRequestToken targets IdempotencyToken (@length max 256, @pattern ^[a-zA-Z0-9]([-a-zA-Z0-9]{0,254}[a-zA-Z0-9])?$); error ValidationException (400). Recorded message reports pattern first, length second.
Emulator: reversed.
Why: as cause 1.
Fix: same aggregation stage.
Traces: reasoning-policy-version-create-length-edges#task#2.

Cause 5 of 7: GetAutomatedReasoningPolicyTestResult, member buildWorkflowId.
AWS: Smithy - buildWorkflowId @length max 36 + @pattern as in cause 1; error ValidationException (400). Recorded message reports pattern first, length second.
Emulator: reversed.
Why: as cause 1.
Fix: same aggregation stage.
Traces: reasoning-test-result-get-id-length-edges#task#3.

Cause 6 of 7: ListAutomatedReasoningPolicyTestResults, member buildWorkflowId.
AWS: Smithy - ListAutomatedReasoningPolicyTestResults input member buildWorkflowId (httpLabel, required) @length max 36 + the same @pattern; error ValidationException (400). Recorded message reports pattern first, length second.
Emulator: reversed.
Why: as cause 1.
Fix: same aggregation stage.
Traces: reasoning-test-results-list-id-length-edges#task#3.

Cause 7 of 7: CreateEvaluationJob interpolates the rejected model identifier into a fixed-text message.
AWS: Smithy - CreateEvaluationJob (POST /evaluation-jobs, success 202) models ValidationException (400). For an evaluation job whose inference config names a model identifier the service will not accept, the recorded 400 response carries the FIXED message "The provided model identifier is invalid." - the whole sentence is fixed text, with no variable part; the offending identifier is NOT echoed.
Emulator: 400 with "The provided model identifier <modelIdentifier> is invalid.", splicing the request's model identifier into the sentence (recorded run: 'amazon.titan-text-lite-v1').
Why: clients and test suites that match this refusal on AWS's exact sentence do not match the emulator's, so a legitimately-refused evaluation job is misclassified; it also leaks a request value AWS deliberately does not echo.
Fix: the CreateEvaluationJob handler's model-identifier validation - emit the fixed sentence with no interpolation.
Traces: bedrock-evaluation-job-lifecycle#task#2.

Related but NOT covering these: open issues 20261223T164617Z-bedrock-error-responses-diverge-in-constraint-order-message.md and 20261217T070813Z-bedrock-identifier-refusals-return-the-generic-validation-template.md own other clusters of this family; the replay reports all seven causes above as unowned.

## Evidence
Replay of simparity-wire-aws-v1 (137 fixtures, 768 steps, 699 passed):

Cause 1 - bedrock-get-build-workflow-id-length-bound#task#2, GetAutomatedReasoningPolicyBuildWorkflow, expected 400 / actual 400, $.message value_mismatch:
  expected "2 validation errors detected: Value at 'buildWorkflowId' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-f0-9]{8}-?[a-f0-9]{4}-?4[a-f0-9]{3}-?[89ab][a-f0-9]{3}-?[a-f0-9]{12}; Value at 'buildWorkflowId' failed to satisfy constraint: Member must have length less than or equal to 36"
  actual   "2 validation errors detected: Value at 'buildWorkflowId' failed to satisfy constraint: Member must have length less than or equal to 36; Value at 'buildWorkflowId' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-f0-9]{8}-?[a-f0-9]{4}-?4[a-f0-9]{3}-?[89ab][a-f0-9]{3}-?[a-f0-9]{12}"

Cause 2 - bedrock-reasoning-test-case-get-id-length-max#task#2, GetAutomatedReasoningPolicyTestCase, 400/400:
  expected "...Value at 'testCaseId' ... regular expression pattern: [0-9A-Z]{12}; Value at 'testCaseId' ... length less than or equal to 12"
  actual   "...Value at 'testCaseId' ... length less than or equal to 12; Value at 'testCaseId' ... regular expression pattern: [0-9A-Z]{12}"

Cause 3 - prompt-router-create-name-and-token-length-edges#task#2, CreatePromptRouter, 400/400: same reversal on 'clientRequestToken' (pattern [a-zA-Z0-9]([-a-zA-Z0-9]{0,254}[a-zA-Z0-9])? vs length <= 256).

Cause 4 - reasoning-policy-version-create-length-edges#task#2, CreateAutomatedReasoningPolicyVersion, 400/400: same reversal on 'clientRequestToken'.

Cause 5 - reasoning-test-result-get-id-length-edges#task#3, GetAutomatedReasoningPolicyTestResult, 400/400: same reversal on 'buildWorkflowId'.

Cause 6 - reasoning-test-results-list-id-length-edges#task#3, ListAutomatedReasoningPolicyTestResults, 400/400: same reversal on 'buildWorkflowId'.

Cause 7 - bedrock-evaluation-job-lifecycle#task#2, CreateEvaluationJob, expected 400 / actual 400, $.message value_mismatch:
  expected 'The provided model identifier is invalid.'
  actual   'The provided model identifier amazon.titan-text-lite-v1 is invalid.'

All seven clusters carry stub_path="" and owned_by=[] in the replay report (net-new).

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the wire corpus (trace set simparity-wire-aws-v1).
3. Cause 1: replay fixture bedrock-get-build-workflow-id-length-bound, step task#2 - GET /automated-reasoning-policies/{policyArn}/build-workflows/{buildWorkflowId} with a buildWorkflowId that is both longer than 36 characters and not a UUIDv4; compare $.message clause order against the recording.
4. Cause 2: fixture bedrock-reasoning-test-case-get-id-length-max, step task#2 - read a test case with a testCaseId over 12 chars and outside [0-9A-Z]{12}.
5. Cause 3: fixture prompt-router-create-name-and-token-length-edges, step task#2 - CreatePromptRouter with a clientRequestToken over 256 chars containing characters outside the token pattern.
6. Cause 4: fixture reasoning-policy-version-create-length-edges, step task#2 - CreateAutomatedReasoningPolicyVersion with the same over-long, non-matching clientRequestToken.
7. Cause 5: fixture reasoning-test-result-get-id-length-edges, step task#3; Cause 6: fixture reasoning-test-results-list-id-length-edges, step task#3 - both with an over-long, non-UUID buildWorkflowId.
8. Cause 7: fixture bedrock-evaluation-job-lifecycle, step task#2 - CreateEvaluationJob naming a model identifier the service refuses; compare $.message with 'The provided model identifier is invalid.'
