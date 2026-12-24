Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-build-result-assets-workflow-id-length-bound
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-build-result-assets-workflow-id-length-bound bedrock-get-build-workflow-id-length-bound bedrock-create-model-invocation-job-invocation-type-outside-enum bedrock-prompt-optimization-job-get-identifier-length-edge bedrock-reasoning-test-case-get-id-length-max reasoning-policy-version-create-length-edges reasoning-policy-version-create-pattern-edges reasoning-test-result-get-id-length-edges reasoning-test-results-list-id-length-edges
Issue-Shape-Id: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Key: bedrock|GetAutomatedReasoningPolicyBuildWorkflowResultAssets|4xx->4xx|$.message
Issue-Key: bedrock|GetAutomatedReasoningPolicyBuildWorkflow|4xx->4xx|$.message
Issue-Key: bedrock|CreateModelInvocationJob|4xx->4xx|$.message
Issue-Key: bedrock|GetAdvancedPromptOptimizationJob|4xx->4xx|$.message
Issue-Key: bedrock|GetAutomatedReasoningPolicyTestCase|4xx->4xx|$.message
Issue-Key: bedrock|CreateAutomatedReasoningPolicyVersion|4xx->4xx|$.message
Issue-Key: bedrock|GetAutomatedReasoningPolicyTestResult|4xx->4xx|$.message
Issue-Key: bedrock|ListAutomatedReasoningPolicyTestResults|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Commit: dcc86ac5b4f0f047b5c7f206e5fd34c895da70c6

# bedrock multi-error ValidationException lists constraint failures in the wrong order

> _Note: this issue was identified against the code base at commit `dcc86ac5b4f0f047b5c7f206e5fd34c895da70c6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAutomatedReasoningPolicyBuildWorkflow

## Description
When one request violates two constraints, AWS emits them in a fixed order inside a single ValidationException message — the pattern failure first, then the length failure for the same member, and for failures on different members the order AWS uses, joined with "; " after the "2 validation errors detected: " prefix. The emulator emits the same two clauses in the opposite order. Fixed text: "<n> validation errors detected: ", "Value at '<member>' failed to satisfy constraint: ", the clause bodies and the "; " separator; variable parts: the member paths and the bound/pattern from the model. Only the ORDER diverges, and because the message is a requirement the body does not match. 8 net-new causes.

Cause 1 of 8: GetAutomatedReasoningPolicyBuildWorkflowResultAssets / buildWorkflowId
AWS: 400 ValidationException "2 validation errors detected: Value at 'buildWorkflowId' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-f0-9]{8}-?[a-f0-9]{4}-?4[a-f0-9]{3}-?[89ab][a-f0-9]{3}-?[a-f0-9]{12}; Value at 'buildWorkflowId' failed to satisfy constraint: Member must have length less than or equal to 36" (recorded; Smithy: AutomatedReasoningPolicyBuildWorkflowId @length max 36, @pattern as quoted).
Emulator: the length clause first, then the pattern clause.
Why: a client matching the refusal text (or asserting on the first reported constraint) gets a different message than AWS sends.
Fix: the ordering of accumulated constraint failures in the shared validation layer.
Traces: bedrock-build-result-assets-workflow-id-length-bound#task#2.

Cause 2 of 8: GetAutomatedReasoningPolicyBuildWorkflow / buildWorkflowId — same two clauses, same inversion.
AWS: pattern clause then length clause, as above.
Emulator: length then pattern.
Why / Fix: as cause 1.
Traces: bedrock-get-build-workflow-id-length-bound#task#2.

Cause 3 of 8: CreateModelInvocationJob / modelInvocationType + inputDataConfig.s3InputDataConfig.s3Uri
AWS: "2 validation errors detected: Value at 'modelInvocationType' failed to satisfy constraint: Member must satisfy enum value set: [InvokeModel, Converse]; Value at 'inputDataConfig.s3InputDataConfig.s3Uri' failed to satisfy constraint: Member must satisfy regular expression pattern: s3://..." (recorded).
Emulator: the s3Uri clause first, then modelInvocationType.
Why: across-member ordering diverges too, so the whole message mismatches.
Fix: as cause 1 (ordering across members).
Traces: bedrock-create-model-invocation-job-invocation-type-outside-enum#task#1.

Cause 4 of 8: GetAdvancedPromptOptimizationJob / jobIdentifier
AWS: pattern clause ("((arn:aws(-[^:]+)?:bedrock:[a-z0-9-]{1,20}:[0-9]{12}:advanced-prompt-optimization-job/)?[a-z0-9]{12})") then length clause (max 1011).
Emulator: length then pattern.
Why / Fix: as cause 1.
Traces: bedrock-prompt-optimization-job-get-identifier-length-edge#task#1.

Cause 5 of 8: GetAutomatedReasoningPolicyTestCase / testCaseId
AWS: pattern clause ([0-9A-Z]{12}) then length clause (max 12) — Smithy: AutomatedReasoningPolicyTestCaseId @length max 12, @pattern ^[0-9A-Z]{12}$.
Emulator: length then pattern.
Why / Fix: as cause 1.
Traces: bedrock-reasoning-test-case-get-id-length-max#task#2.

Cause 6 of 8: CreateAutomatedReasoningPolicyVersion / clientRequestToken
AWS: pattern clause ([a-zA-Z0-9]([-a-zA-Z0-9]{0,254}[a-zA-Z0-9])?) then length clause (max 256) — Smithy: IdempotencyToken @length max 256, @pattern as quoted.
Emulator: length then pattern.
Why / Fix: as cause 1.
Traces: reasoning-policy-version-create-length-edges#task#2 (cluster of 2 steps, also reasoning-policy-version-create-pattern-edges).

Cause 7 of 8: GetAutomatedReasoningPolicyTestResult / buildWorkflowId — pattern then length at AWS, inverted by the emulator.
Why / Fix: as cause 1.
Traces: reasoning-test-result-get-id-length-edges#task#3.

Cause 8 of 8: ListAutomatedReasoningPolicyTestResults / buildWorkflowId — same inversion.
Why / Fix: as cause 1.
Traces: reasoning-test-results-list-id-length-edges#task#3.

## Evidence
Replay of simparity-wire-aws-v1, 8 mismatch clusters, all 400 -> 400 on $.message, each expected/actual differing only in the order of the two "failed to satisfy constraint" clauses. E.g. bedrock-get-build-workflow-id-length-bound#task#2 — expected "2 validation errors detected: Value at 'buildWorkflowId' ... regular expression pattern: [a-f0-9]{8}-?...; Value at 'buildWorkflowId' ... length less than or equal to 36"; got the length clause first and the pattern clause second. bedrock-create-model-invocation-job-invocation-type-outside-enum#task#1 inverts 'modelInvocationType' and 'inputDataConfig.s3InputDataConfig.s3Uri'.

## Steps to Reproduce
1. Boot the emulator from this checkout. 2. Replay each listed fixture step (e.g. bedrock-get-build-workflow-id-length-bound task#2: GetAutomatedReasoningPolicyBuildWorkflow with a 37-character non-UUID buildWorkflowId). 3. Compare the "2 validation errors detected: ..." message with the recorded one — the clause order is reversed.
