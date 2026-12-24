Issue-Source: trace-sweep-divergence
Issue-Trace: ses-delete-identity-policy-name-length-bounds
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ses-delete-identity-policy-name-length-bounds ses-receipt-rule-lambda-invocation-type-outside-enum-rejected ses-receipt-rule-s3-action-role-arn-over-length-rejected ses-send-bulk-templated-email-replacement-data-over-limit-rejected ses-send-templated-email-template-data-over-limit-rejected
Issue-Shape-Id: com.amazonaws.ses#SimpleEmailService
Issue-Key: ses|DeleteIdentityPolicy|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: ses|CreateReceiptRule|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: ses|SendBulkTemplatedEmail|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: ses|SendTemplatedEmail|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Finder-Service: com.amazonaws.ses#SimpleEmailService
Issue-Trace-Services: com.amazonaws.ses#SimpleEmailService
Issue-Commit: b49681a84b4b51157b23f41383eee6d54c2e4745

# ses: validation messages echo the rejected value and reorder enum value sets

> _Note: this issue was identified against the code base at commit `b49681a84b4b51157b23f41383eee6d54c2e4745`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteIdentityPolicy

## Description
Four independent root causes in how SES renders framework constraint-validation refusals. In all four the HTTP status (400) and the Error.Code match AWS and only $.ErrorResponse.Error.Message diverges, because the emulator writes its own `N validation error detected: ...` sentence rather than the one AWS writes for that constraint class. Each cause below must be closed before this issue is submitted.

Cause 1 of 4: the DeleteIdentityPolicy PolicyName length refusal echoes the rejected name.
AWS: Smithy: DeleteIdentityPolicy.PolicyName is required and targets PolicyName with @length {min:1,max:64}. Recorded behavior: an over-long name is refused with `1 validation error detected: Value at 'policyName' failed to satisfy constraint: Member must have length less than or equal to 64` — every word is fixed text except the member path `policyName` (the request member in lowerCamel form) and the bound 64, which comes from the model. The rejected value is not reproduced anywhere in the message.
Emulator: `1 validation error detected: Value '<the rejected policy name>' at 'policyName' failed to satisfy constraint: Member must have length less than or equal to 64` — it prepends a `Value '<...>' ` clause AWS does not emit.
Why: a client or test matching SES's refusal text does not match, and caller-supplied data that AWS deliberately keeps out of the error is echoed back into logs and error surfaces.
Fix: the constraint-validation message renderer used by the SES input validators — drop the value clause from the length-constraint sentence.
Traces: ses-delete-identity-policy-name-length-bounds#task#4 (cluster also covers #task#5).

Cause 2 of 4: the CreateReceiptRule LambdaAction InvocationType refusal sorts the enum value set alphabetically.
AWS: Smithy: LambdaAction.InvocationType targets the InvocationType enum, declared `Event`, `RequestResponse`. Recorded behavior: `1 validation error detected: Value at 'rule.actions.1.member.lambdaAction.invocationType' failed to satisfy constraint: Member must satisfy enum value set: [RequestResponse, Event]` — fixed text apart from the member path and the value set, which AWS lists in reverse model-declaration order.
Emulator: the same sentence but with the set as `[Event, RequestResponse]` — alphabetically sorted.
Why: a client that reads the permitted-value list out of the refusal (to retry or to render a choice) gets an order AWS never returns, and a test pinned to SES's sentence fails.
Fix: the enum branch of the constraint-validation renderer — emit the enum's own members in the recorded order instead of sorting them.
Traces: ses-receipt-rule-lambda-invocation-type-outside-enum-rejected#task#2 (cluster also covers #task#3 and ses-receipt-rule-s3-action-role-arn-over-length-rejected#task#3).

Cause 3 of 4: the SendBulkTemplatedEmail ReplacementTemplateData length refusal echoes (and truncates) the rejected payload.
AWS: Smithy: BulkEmailDestination.ReplacementTemplateData targets TemplateData with @length {min:0,max:262144}. Recorded behavior: a destination whose replacement data is one byte past the ceiling is refused with `1 validation error detected: Value at 'destinations.1.member.replacementTemplateData' failed to satisfy constraint: Member must have length less than or equal to 262144` — fixed text apart from the indexed member path (correct for a member nested in a structure inside a list) and the bound from the model; the payload itself never appears.
Emulator: `1 validation error detected: Value '{"ref": "A-1", "pad": "pppp…' at 'destinations.1.member.replacementTemplateData' failed to satisfy constraint: Member must have length less than or equal to 262144` — it interpolates the rejected 256 KiB document (elided in the replay capture), producing an error body AWS never returns.
Why: the message diverges from AWS's, and a 256 KiB caller payload is reflected into an error response and into every log that records it.
Fix: the constraint-validation renderer's length branch (same root as cause 1).
Traces: ses-send-bulk-templated-email-replacement-data-over-limit-rejected#task#2.

Cause 4 of 4: the SendTemplatedEmail TemplateData length refusal echoes the rejected payload.
AWS: Smithy: SendTemplatedEmail.TemplateData is required and targets TemplateData with @length {min:0,max:262144}. Recorded behavior: `1 validation error detected: Value at 'templateData' failed to satisfy constraint: Member must have length less than or equal to 262144` — fixed text apart from the member path `templateData` and the model's bound, with no value clause.
Emulator: the same sentence prefixed with `Value '{"ref": "A-1", "pad": "pppp…'` — the rejected document again interpolated.
Why: as cause 3, on the single-destination send path.
Fix: the constraint-validation renderer's length branch; listed separately from cause 3 because the two sends reach validation through different request shapes (a list element vs a top-level member) and each must be re-replayed.
Traces: ses-send-templated-email-template-data-over-limit-rejected#task#2.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (service `ses`; every step answered the expected HTTP 400 and Error.Code, only $.ErrorResponse.Error.Message diverged):

Cause 1 — ses-delete-identity-policy-name-length-bounds#task#4 (DeleteIdentityPolicy), cluster also covers #task#5.
  expected: "1 validation error detected: Value at 'policyName' failed to satisfy constraint: Member must have length less than or equal to 64"
  actual:   "1 validation error detected: Value 'sim2real-probe-ses-pol-bef659c64a979bba360dc7ae36fc80594aa251655e' at 'policyName' failed to satisfy constraint: Member must have length less than or equal to 64"

Cause 2 — ses-receipt-rule-lambda-invocation-type-outside-enum-rejected#task#2 (CreateReceiptRule), cluster also covers #task#3 and ses-receipt-rule-s3-action-role-arn-over-length-rejected#task#3.
  expected: "...Member must satisfy enum value set: [RequestResponse, Event]"
  actual:   "...Member must satisfy enum value set: [Event, RequestResponse]"

Cause 3 — ses-send-bulk-templated-email-replacement-data-over-limit-rejected#task#2 (SendBulkTemplatedEmail).
  expected: "1 validation error detected: Value at 'destinations.1.member.replacementTemplateData' failed to satisfy constraint: Member must have length less than or equal to 262144"
  actual:   "1 validation error detected: Value '{\"ref\": \"A-1\", \"pad\": \"pppp... [262145 bytes]' at 'destinations.1.member.replacementTemplateData' failed to satisfy constraint: Member must have length less than or equal to 262144"

Cause 4 — ses-send-templated-email-template-data-over-limit-rejected#task#2 (SendTemplatedEmail).
  expected: "1 validation error detected: Value at 'templateData' failed to satisfy constraint: Member must have length less than or equal to 262144"
  actual:   "1 validation error detected: Value '{\"ref\": \"A-1\", \"pad\": \"pppp... [262145 bytes]' at 'templateData' failed to satisfy constraint: Member must have length less than or equal to 262144"

(The quoted 65-character policy name and the 262145-byte document are the fixtures' own values filling the template; the requirement is that no value clause appears at all.)

## Steps to Reproduce
Replay trace set simparity-wire-aws-v1 against the emulator and compare $.ErrorResponse.Error.Message:
1. ses-delete-identity-policy-name-length-bounds, steps task#4 and task#5 — DeleteIdentityPolicy with a PolicyName of 65 characters (and of 0 characters).
2. ses-receipt-rule-lambda-invocation-type-outside-enum-rejected, steps task#2 and task#3 — CreateReceiptRule whose LambdaAction.InvocationType is outside the enum.
3. ses-send-bulk-templated-email-replacement-data-over-limit-rejected, step task#2 — SendBulkTemplatedEmail with Destinations[0].ReplacementTemplateData of 262145 bytes.
4. ses-send-templated-email-template-data-over-limit-rejected, step task#2 — SendTemplatedEmail with TemplateData of 262145 bytes.
