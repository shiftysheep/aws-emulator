Issue-Source: trace-sweep-divergence
Issue-Trace: billing-create-billing-view-client-token-off-pattern-rejected
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: billing-create-billing-view-client-token-off-pattern-rejected billing-create-billing-view-cost-category-value-length-rejected billing-create-billing-view-dimension-value-charset-and-length billing-create-billing-view-tag-filter-key-length-rejected billing-get-billing-preferences-next-token-length billing-get-billing-preferences-next-token-off-pattern-refused billing-untag-resource-tag-key-count-refused
Issue-Shape-Id: com.amazonaws.billing#AWSBilling
Issue-Key: billing|CreateBillingView|4xx->4xx|$.message
Issue-Key: billing|GetBillingPreferences|4xx->4xx|$.fieldList[*].message
Issue-Key: billing|GetBillingPreferences|4xx->4xx|$.message
Issue-Key: billing|UntagResource|4xx->4xx|$.message
Issue-Related: 20261229T133651Z-billing-refusal-messages-are-emulator-authored-and-two.md
Issue-Related: 20261229T133651Z-billing-validation-refusals-are-decided-after-resource-lookup.md
Issue-Finder-Service: com.amazonaws.billing#AWSBilling
Issue-Trace-Services: com.amazonaws.billing#AWSBilling
Issue-Commit: af02df7e9e1f7e6eba58031a1bd9b0fdc43f6551

# billing refusals bypass input validation and reword the ValidationException sentence

> _Note: this issue was identified against the code base at commit `af02df7e9e1f7e6eba58031a1bd9b0fdc43f6551`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateBillingView

## Description
THREE net-new causes in the billing crate, sharing one fault: a request that violates the MODELLED input contract is not refused by input validation at all. Another gate (an authorization gate, a resource lookup) or an emulator-authored sentence answers first, so the caller is told something other than "your request is malformed". AWS validates the request envelope FIRST and answers 400 ValidationException with reason 'fieldValidationFailed' and the AWS-worded sentence; only a structurally valid request reaches authorization or the resource store.

Service protocol note: Smithy service com.amazonaws.billing#AWSBilling declares awsJson1_0, which fixes the response Content-Type at 'application/x-amz-json-1.0' on error as well as success; cause 3 is served with 'application/x-amz-json-1.1'.

None of these three clusters is owned by an open issue: the replay reports owned_by=[] for all three. The nearest open issues are 20261229T133651Z-billing-validation-refusals-are-decided-after-resource-lookup.md and 20261229T133651Z-billing-refusal-messages-are-emulator-authored-and-two.md, which describe the same FAMILY of faults but carry no fixture#step replay key for these three clusters (their Issue-Trace-Ids are bare fixture ids with no step, so these causes are unplaceable against them and nothing re-replays them). They are named here for context only; this issue is what gates these three.

Cause 1 of 3 - CreateBillingView: a missing required clientToken is masked by the Organizations management-account gate.
AWS: Smithy CreateBillingView.clientToken is targeted at ClientToken (@idempotencyToken, pattern ^[a-zA-Z0-9-]+$); the required-field/pattern validation runs BEFORE the management-account authorization gate, and the recorded refusal is 400 with message 'Missing required field clientToken' - fixed text 'Missing required field ' plus the offending member name taken from the request (here clientToken).
Emulator: answers 400 but with "User account is not an AWS Organization's management account. This operation is only permitted to management accounts." - the authorization gate decided the request before validation ran. (Recorded behavior only for the precedence; the member name and the model's constraint come from the Smithy model.)
Why: a client that dropped (or mis-spelled) clientToken is sent down an IAM/Organizations dead end. Fixing the account does not fix the call, and retry logic that treats an authorization refusal as non-retryable abandons a request that is simply malformed. The same masking hides the cost-category / dimension / tag-filter value-constraint refusals in this cluster's other members.
Emulator component: CreateBillingView's handler ordering - input validation must precede the management-account gate.
Traces: billing-create-billing-view-client-token-off-pattern-rejected#task#3 (cluster representative); also affected billing-create-billing-view-cost-category-value-length-rejected#task#3 and #task#4, billing-create-billing-view-dimension-value-charset-and-length#task#2 and #task#4, billing-create-billing-view-tag-filter-key-length-rejected#task#3 and #task#4.

Cause 2 of 3 - GetBillingPreferences: the invalid-pagination-token refusal is emulator-authored and mis-classified.
AWS: GetBillingPreferences.nextToken targets PageToken (@length 1..4095, pattern ^[-a-zA-Z0-9+=/_]+$). A token that violates that contract is refused 400 ValidationException with message 'The provided token is invalid.' - fixed text with NO variable part, never echoing the token - reason 'fieldValidationFailed' (Smithy ValidationExceptionReason = unknownOperation|cannotParse|fieldValidationFailed|other), and one fieldList entry whose message is the same sentence 'The provided token is invalid.'
Emulator: message 'nextToken is not a token this service issued', reason 'cannotParse', and fieldList[0].message 'The pagination token is not valid.' - three emulator-authored strings, none of them AWS's wording, and a reason that says the envelope could not be parsed rather than that a field failed its constraint.
Why: reason is how a client distinguishes a parse failure from a field-constraint failure; paginating clients branch on it to decide whether to restart the page walk from the beginning or to surface a field error. The wording also differs between the top-level message and the fieldList entry, so a client that surfaces either one shows text no AWS runbook or log filter matches.
Emulator component: GetBillingPreferences' pagination-token validation - the refusal's message, reason and fieldList construction.
Traces: billing-get-billing-preferences-next-token-length#task#3 (cluster representative); also affected billing-get-billing-preferences-next-token-off-pattern-refused#task#2.

Cause 3 of 3 - UntagResource: an empty resourceTagKeys list is answered 404 instead of 400.
AWS: UntagResource requires resourceTagKeys (ResourceTagKeyList); an empty list is refused 400 with __type 'com.amazonaws.billing.common.exceptions#ValidationException' and the fixed sentence "List of tag keys can't be empty" (no variable part), served as application/x-amz-json-1.0. UntagResource models BOTH ValidationException (400) and ResourceNotFoundException (404), and the shape check precedes the resourceArn lookup.
Emulator: 404 with __type 'ResourceNotFoundException' and message 'Resource not found', served as application/x-amz-json-1.1 - the resource lookup decided the request first, and the envelope's content-type is the awsJson1_1 one.
Why: the caller is told the resource is gone when it in fact exists; a client may delete/recreate the resource, or take the not-found arm of its error dispatch, instead of fixing a call that sent no tag keys. SDK error-type dispatch keys off __type, so the ValidationException handler never runs.
Emulator component: UntagResource's validation ordering (empty-list check before resourceArn resolution) and the crate's shared awsJson error serializer for the content-type.
Traces: billing-untag-resource-tag-key-count-refused#task#1.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up=true, score 87.3%, 27 mismatched steps of 212, 13 divergence clusters. Three clusters carry neither a stub_path nor an owned_by.

Cause 1 - divergence_key service=billing|CreateBillingView|status=400->400|keys=$.message (affected_count 7), fixture billing-create-billing-view-client-token-off-pattern-rejected step task#3:
  $.message: expected 'Missing required field clientToken', got "User account is not an AWS Organization's management account. This operation is only permitted to management accounts."
  (status matches: 400 expected, 400 actual - only the refusal's identity is wrong)

Cause 2 - divergence_key service=billing|GetBillingPreferences|status=400->400|keys=$.fieldList[0].message,$.message,$.reason (affected_count 2), fixture billing-get-billing-preferences-next-token-length step task#3:
  $.message: expected 'The provided token is invalid.', got 'nextToken is not a token this service issued'
  $.fieldList[0].message: expected 'The provided token is invalid.', got 'The pagination token is not valid.'
  $.reason: expected 'fieldValidationFailed', got 'cannotParse'

Cause 3 - divergence_key service=billing|UntagResource|status=400->404|keys=$.__type,$.message,$headers.content-type,status, fixture billing-untag-resource-tag-key-count-refused step task#1:
  status: expected 400, got 404
  $.__type: expected 'com.amazonaws.billing.common.exceptions#ValidationException', got 'ResourceNotFoundException'
  $.message: expected "List of tag keys can't be empty", got 'Resource not found'
  $headers.content-type: expected 'application/x-amz-json-1.0', got 'application/x-amz-json-1.1'

Model citations (services/service-com-amazonaws-billing-awsbilling/smithy-model/com-amazonaws-billing-awsbilling.json, via smithy_query): CreateBillingView.clientToken -> ClientToken, @idempotencyToken, pattern ^[a-zA-Z0-9-]+$; CreateBillingView errors include ValidationException(400) and AccessDeniedException(403). GetBillingPreferences.nextToken -> PageToken @length(min 1, max 4095) pattern ^[-a-zA-Z0-9+=/_]+$; errors = AccessDenied(403), InternalServer(500), Throttling(429), Validation(400). UntagResource.resourceTagKeys -> ResourceTagKeyList (required); errors include ValidationException(400) AND ResourceNotFoundException(404). ValidationException members: message (required), reason (required, ValidationExceptionReason = unknownOperation|cannotParse|fieldValidationFailed|other), fieldList (ValidationExceptionField{name,message}). Service protocol awsJson1_0 -> Content-Type application/x-amz-json-1.0 on errors.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from that checkout.
2. Replay the simparity-wire-aws-v1 wire corpus against it.
3. Cause 1: fixture billing-create-billing-view-client-token-off-pattern-rejected, step task#3 - CreateBillingView with a clientToken that violates the modelled pattern/presence requirement from a non-management account. Expect 400 with 'Missing required field clientToken'; observe 400 with the management-account refusal sentence.
4. Cause 2: fixture billing-get-billing-preferences-next-token-length, step task#3 (and billing-get-billing-preferences-next-token-off-pattern-refused, step task#2) - GetBillingPreferences with a nextToken outside PageToken's length/pattern. Expect 400 ValidationException, reason 'fieldValidationFailed', message and fieldList[0].message both 'The provided token is invalid.'; observe reason 'cannotParse' and two different emulator-authored sentences.
5. Cause 3: fixture billing-untag-resource-tag-key-count-refused, step task#1 - UntagResource with an empty resourceTagKeys list against an ARN that exists. Expect 400 ValidationException "List of tag keys can't be empty" with Content-Type application/x-amz-json-1.0; observe 404 ResourceNotFoundException 'Resource not found' with application/x-amz-json-1.1.
