Issue-Source: trace-sweep-divergence
Issue-Trace: marketplacemetering-batch-meter-usage-product-code-and-batch-size-refusals
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: marketplacemetering-batch-meter-usage-product-code-and-batch-size-refusals marketplacemetering-batch-meter-usage-request-validation meteringmarketplace-batch-meter-usage-product-code-refusals meteringmarketplace-batch-meter-usage-record-identity-rejected marketplacemetering-meter-usage-request-validation meteringmarketplace-meter-usage-request-validation-precedes-platform-check
Issue-Shape-Id: com.amazonaws.marketplacemetering#AWSMPMeteringService
Issue-Key: meteringmarketplace|BatchMeterUsage|4xx->4xx|$.__type
Issue-Key: meteringmarketplace|BatchMeterUsage|4xx->4xx|$.message
Issue-Key: meteringmarketplace|MeterUsage|4xx->4xx|$.__type
Issue-Key: meteringmarketplace|MeterUsage|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.marketplacemetering#AWSMPMeteringService
Issue-Trace-Services: com.amazonaws.marketplacemetering#AWSMPMeteringService
Issue-Commit: 3536388e94709e3875cfd421f7e77c7332124913

# meteringmarketplace — 2 causes: productCode request validation is skipped, so domain errors answer malformed BatchMeterUsage/MeterUsage requests

> _Note: this issue was identified against the code base at commit `3536388e94709e3875cfd421f7e77c7332124913`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchMeterUsage

## Description
Both causes are the same defect seen on two operations: the AWS Marketplace Metering front end validates the request's `productCode` member against its modelled constraints BEFORE any domain, entitlement, authorization or platform check runs, and reports a failure as an unmodelled `ValidationException` whose message names the member, the offending value and the constraint it failed. This emulator performs no such request-validation pass at all: it carries the malformed value straight into the operation's business logic, which then refuses it with one of the operation's own modelled/domain errors. The result is the right HTTP status (400) with the wrong error type and the wrong message on every malformed-input path.

Cause 1 of 2: BatchMeterUsage with `productCode` absent/null is refused by the product-code lookup instead of by request validation.
AWS: recorded behavior only (the constraint itself is modelled; the error shape is not). Smithy: AWSMPMeteringService#BatchMeterUsage input BatchMeterUsageRequest.ProductCode targets `ProductCode` (@length min 0, max 255, @pattern ^[-a-zA-Z0-9/=:_.@]*$) and carries @default "" / addedDefault; `ValidationException` is NOT a shape in the model (smithy_query query=shape shape=ValidationException -> "shape 'ValidationException' not found"), so it is the service front end's constraint-validation error, not an operation error. The recording shows HTTP 400 with `$.__type` = "ValidationException" and `$.message` = "Value null at 'productCode' failed to satisfy constraint: Member must not be null". In that message the fixed text for this error class is "Value ", " at '", "' failed to satisfy constraint: " and the constraint clause "Member must not be null"; the variable parts are the rendered value (`null` here, because the request omitted the member) and the member name taken from the request (`productCode`).
Emulator: replies HTTP 400 but with `$.__type` = "InvalidProductCodeException" and `$.message` = "ProductCode:  is invalid" — i.e. the null/absent product code is passed through to the product-code match step, which raises the modelled InvalidProductCodeException ("The product code passed does not match the product code used for publishing the product") and interpolates the empty value into its own message. No validation error is produced for any member of the request.
Why: a client cannot tell a malformed request from a legitimately wrong product code. Code that treats InvalidProductCodeException as "this product is not mine / not published" (give up, alert the seller) will take that branch for what is really a client-side serialization bug, and code that retries after fixing validation errors never sees a ValidationException to key on. The message also leaks an empty-string product code where AWS names the member that was null.
Fix: BatchMeterUsage's input validation in the meteringmarketplace service crate — add the request-validation pass that runs before the handler's domain logic and emits the awsJson error type `ValidationException` with HTTP 400 and the message template above, and stop the handler from substituting an absent product code into InvalidProductCodeException.
Traces: fixture marketplacemetering-batch-meter-usage-product-code-and-batch-size-refusals step task#5 (representative), plus the cluster's other members marketplacemetering-batch-meter-usage-request-validation#task#3 and #task#4, meteringmarketplace-batch-meter-usage-product-code-refusals#task#2 and #task#4, meteringmarketplace-batch-meter-usage-record-identity-rejected#task#1 and #task#2 (8 steps total).

Cause 2 of 2: MeterUsage with an empty `productCode` is refused by the authorization/platform gate instead of by request validation.
AWS: recorded behavior only for the error shape; the constraint is in the model. Smithy: MeterUsage input MeterUsageRequest.ProductCode is @required and targets `ProductCode`; the recorded front end additionally refuses a zero-length value. The recording shows HTTP 400 with `$.__type` = "ValidationException" and `$.message` = "Value '' at 'productCode' failed to satisfy constraint: Member must have length greater than or equal to 1". Fixed text: "Value '", "' at '", "' failed to satisfy constraint: Member must have length greater than or equal to "; variable parts: the submitted value (empty here), the member name `productCode` from the request, and the minimum length from the constraint. The ordering requirement is the point: validation of the request is reported before the caller's authorization and platform eligibility are considered.
Emulator: replies HTTP 400 but with `$.__type` = "AccessDeniedException" and `$.message` = "User is not authorized to call MeterUsage or calling from an unsupported platform." — the empty product code is never validated, and the request falls through to the authorization/platform gate, which answers first.
Why: a client sees an authorization/platform failure for a request that AWS rejects as malformed. Integration code that branches on AccessDeniedException will go down the "re-subscribe / move to a supported platform / escalate IAM" path forever, because the real fault — an empty productCode it could fix locally — is never reported, and the modelled error vocabulary the SDK exposes for MeterUsage does not include AccessDeniedException at all.
Fix: MeterUsage's input validation and handler ordering in the meteringmarketplace service crate — validate ProductCode (and the other constrained members) and emit `ValidationException`/400 with the message template above before the authorization and platform-support gate is consulted.
Traces: fixture marketplacemetering-meter-usage-request-validation step task#4 (representative), plus meteringmarketplace-meter-usage-request-validation-precedes-platform-check#task#1 (3 steps total).

Related but not covering this: the open issue "RegisterUsage returns ValidationException instead of PlatformNotSupportedException outside a container platform" (20261221T232217Z-...) is the mirror-image defect on a different operation — there the emulator emits a productCode length ValidationException where AWS raises a domain error; it carries no replay key for either cause filed here.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout: 74 steps, 65 passed, 9 mismatched, 0 errored, 0 blocked; score 87.8%. Both clusters below are verdict=mismatch with expected_status=400 and actual_status=400, and neither carries a stub_path or an owned_by.

Cause 1 — divergence_key service=meteringmarketplace|BatchMeterUsage|status=400->400|keys=$.__type,$.message, representative marketplacemetering-batch-meter-usage-product-code-and-batch-size-refusals#task#5, 7 further affected steps:
  expected $.__type  = "ValidationException"
  actual   $.__type  = "InvalidProductCodeException"
  expected $.message = "Value null at 'productCode' failed to satisfy constraint: Member must not be null"
  actual   $.message = "ProductCode:  is invalid"
  affected: marketplacemetering-batch-meter-usage-request-validation#task#3, marketplacemetering-batch-meter-usage-request-validation#task#4, meteringmarketplace-batch-meter-usage-product-code-refusals#task#2, meteringmarketplace-batch-meter-usage-product-code-refusals#task#4, meteringmarketplace-batch-meter-usage-record-identity-rejected#task#1, meteringmarketplace-batch-meter-usage-record-identity-rejected#task#2

Cause 2 — divergence_key service=meteringmarketplace|MeterUsage|status=400->400|keys=$.__type,$.message, representative marketplacemetering-meter-usage-request-validation#task#4, 1 further affected step:
  expected $.__type  = "ValidationException"
  actual   $.__type  = "AccessDeniedException"
  expected $.message = "Value '' at 'productCode' failed to satisfy constraint: Member must have length greater than or equal to 1"
  actual   $.message = "User is not authorized to call MeterUsage or calling from an unsupported platform."
  affected: meteringmarketplace-meter-usage-request-validation-precedes-platform-check#task#1

Model evidence (services/service-com-amazonaws-marketplacemetering-awsmpmeteringservice/smithy-model/com-amazonaws-marketplacemetering-awsmpmeteringservice.json): BatchMeterUsageRequest.ProductCode -> ProductCode @length(0,255) @pattern ^[-a-zA-Z0-9/=:_.@]*$ with @default ""; MeterUsageRequest.ProductCode @required -> same shape; BatchMeterUsage errors do not include any ValidationException, and the shape ValidationException does not exist in the model (front-end constraint error); InvalidProductCodeException is errorKind client, httpError 400, doc "The product code passed does not match the product code used for publishing the product."; AccessDeniedException is not among MeterUsage's modelled errors.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from this checkout (the data listener answers on the replay port, /__admin/health = 200).
2. Replay the wire corpus simparity-wire-aws-v1.
3. Cause 1: replay fixture marketplacemetering-batch-meter-usage-product-code-and-batch-size-refusals, step task#5 — POST an awsJson1_1 AWSMPMeteringService.BatchMeterUsage request whose body omits (sends null for) productCode. Observe HTTP 400 with __type "InvalidProductCodeException" and message "ProductCode:  is invalid" instead of __type "ValidationException" with message "Value null at 'productCode' failed to satisfy constraint: Member must not be null". The same substitution appears on the 7 other steps listed in the evidence.
4. Cause 2: replay fixture marketplacemetering-meter-usage-request-validation, step task#4 — POST an awsJson1_1 AWSMPMeteringService.MeterUsage request with productCode set to the empty string. Observe HTTP 400 with __type "AccessDeniedException" and message "User is not authorized to call MeterUsage or calling from an unsupported platform." instead of __type "ValidationException" with message "Value '' at 'productCode' failed to satisfy constraint: Member must have length greater than or equal to 1". Likewise on meteringmarketplace-meter-usage-request-validation-precedes-platform-check#task#1.
5. Re-replay both fixtures after the fix: request validation must answer before the product-code lookup (BatchMeterUsage) and before the authorization/platform gate (MeterUsage).
