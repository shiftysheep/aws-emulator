Issue-Source: trace-sweep-divergence
Issue-Trace: schemas-discoverer-description-length-at-maximum-and-one-over
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: schemas-discoverer-description-length-at-maximum-and-one-over schemas-discoverer-source-arn-length-bounds schemas-update-schema-client-token-length-bounds schemas-discover-events-count-ten-eleven-and-empty
Issue-Shape-Id: com.amazonaws.schemas#schemas
Issue-Key: schemas|CreateDiscoverer|4xx->4xx|$.Code
Issue-Key: schemas|CreateDiscoverer|4xx->4xx|$.Message
Issue-Key: schemas|CreateDiscoverer|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: schemas|UpdateDiscoverer|4xx->4xx|$.Code
Issue-Key: schemas|UpdateDiscoverer|4xx->4xx|$.Message
Issue-Key: schemas|UpdateDiscoverer|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: schemas|UpdateSchema|4xx->4xx|$.Code
Issue-Key: schemas|UpdateSchema|4xx->4xx|$.Message
Issue-Key: schemas|UpdateSchema|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: schemas|GetDiscoveredSchema|4xx->4xx|$.Code
Issue-Key: schemas|GetDiscoveredSchema|4xx->4xx|$.Message
Issue-Key: schemas|GetDiscoveredSchema|4xx->4xx|$headers.x-amzn-errortype
Issue-Finder-Service: com.amazonaws.schemas#schemas
Issue-Trace-Services: com.amazonaws.schemas#schemas
Issue-Commit: 5200948b8806c205a36235c0cc14b77f96f8b520

# schemas request refusals use ValidationException instead of BadRequestException MalformedRequest (5 causes)

> _Note: this issue was identified against the code base at commit `5200948b8806c205a36235c0cc14b77f96f8b520`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDiscoverer

## Description
Five net-new wire divergences, all in the schemas service, share one root cause: when the emulator refuses a request, the body it writes is not the error the schemas API returns. Four of them escape the service's modeled error set entirely (an `x-amzn-errortype: ValidationException` with an AWS-SDK-style constraint report, where schemas has no ValidationException at all), and the fifth returns the right error with invented message text. The schemas model (services/service-com-amazonaws-schemas-schemas/smithy-model/com-amazonaws-schemas-schemas.json) binds exactly one 400 to every one of these operations: `BadRequestException` (Smithy: BadRequestException, @error client, @httpError 400, required members `Code` and `Message`). Nothing in the model declares a ValidationException shape, so the response the emulator sends for these refusals is not a response any schemas client can deserialize as a modeled error.

Cause 1 of 5: CreateDiscoverer refuses an over-long Description with the wrong error class.
  AWS: Smithy: CreateDiscoverer.Description targets __stringMin0Max256 (@length min 0, max 256); the operation's only 400 is BadRequestException. Recorded response for a Description one byte over the maximum: HTTP 400 with body members `Code` = "MalformedRequest" and `Message` = "Malformed request.". Both strings are FIXED text for this error class — AWS does not name the member, the offending value or the limit in it, and there are no variable parts to substitute.
  Emulator: HTTP 400 but `Code` is absent and `Message` is "1 validation error detected: Value '<value>' at 'description' failed to satisfy constraint: Member must have length less than or equal to 256", with header `x-amzn-errortype: ValidationException`.
  Why: a client that branches on the error code sees no `Code` member at all and an error type its SDK's schemas model does not know, so the modeled `BadRequestException` catch never fires and the refusal surfaces as an unmodeled/unknown service error. Retry and user-facing error handling keyed on "MalformedRequest" is dead code against the emulator.
  Fix: the shared deserialize->validate step the schemas service is mounted on (smithy_server_runtime's centralized request walk, the constraint-violation-to-error mapping) must render a constraint violation as this service's modeled 400, not as a generic restJson1 ValidationException; the per-operation handlers already construct BadRequestException correctly (see services/service-com-amazonaws-schemas-schemas/src/ops/create_discoverer.rs:162-181).
  Traces: schemas-discoverer-description-length-at-maximum-and-one-over#task#2 (cluster also covers schemas-discoverer-source-arn-length-bounds#task#1 and #task#4).

Cause 2 of 5: UpdateDiscoverer refuses an over-long Description with the wrong error class.
  AWS: Smithy: UpdateDiscoverer.Description targets __stringMin0Max256 (@length min 0, max 256); errors are BadRequestException/ForbiddenException/InternalServerErrorException/NotFoundException/ServiceUnavailableException/UnauthorizedException. Recorded response: HTTP 400, `Code` = "MalformedRequest", `Message` = "Malformed request." (fixed text, no variable parts).
  Emulator: HTTP 400 with no `Code`, `Message` = "1 validation error detected: Value '<value>' at 'description' failed to satisfy constraint: Member must have length less than or equal to 256", `x-amzn-errortype: ValidationException`.
  Why: same as cause 1 — the refusal is not a modeled schemas error, so SDK error matching fails.
  Fix: same shared validation-to-error mapping for this service.
  Traces: schemas-discoverer-description-length-at-maximum-and-one-over#task#5.

Cause 3 of 5: UpdateSchema refuses an over-long ClientTokenId with the wrong error class.
  AWS: Smithy: UpdateSchema.ClientTokenId targets __stringMin0Max36 (@length min 0, max 36, @idempotencyToken); the operation's only 400 is BadRequestException. Recorded response: HTTP 400, `Code` = "MalformedRequest", `Message` = "Malformed request." (fixed text).
  Emulator: HTTP 400 with no `Code`, `Message` = "1 validation error detected: Value '<value>' at 'clientTokenId' failed to satisfy constraint: Member must have length less than or equal to 36", `x-amzn-errortype: ValidationException`.
  Why: same as cause 1; additionally the emulator's message leaks the caller's idempotency token back in the error text, which AWS does not do.
  Fix: same shared validation-to-error mapping for this service.
  Traces: schemas-update-schema-client-token-length-bounds#task#3.

Cause 4 of 5: GetDiscoveredSchema refuses an empty Events list with the wrong error class.
  AWS: Smithy: GetDiscoveredSchema.Events targets __listOfGetDiscoveredSchemaVersionItemInput (@length min 1, max 10) and is @required; the operation's only 400 is BadRequestException. Recorded response for `Events: []`: HTTP 400, `Code` = "MalformedRequest", `Message` = "Malformed request." (fixed text).
  Emulator: HTTP 400 with no `Code`, `Message` = "1 validation error detected: Value '0 items' at 'events' failed to satisfy constraint: Member must have length greater than or equal to 1", `x-amzn-errortype: ValidationException`.
  Why: same as cause 1 — a caller sending an empty sample gets an error its schemas client cannot classify.
  Fix: same shared validation-to-error mapping for this service.
  Traces: schemas-discover-events-count-ten-eleven-and-empty#task#3.

Cause 5 of 5: CreateDiscoverer's malformed-SourceArn refusal carries invented message text.
  AWS: SourceArn is modeled only by length (Smithy: CreateDiscoverer.SourceArn targets __stringMin20Max1600, @length min 20 max 1600, @required), so the ARN form is a service-side rule: recorded behavior only. The recording shows HTTP 400 with `Message` = "Source ARN must be a valid ARN." — fixed text in full, with no variable parts: AWS does not echo the rejected ARN or spell out an ARN grammar. The error code the emulator returns here already matches the recording.
  Emulator: HTTP 400 with the matching code but `Message` = "SourceArn must be the ARN of the event source to discover schemas from, in the form arn:<partition>:<service>:<region>:<account>:<resource>.".
  Why: the message is a requirement of the error, and clients and test suites that assert on, log or display AWS's wording see text AWS never sends; the two messages also disagree on the member's spelling ("Source ARN" vs "SourceArn").
  Fix: the message builder for this refusal in the schemas service's state module (`crate::state::source_arn_not_an_arn`, reached from the CreateDiscoverer handler).
  Traces: schemas-discoverer-source-arn-length-bounds#task#2 (cluster also covers #task#3).

No open issue covers any of these: the open schemas issues concern response framing (20261118T060835Z-schemas-response-payload-framing-still-diverges-from-aws.md), the AWS-managed CloudTrail document (20261122T071708Z-schemas-aws-managed-cloudtrail-document-still-diverges-on.md), ListSchemas seeding (20261229T040448Z-schemas-listschemas-catalog-group-1-diverges-from-aws-lastmodified.md) and the TagResource stub.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up=true, 229 of 323 steps mismatched).

Cause 1 — schemas-discoverer-description-length-at-maximum-and-one-over#task#2, CreateDiscoverer, status 400 -> 400:
  $.Code: missing (expected 'MalformedRequest', got None)
  $.Message: value_mismatch (expected 'Malformed request.', got "1 validation error detected: Value 'Discovers order events on its own bus. ... [257 bytes]' at 'description' failed to satisfy constraint: Member must have length less than or equal to 256")
  $headers.x-amzn-errortype: shape_mismatch (got 'ValidationException')

Cause 2 — schemas-discoverer-description-length-at-maximum-and-one-over#task#5, UpdateDiscoverer, status 400 -> 400: same three deltas ($.Code missing, $.Message replaced by the "1 validation error detected ... 'description' ... less than or equal to 256" text, x-amzn-errortype ValidationException).

Cause 3 — schemas-update-schema-client-token-length-bounds#task#3, UpdateSchema, status 400 -> 400:
  $.Code: missing (expected 'MalformedRequest', got None)
  $.Message: value_mismatch (expected 'Malformed request.', got "1 validation error detected: Value '<36+1-char token>' at 'clientTokenId' failed to satisfy constraint: Member must have length less than or equal to 36")
  $headers.x-amzn-errortype: shape_mismatch (got 'ValidationException')

Cause 4 — schemas-discover-events-count-ten-eleven-and-empty#task#3, GetDiscoveredSchema, status 400 -> 400:
  $.Code: missing (expected 'MalformedRequest', got None)
  $.Message: value_mismatch (expected 'Malformed request.', got "1 validation error detected: Value '0 items' at 'events' failed to satisfy constraint: Member must have length greater than or equal to 1")
  $headers.x-amzn-errortype: shape_mismatch (got 'ValidationException')

Cause 5 — schemas-discoverer-source-arn-length-bounds#task#2, CreateDiscoverer, status 400 -> 400:
  $.Message: value_mismatch (expected 'Source ARN must be a valid ARN.', got 'SourceArn must be the ARN of the event source to discover schemas from, in the form arn:<partition>:<service>:<region>:<account>:<resource>.')
  (no other member diverged, so the error code and status already match)

Model evidence (smithy_query on services/service-com-amazonaws-schemas-schemas/smithy-model/com-amazonaws-schemas-schemas.json): BadRequestException {Code: required __string, Message: required __string}, @httpError 400; it is the ONLY 4xx-class request-validation error bound to CreateDiscoverer, UpdateDiscoverer, UpdateSchema and GetDiscoveredSchema. No ValidationException shape exists in the schemas model.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the wire corpus (trace set simparity-wire-aws-v1).
3. Cause 1: POST /v1/discoverers (CreateDiscoverer) with a valid SourceArn and a Description of 257 characters -> expect 400 {"Code":"MalformedRequest","Message":"Malformed request."}; observe a 400 whose body has no Code, a "1 validation error detected..." Message and header x-amzn-errortype: ValidationException. Fixture schemas-discoverer-description-length-at-maximum-and-one-over, step task#2.
4. Cause 2: PUT /v1/discoverers/id/{DiscovererId} (UpdateDiscoverer) with a 257-character Description -> same expectation, same divergence. Fixture schemas-discoverer-description-length-at-maximum-and-one-over, step task#5.
5. Cause 3: PUT /v1/registries/name/{RegistryName}/schemas/name/{SchemaName} (UpdateSchema) with a 37-character ClientTokenId -> same expectation, same divergence. Fixture schemas-update-schema-client-token-length-bounds, step task#3.
6. Cause 4: POST /v1/discover (GetDiscoveredSchema) with Events: [] and a valid Type -> same expectation, same divergence. Fixture schemas-discover-events-count-ten-eleven-and-empty, step task#3.
7. Cause 5: POST /v1/discoverers (CreateDiscoverer) with a SourceArn that is 20..1600 characters but not an ARN -> expect Message "Source ARN must be a valid ARN."; observe the emulator's own "SourceArn must be the ARN of the event source..." wording. Fixture schemas-discoverer-source-arn-length-bounds, step task#2.
