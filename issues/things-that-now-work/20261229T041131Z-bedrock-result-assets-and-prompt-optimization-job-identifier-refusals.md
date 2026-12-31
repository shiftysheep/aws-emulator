Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-build-result-assets-workflow-id-length-bound
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-build-result-assets-workflow-id-length-bound bedrock-prompt-optimization-job-get-identifier-length-edge
Issue-Shape-Id: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Key: bedrock|GetAutomatedReasoningPolicyBuildWorkflowResultAssets|4xx->4xx|$.message
Issue-Key: bedrock|GetAdvancedPromptOptimizationJob|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Commit: 02a89fa0ddeb0bb9e58a4d58ef18d32c429d689c

# Result-assets and prompt-optimization-job identifier refusals reverse AWS's pattern-then-length clause order (2 causes)

> _Note: this issue was identified against the code base at commit `02a89fa0ddeb0bb9e58a4d58ef18d32c429d689c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAutomatedReasoningPolicyBuildWorkflowResultAssets

## Description
Two net-new causes, both the SAME aggregation defect in the Bedrock control plane's ValidationException message composition, on two operations whose replay clusters the report lists as unowned (owned_by=[], stub_path=""). Both already answer the correct HTTP status (400) and the correct error code (ValidationException); only the order of the clauses inside $.message diverges. A fixer must close BOTH causes before submitting.

General rule for both causes: when ONE input member violates BOTH its @length and its @pattern constraint, AWS answers 400 ValidationException whose message is the aggregate template "<n> validation errors detected: " followed by one clause per violation joined with "; ", and it reports the PATTERN violation FIRST and the LENGTH violation SECOND. The clauses are "Value at '<memberName>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>" and "Value at '<memberName>' failed to satisfy constraint: Member must have length less than or equal to <max>". Fixed text: the template sentence and both clause prose strings. Variable parts: <n> (the number of violations), <memberName> (the member taken from the request), <pattern> and <max> (taken from the model's constraints on that member). The emulator emits exactly the same two clauses but with the LENGTH clause first and the PATTERN clause second, i.e. the violation order is reversed.

Cause 1 of 2: GetAutomatedReasoningPolicyBuildWorkflowResultAssets, member buildWorkflowId.
AWS: Smithy - GetAutomatedReasoningPolicyBuildWorkflowResultAssets (GET /automated-reasoning-policies/{policyArn}/build-workflows/{buildWorkflowId}/result-assets) input member buildWorkflowId targets AutomatedReasoningPolicyBuildWorkflowId with @length max 36 and @pattern ^[a-f0-9]{8}-?[a-f0-9]{4}-?4[a-f0-9]{3}-?[89ab][a-f0-9]{3}-?[a-f0-9]{12}$; error ValidationException (httpError 400). The recorded response is 400 with "2 validation errors detected: Value at 'buildWorkflowId' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>; Value at 'buildWorkflowId' failed to satisfy constraint: Member must have length less than or equal to 36".
Emulator: 400 ValidationException with the same two clauses in the reverse order - the length clause first, the pattern clause second.
Why: a client that parses or asserts on the first reported violation sees a length failure where AWS reports a pattern failure, so its diagnostics (and any order-sensitive assertion over the aggregate message) are wrong even though the request was rightly refused.
Fix: the shared request-validation / ValidationException message builder for this service crate - the stage that aggregates a member's per-constraint violations must emit them in AWS's violation order (pattern before length), not in the order the validators happen to run.
Traces: bedrock-build-result-assets-workflow-id-length-bound#task#2.

Cause 2 of 2: GetAdvancedPromptOptimizationJob, member jobIdentifier.
AWS: Smithy - GetAdvancedPromptOptimizationJob (GET /advanced-prompt-optimization-jobs/{jobIdentifier}) input member jobIdentifier targets AdvancedPromptOptimizationJobIdentifier with @length max 1011 and @pattern ^((arn:aws(-[^:]+)?:bedrock:[a-z0-9-]{1,20}:[0-9]{12}:advanced-prompt-optimization-job/)?[a-z0-9]{12})$; error ValidationException (httpError 400). The recorded response is 400 with "2 validation errors detected: Value at 'jobIdentifier' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>; Value at 'jobIdentifier' failed to satisfy constraint: Member must have length less than or equal to 1011".
Emulator: 400 ValidationException with the length clause first and the pattern clause second - the same reversal as cause 1.
Why: as cause 1.
Fix: the same aggregation stage; this operation's identifier validation must go through it.
Traces: bedrock-prompt-optimization-job-get-identifier-length-edge#task#1.

Related but NOT covering these: open issue 20261224T231403Z-bedrock-multi-constraint-validationexception-messages-order-length-before.md carries the same family on seven OTHER bedrock operations, and 20261222T011118Z-bedrock-agentcore-control-multi-constraint-validationexception-messages-order.md carries it for bedrock-agentcore-control; neither carries the two replay keys above, which the report lists as unowned.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout (137 fixtures, 768 steps, 725 passed, 23 divergence clusters; emulator_up=true, bootstrap_signal=false).

Cause 1 - bedrock-build-result-assets-workflow-id-length-bound#task#2, GetAutomatedReasoningPolicyBuildWorkflowResultAssets, expected 400 / actual 400, $.message value_mismatch:
  expected "2 validation errors detected: Value at 'buildWorkflowId' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-f0-9]{8}-?[a-f0-9]{4}-?4[a-f0-9]{3}-?[89ab][a-f0-9]{3}-?[a-f0-9]{12}; Value at 'buildWorkflowId' failed to satisfy constraint: Member must have length less than or equal to 36"
  actual   "2 validation errors detected: Value at 'buildWorkflowId' failed to satisfy constraint: Member must have length less than or equal to 36; Value at 'buildWorkflowId' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-f0-9]{8}-?[a-f0-9]{4}-?4[a-f0-9]{3}-?[89ab][a-f0-9]{3}-?[a-f0-9]{12}"
  divergence_key: service=bedrock|GetAutomatedReasoningPolicyBuildWorkflowResultAssets|status=400->400|keys=$.message; affected_count=1; stub_path=""; owned_by=[]

Cause 2 - bedrock-prompt-optimization-job-get-identifier-length-edge#task#1, GetAdvancedPromptOptimizationJob, expected 400 / actual 400, $.message value_mismatch:
  expected "2 validation errors detected: Value at 'jobIdentifier' failed to satisfy constraint: Member must satisfy regular expression pattern: ((arn:aws(-[^:]+)?:bedrock:[a-z0-9-]{1,20}:[0-9]{12}:advanced-prompt-optimization-job/)?[a-z0-9]{12}); Value at 'jobIdentifier' failed to satisfy constraint: Member must have length less than or equal to 1011"
  actual   "2 validation errors detected: Value at 'jobIdentifier' failed to satisfy constraint: Member must have length less than or equal to 1011; Value at 'jobIdentifier' failed to satisfy constraint: Member must satisfy regular expression pattern: ((arn:aws(-[^:]+)?:bedrock:[a-z0-9-]{1,20}:[0-9]{12}:advanced-prompt-optimization-job/)?[a-z0-9]{12})"
  divergence_key: service=bedrock|GetAdvancedPromptOptimizationJob|status=400->400|keys=$.message; affected_count=1; stub_path=""; owned_by=[]

## Steps to Reproduce
1. git clone the repository and boot the emulator built from that checkout.
2. Replay the wire corpus (trace set simparity-wire-aws-v1).
3. Cause 1: replay fixture bedrock-build-result-assets-workflow-id-length-bound, step task#2 - GET /automated-reasoning-policies/{policyArn}/build-workflows/{buildWorkflowId}/result-assets with a buildWorkflowId that is BOTH longer than 36 characters AND not a UUIDv4; compare the clause order inside $.message with the recorded response (pattern clause must come first).
4. Cause 2: replay fixture bedrock-prompt-optimization-job-get-identifier-length-edge, step task#1 - GET /advanced-prompt-optimization-jobs/{jobIdentifier} with a jobIdentifier that is BOTH longer than 1011 characters AND outside the job-identifier pattern; compare the clause order inside $.message the same way.
5. Both steps must answer 400 ValidationException with the pattern clause before the length clause.
