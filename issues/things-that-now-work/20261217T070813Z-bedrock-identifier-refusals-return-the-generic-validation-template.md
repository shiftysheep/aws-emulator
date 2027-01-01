Issue-Source: trace-sweep-divergence
Issue-Trace: archive-project-identifier-length-edge
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: archive-project-identifier-length-edge bedrock-ar-policies-list-filter-and-token-length-bound bedrock-ar-policies-list-filter-and-token-pattern bedrock-customization-job-base-model-identifier-length bedrock-delete-custom-model-deployment-identifier-length bedrock-delete-custom-model-identifier-form bedrock-get-custom-model-deployment-identifier-length bedrock-get-guardrail-identifier-length-edge bedrock-get-resource-policy-arn-length bedrock-update-reasoning-policy-patterns bedrock-update-reasoning-policy-unknown-partition-arn delete-reasoning-policy-arn-length-and-pattern-edges
Issue-Shape-Id: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Key: bedrock|ArchiveProject|4xx->4xx|$.message
Issue-Key: bedrock|ListAutomatedReasoningPolicies|4xx->4xx|$.message
Issue-Key: bedrock|CreateModelCustomizationJob|4xx->4xx|$.message
Issue-Key: bedrock|DeleteCustomModelDeployment|4xx->4xx|$.message
Issue-Key: bedrock|DeleteCustomModel|4xx->4xx|$.message
Issue-Key: bedrock|GetCustomModelDeployment|4xx->4xx|$.message
Issue-Key: bedrock|GetGuardrail|4xx->4xx|$.message
Issue-Key: bedrock|GetResourcePolicy|4xx->4xx|$.message
Issue-Key: bedrock|UpdateAutomatedReasoningPolicy|4xx->4xx|$.message
Issue-Key: bedrock|DeleteAutomatedReasoningPolicy|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Commit: dcc86ac5b4f0f047b5c7f206e5fd34c895da70c6

# bedrock identifier refusals return the generic validation template instead of AWS's identifier message

> _Note: this issue was identified against the code base at commit `dcc86ac5b4f0f047b5c7f206e5fd34c895da70c6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetGuardrail

## Description
For a malformed or over-long resource identifier these operations do not report a member-level constraint failure at all: AWS answers 400 ValidationException with a short, operation-family sentence naming the kind of identifier — "The provided ARN is invalid.", "The provided model identifier is invalid.", "The provided custom model deployment identifier is invalid." — with no member path, no constraint clause and no echoed value. The whole sentence is fixed text; nothing in it comes from the request. The emulator instead runs the generic Smithy constraint check and returns the "<n> validation error(s) detected: Value ... at '<member>' failed to satisfy constraint: ..." template. 10 net-new causes.

Cause 1 of 10: ArchiveProject / projectIdentifier
AWS: 400 ValidationException, message exactly "The provided ARN is invalid." (recorded; Smithy: ProjectIdentifier @length max 2048, @pattern — the model would permit a constraint message, the recording shows AWS does not use one).
Emulator: "1 validation error detected: Value '<2049-char identifier>' at 'projectIdentifier' failed to satisfy constraint: Member must have length less than or equal to 2048".
Why: a client branching on the refusal sentence for a bad project ARN never matches, and the emulator leaks the request value.
Fix: ArchiveProject's identifier validation — refuse with the operation's own message before the generic constraint pass.
Traces: archive-project-identifier-length-edge#task#1.

Cause 2 of 10: ListAutomatedReasoningPolicies / policyArn
AWS: 400 "The provided ARN is invalid.".
Emulator: the generic template naming 'policyArn' and echoing the ARN.
Why / Fix: as cause 1, in ListAutomatedReasoningPolicies' query-parameter validation.
Traces: bedrock-ar-policies-list-filter-and-token-length-bound#task#2 (cluster of 7 steps, also bedrock-ar-policies-list-filter-and-token-pattern).

Cause 3 of 10: CreateModelCustomizationJob / baseModelIdentifier
AWS: 400 "The provided model identifier is invalid.".
Emulator: "1 validation error detected: Value at 'baseModelIdentifier' failed to satisfy constraint: Member must have length less than or equal to 2048".
Why / Fix: as cause 1, in CreateModelCustomizationJob's base-model resolution.
Traces: bedrock-customization-job-base-model-identifier-length#task#2 (cluster of 2 steps).

Cause 4 of 10: DeleteCustomModelDeployment / customModelDeploymentIdentifier
AWS: 400 "The provided custom model deployment identifier is invalid.".
Emulator: the generic template with the identifier echoed and the max-93 clause.
Why / Fix: as cause 1.
Traces: bedrock-delete-custom-model-deployment-identifier-length#task#2 (cluster of 2 steps).

Cause 5 of 10: DeleteCustomModel / modelIdentifier
AWS: 400 "The provided model identifier is invalid.".
Emulator: the generic template with the long identifier echoed.
Why / Fix: as cause 1.
Traces: bedrock-delete-custom-model-identifier-form#task#2 (cluster of 2 steps).

Cause 6 of 10: GetCustomModelDeployment / customModelDeploymentIdentifier
AWS: 400 "The provided custom model deployment identifier is invalid.".
Emulator: the generic template (max 93) with the identifier echoed.
Why / Fix: as cause 1.
Traces: bedrock-get-custom-model-deployment-identifier-length#task#2 (cluster of 2 steps).

Cause 7 of 10: GetGuardrail / guardrailIdentifier
AWS: 400 "The provided ARN is invalid." (Smithy: GuardrailIdentifier @length max 2048, @pattern ^(([a-z0-9]+)|(arn:aws(-[^:]+)?:bedrock:...:guardrail/[a-z0-9]+))$).
Emulator: the generic template with the 2049-character identifier echoed.
Why / Fix: as cause 1, in GetGuardrail's identifier parsing.
Traces: bedrock-get-guardrail-identifier-length-edge#task#1.

Cause 8 of 10: GetResourcePolicy / resourceArn
AWS: 400 "The provided ARN is invalid.".
Emulator: "1 validation error detected: Value at 'resourceArn' failed to satisfy constraint: Member must have length less than or equal to 255".
Why / Fix: as cause 1.
Traces: bedrock-get-resource-policy-arn-length#task#5.

Cause 9 of 10: UpdateAutomatedReasoningPolicy / policyArn
AWS: 400 "The provided ARN is invalid.".
Emulator: the generic pattern-constraint template echoing the non-ARN value.
Why / Fix: as cause 1.
Traces: bedrock-update-reasoning-policy-patterns#task#5 (cluster of 3 steps, also bedrock-update-reasoning-policy-unknown-partition-arn#task#2).

Cause 10 of 10: DeleteAutomatedReasoningPolicy / policyArn
AWS: 400 "The provided ARN is invalid.".
Emulator: "2 validation errors detected: ..." echoing the over-long value twice.
Why / Fix: as cause 1.
Traces: delete-reasoning-policy-arn-length-and-pattern-edges#task#1 (cluster of 2 steps).

## Evidence
Replay of simparity-wire-aws-v1, 10 mismatch clusters, all 400 -> 400 on $.message. archive-project-identifier-length-edge#task#1 — expected 'The provided ARN is invalid.', got "1 validation error detected: Value 'pppp…' at 'projectIdentifier' failed to satisfy constraint: Member must have length less than or equal to 2048". bedrock-get-guardrail-identifier-length-edge#task#1 — expected 'The provided ARN is invalid.', got the generic template. bedrock-customization-job-base-model-identifier-length#task#2 / bedrock-delete-custom-model-identifier-form#task#2 — expected 'The provided model identifier is invalid.'. bedrock-get-custom-model-deployment-identifier-length#task#2 / bedrock-delete-custom-model-deployment-identifier-length#task#2 — expected 'The provided custom model deployment identifier is invalid.'. bedrock-get-resource-policy-arn-length#task#5, bedrock-ar-policies-list-filter-and-token-length-bound#task#2, bedrock-update-reasoning-policy-patterns#task#5, delete-reasoning-policy-arn-length-and-pattern-edges#task#1 — expected 'The provided ARN is invalid.'.

## Steps to Reproduce
1. Boot the emulator from this checkout. 2. Replay each listed fixture step, e.g. bedrock-get-guardrail-identifier-length-edge task#1 (GetGuardrail with a 2049-character guardrailIdentifier) or archive-project-identifier-length-edge task#1. 3. The 400 body's $.message is the generic "validation error detected" template instead of AWS's fixed identifier sentence.
