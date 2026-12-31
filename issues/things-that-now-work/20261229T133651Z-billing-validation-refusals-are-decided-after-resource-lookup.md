Issue-Source: trace-sweep-divergence
Issue-Trace: billing-create-contractual-investment-attestation-quantities-count-bound-refused
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: billing-create-contractual-investment-attestation-quantities-count-bound-refused billing-create-attestation-currency-amount-needs-fraction billing-create-attestation-distribution-currency-amount-form billing-create-contractual-investment-attestation-investment-id-off-pattern-rejected billing-untag-resource-tag-key-count-refused billing-untag-resource-tag-key-length-bound-rejected billing-untag-resource-managed-primary-view-rejected billing-create-billing-view-client-token-off-pattern-rejected billing-create-billing-view-cost-category-value-length-rejected billing-create-billing-view-dimension-value-charset-and-length billing-create-billing-view-tag-filter-key-length-rejected
Issue-Shape-Id: com.amazonaws.billing#AWSBilling
Issue-Key: billing|CreateContractualInvestmentAttestation|4xx->4xx|$.__type
Issue-Key: billing|CreateContractualInvestmentAttestation|4xx->4xx|$.fieldList
Issue-Key: billing|CreateContractualInvestmentAttestation|4xx->4xx|$.message
Issue-Key: billing|CreateContractualInvestmentAttestation|4xx->4xx|$.reason
Issue-Key: billing|CreateContractualInvestmentAttestation|4xx->4xx|$headers.content-type
Issue-Key: billing|CreateContractualInvestmentAttestation|4xx->4xx|status
Issue-Key: billing|UntagResource|4xx->4xx|$.__type
Issue-Key: billing|UntagResource|4xx->4xx|$headers.content-type
Issue-Key: billing|UntagResource|4xx->4xx|status
Issue-Key: billing|ListTagsForResource|4xx->4xx|$.reason
Issue-Key: billing|ListTagsForResource|4xx->4xx|$headers.content-type
Issue-Key: billing|UntagResource|4xx->4xx|$.reason
Issue-Related: 20261229T133651Z-billing-validationexception-fieldlist-names-the-element-path-instead.md
Issue-Finder-Service: com.amazonaws.billing#AWSBilling
Issue-Trace-Services: com.amazonaws.billing#AWSBilling
Issue-Commit: a5a1ceb100279bb4617592d0b000b6eba1ff2a95

# billing validation refusals are decided after resource lookup and served in the wrong awsJson envelope

> _Note: this issue was identified against the code base at commit `a5a1ceb100279bb4617592d0b000b6eba1ff2a95`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateContractualInvestmentAttestation

## Description
SEVEN net-new causes sharing one fault: the billing crate decides a refusal in the WRONG ORDER — it resolves the addressed resource (or runs an authorization gate) before validating the request shape — and it serializes error bodies with the wrong awsJson content-type and the wrong ValidationException.reason. AWS validates the request envelope FIRST and answers 400 ValidationException; only a request that is structurally valid reaches the resource lookup. The emulator reaches the lookup first, so a malformed request is answered 404 ResourceNotFoundException (or an authorization refusal), which is a different HTTP status AND a different error code — a client's retry/branch logic takes the wrong arm.

Protocol note for causes 1, 3, 4, 6 and 7: Smithy service com.amazonaws.billing#AWSBilling declares protocols [awsJson1_0] (smithy_query service_info: sdk_id Billing, version 2023-09-07). awsJson1_0 fixes the response Content-Type at "application/x-amz-json-1.0" on SUCCESS AND ERROR alike. The emulator serves "application/x-amz-json-1.1" on these error responses.

Cause 1 of 7 — CreateContractualInvestmentAttestation, attestationQuantities count bound.
AWS: Smithy com.amazonaws.billing#AttestationQuantities is @length(max: 50). Over-length input is refused 400 with __type "com.amazonaws.billing.common.exceptions#ValidationException", reason "fieldValidationFailed", one fieldList entry named 'attestationDetails.attestationValue.attestationQuantities', and message "1 validation error detected: Value [redacted] failed to satisfy constraint: Member must have length less than or equal to 50" — fixed text as in the shared template, with the field path and the limit 50 taken from the request and the model.
Emulator: 404 with __type "ResourceNotFoundException" and message "The requested resource was not found"; no reason, no fieldList; content-type application/x-amz-json-1.1.
Why: a client sending too many quantities is told the CONTRACT does not exist instead of that its list is too long — it will not retry with a shorter list, and SDK error-type dispatch routes to the not-found handler.
Fix: CreateContractualInvestmentAttestation's handler — run input validation before resolving contractArn/investmentSummaryId/investmentId, and the crate's awsJson error serializer for the content-type.
Traces: billing-create-contractual-investment-attestation-quantities-count-bound-refused#task#2 (cluster representative).

Cause 2 of 7 — CreateContractualInvestmentAttestation, required members inside investmentDistributions.
AWS: Smithy com.amazonaws.billing#InvestmentDistribution requires accountId and investmentAmount (Amount requires currencyAmount and currencyCode). A distribution entry missing them is refused 400 ValidationException with "3 validation errors detected: Value null at 'attestationDetails.investmentDistributions.1.member.accountId' failed to satisfy constraint: Member must not be null; Value null at 'attestationDetails.investmentDistributions.1.member.investmentAmount.currencyAmount' failed to satisfy constraint: Member must not be null; Value null at 'attestationDetails.investmentDistributions.1.member.investmentAmount.currencyCode' failed to satisfy constraint: Member must not be null" — fixed text "Value null at '", "' failed to satisfy constraint: Member must not be null", joiner "; "; the member paths come from the request.
Emulator: 404 ResourceNotFoundException "The requested resource was not found".
Why: as cause 1 — a missing-required-member defect in the caller's payload is reported as a nonexistent resource.
Fix: same handler, same ordering.
Traces: billing-create-attestation-currency-amount-needs-fraction#task#2 (cluster representative), also billing-create-attestation-distribution-currency-amount-form#task#4, billing-create-contractual-investment-attestation-investment-id-off-pattern-rejected#task#3.

Cause 3 of 7 — UntagResource, empty resourceTagKeys list.
AWS: refuses 400 with __type "com.amazonaws.billing.common.exceptions#ValidationException" and the fixed sentence "List of tag keys can't be empty" (no variable part).
Emulator: 404 ResourceNotFoundException "Resource not found", content-type application/x-amz-json-1.1.
Why: a caller that sent no keys is told the resource is gone and may delete/recreate it instead of fixing the call.
Fix: UntagResource's validation — the empty-list check must precede resourceArn resolution; plus the error serializer's content-type.
Traces: billing-untag-resource-tag-key-count-refused#task#1.

Cause 4 of 7 — UntagResource, tag-key length bound against an unresolved ARN.
AWS: the length violation on resourceTagKeys is refused 400 ValidationException regardless of whether the resourceArn resolves.
Emulator: 404, content-type application/x-amz-json-1.1.
Why: same inversion; the structural defect is masked by the lookup.
Fix: same ordering fix in UntagResource.
Traces: billing-untag-resource-tag-key-length-bound-rejected#task#1.

Cause 5 of 7 — CreateBillingView, a missing required clientToken is masked by the management-account gate.
AWS: refuses 400 with message "Missing required field clientToken" — fixed text; the variable part is the member name clientToken. The required-field check precedes the organization-management-account authorization gate.
Emulator: answers 400 with "User account is not an AWS Organization's management account. This operation is only permitted to management accounts." — the gate ran first, so the caller never learns a field is missing.
Why: a caller debugging a dropped clientToken is sent down an IAM/Organizations dead end; fixing the account does not fix the call.
Fix: CreateBillingView's handler — order the required-field validation ahead of the management-account gate.
Traces: billing-create-billing-view-client-token-off-pattern-rejected#task#3 (cluster representative), also billing-create-billing-view-cost-category-value-length-rejected#task#3 and #task#4, billing-create-billing-view-dimension-value-charset-and-length#task#2 and #task#4, billing-create-billing-view-tag-filter-key-length-rejected#task#3 and #task#4.

Cause 6 of 7 — ListTagsForResource, ValidationException.reason is fieldValidationFailed where AWS reports other.
AWS: for the managed-primary-view refusal the recorded reason is "other" (Smithy ValidationExceptionReason enum: unknownOperation | cannotParse | fieldValidationFailed | other) — the refusal is a semantic one about the addressed resource, not a field-constraint failure. Content-type application/x-amz-json-1.0.
Emulator: reason "fieldValidationFailed", content-type application/x-amz-json-1.1.
Why: reason is how a client distinguishes "your input is malformed, fix the field" from "this resource cannot be operated on"; mislabelling it makes a client surface a field error with no field.
Fix: ListTagsForResource's refusal construction (reason selection) and the crate's awsJson error serializer.
Traces: billing-untag-resource-managed-primary-view-rejected#task#2 (cluster representative), also #task#5.

Cause 7 of 7 — UntagResource, same reason/content-type divergence on the managed-primary-view refusal.
AWS: reason "other", content-type application/x-amz-json-1.0.
Emulator: reason "fieldValidationFailed", content-type application/x-amz-json-1.1.
Why: as cause 6.
Fix: UntagResource's refusal construction and the shared error serializer.
Traces: billing-untag-resource-managed-primary-view-rejected#task#3.

No open billing issue carries any of these replay keys. 20261129T124400Z-billing-getresourcepolicy-error-response and 20261217T172007Z-billing-splitcredit-answers-404-... are the nearest in spirit (status/code inversions) but are resolved and name different operations.

## Evidence
Replay of simparity-wire-aws-v1 (score 82.1%, 38 mismatched steps of 212).

Cause 1 — service=billing|CreateContractualInvestmentAttestation|status=400->404:
  status: expected 400, got 404
  $.__type: expected 'com.amazonaws.billing.common.exceptions#ValidationException', got 'ResourceNotFoundException'
  $.fieldList: expected [{"name": "attestationDetails.attestationValue.attestationQuantities", "message": "Value [redacted] failed to satisfy constraint: Member must have length less than or equal to 50"}], got None
  $.message: expected "1 validation error detected: Value at 'attestationDetails.attestationValue.attestationQuantities' failed to satisfy constraint: Member must have length less than or equal to 50", got 'The requested resource was not found'
  $.reason: expected 'fieldValidationFailed', got None
  $headers.content-type: expected 'application/x-amz-json-1.0', got 'application/x-amz-json-1.1'

Cause 2 — same key, affected_count 3:
  status: expected 400, got 404; $.__type: expected 'ValidationException', got 'ResourceNotFoundException'
  $.message: expected the 3-violation "Member must not be null" sentence for attestationDetails.investmentDistributions.1.member.{accountId, investmentAmount.currencyAmount, investmentAmount.currencyCode}, got 'The requested resource was not found'

Cause 3 — service=billing|UntagResource|status=400->404:
  status: expected 400, got 404
  $.__type: expected 'com.amazonaws.billing.common.exceptions#ValidationException', got 'ResourceNotFoundException'
  $.message: expected "List of tag keys can't be empty", got 'Resource not found'
  $headers.content-type: expected 'application/x-amz-json-1.0', got 'application/x-amz-json-1.1'

Cause 4 — service=billing|UntagResource|status=400->404|keys=$headers.content-type,status:
  status: expected 400, got 404; content-type expected 'application/x-amz-json-1.0', got 'application/x-amz-json-1.1'

Cause 5 — service=billing|CreateBillingView|status=400->400|keys=$.message, affected_count 7:
  $.message: expected 'Missing required field clientToken', got "User account is not an AWS Organization's management account. This operation is only permitted to management accounts."

Cause 6 — service=billing|ListTagsForResource|status=400->400|keys=$.reason,$headers.content-type, affected_count 2:
  $.reason: expected 'other', got 'fieldValidationFailed'
  $headers.content-type: expected 'application/x-amz-json-1.0', got 'application/x-amz-json-1.1'

Cause 7 — service=billing|UntagResource|status=400->400|keys=$.reason,$headers.content-type:
  $.reason: expected 'other', got 'fieldValidationFailed'
  $headers.content-type: expected 'application/x-amz-json-1.0', got 'application/x-amz-json-1.1'

Model citations (services/service-com-amazonaws-billing-awsbilling/smithy-model/com-amazonaws-billing-awsbilling.json): service_info protocols=[awsJson1_0]; AttestationQuantities @length max 50; InvestmentDistribution requires accountId + investmentAmount; CreateBillingView.clientToken (@idempotencyToken, pattern ^[a-zA-Z0-9-]+$); UntagResource errors include both ValidationException (400) and ResourceNotFoundException (404); ValidationExceptionReason enum = [unknownOperation, cannotParse, fieldValidationFailed, other].

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the simparity-wire-aws-v1 wire corpus.
3. Cause 1: fixture billing-create-contractual-investment-attestation-quantities-count-bound-refused, step task#2 — CreateContractualInvestmentAttestation with more than 50 attestationQuantities; expect 400 ValidationException, observe 404 ResourceNotFoundException.
4. Cause 2: fixture billing-create-attestation-currency-amount-needs-fraction, step task#2 — an investmentDistributions entry missing accountId and investmentAmount.{currencyAmount,currencyCode}.
5. Cause 3: fixture billing-untag-resource-tag-key-count-refused, step task#1 — UntagResource with an empty resourceTagKeys list.
6. Cause 4: fixture billing-untag-resource-tag-key-length-bound-rejected, step task#1 — UntagResource with an over-long tag key against an ARN that does not resolve.
7. Cause 5: fixture billing-create-billing-view-client-token-off-pattern-rejected, step task#3 — CreateBillingView omitting clientToken; expect 'Missing required field clientToken', observe the management-account refusal.
8. Cause 6: fixture billing-untag-resource-managed-primary-view-rejected, step task#2 — ListTagsForResource on the managed PRIMARY view; check $.reason and the response Content-Type.
9. Cause 7: same fixture, step task#3 — UntagResource on the managed PRIMARY view; same two checks.
