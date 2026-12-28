Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-custom-prompt-router-create-list-delete
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-custom-prompt-router-create-list-delete
Issue-Shape-Id: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Key: bedrock|CreatePromptRouter|4xx->4xx|$headers.x-amzn-errortype
Issue-Related: 20261224T231403Z-bedrock-multi-constraint-validationexception-messages-order-length-before.md
Issue-Finder-Service: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Commit: ac317f8d2ba1bc4ab7a6010cd7f37df960e08f3a

# bedrock CreatePromptRouter duplicate-name refusal uses the wrong error type and message

> _Note: this issue was identified against the code base at commit `ac317f8d2ba1bc4ab7a6010cd7f37df960e08f3a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePromptRouter

## Description
One net-new cause, found by replaying the wire fixture corpus against the emulator. The other 36 divergence clusters this replay reported for bedrock are already owned by open issues that carry their replay keys, so they are not repeated here.

Cause 1 of 1: CreatePromptRouter refuses a second create that reuses an existing promptRouterName with a non-AWS error message and an error type the recording's shape assertion rejects.

  AWS:      Smithy: CreatePromptRouter (POST /prompt-routers, success 200) takes promptRouterName as @required with @length 1..64 and @pattern ^([0-9a-zA-Z][ _-]?)+$, and models ConflictException (httpError 400) alongside ValidationException (httpError 400), ServiceQuotaExceededException (400), ResourceNotFoundException (404), AccessDeniedException (403), ThrottlingException (429) and TooManyTagsException (400). The already-exists pre-condition is the conflict case the operation models ConflictException for. Recorded behavior for the wire shape: the refusal is HTTP 400 and the body carries message "A router named <promptRouterName> already exists: <promptRouterId>." — the fixed text is "A router named " ... " already exists: " ... "."; the first variable part is the promptRouterName taken verbatim from the request and the second is the 12-character id of the router already holding that name, read from the emulator's own state (the recording happens to show the name sim2real-probe-bedrock-router-61df65de and the id 0000016m9oxr, which are per-run values filling that template, not part of it). The recording does not assert the x-amzn-errortype header literally, only its shape, and that shape assertion rejects 'ValidationException'.

  Emulator: the status is right (400) but both the body message and the error type diverge. The emulator answers message "Failed to create the resource because the prompt router with name <promptRouterName> already exists." and sets header x-amzn-errortype: 'ValidationException', which the replay reports as a shape_mismatch against the recorded errortype shape. Replay detail, verbatim: "$.message: value_mismatch (expected 'A router named sim2real-probe-bedrock-router-61df65de already exists: 0000016m9oxr.', got 'Failed to create the resource because the prompt router with name sim2real-probe-bedrock-router-61df65de already exists.')" and "$headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ValidationException')".

  Why:      a client that branches on the modelled error class takes the wrong branch: code written to catch the conflict class for a name collision (rename and retry, or report the colliding resource) never fires, while generic ValidationException handling treats the collision as a malformed request and will not retry under a different name. Clients that surface the service message to users, or that parse the colliding router's id out of it to adopt the existing router instead of creating a new one, get a sentence with no id in it at all, so the id is unrecoverable from the refusal.

  Fix:      the duplicate-promptRouterName pre-condition in the CreatePromptRouter handler and the error it raises: emit the modelled conflict error for an existing name (CreatePromptRouter models ConflictException at httpError 400) rather than ValidationException, and render AWS's sentence "A router named <name> already exists: <id>." with the request's promptRouterName and the stored router's id substituted. Note for the fixer: the open behavioral issue 20261225T150642Z-bedrock-3-net-new-causes-duplicate-prompt-router.md covers this same refusal from a behavioral check and asserts the opposite error code (it reports ConflictException as wrong and ValidationException as right); that issue is NOT recorded as owning this fixture step, and this wire recording's shape assertion rejects 'ValidationException'. Reconcile the two before changing the code, and in either case the message text above is the unambiguous requirement from this recording.

  Traces:   bedrock-custom-prompt-router-create-list-delete#task#4 (the cluster's only member).

## Evidence
Fixture bedrock-custom-prompt-router-create-list-delete, step task#4, operation CreatePromptRouter, verdict mismatch.

expected status: 400 / actual status: 400 (status agrees)

$.message
  expected: 'A router named sim2real-probe-bedrock-router-61df65de already exists: 0000016m9oxr.'
  actual:   'Failed to create the resource because the prompt router with name sim2real-probe-bedrock-router-61df65de already exists.'
  (fixed text: "A router named " / " already exists: " / "."; variables: promptRouterName from the request, and the existing router's 12-char id from state)

$headers.x-amzn-errortype
  expected: '<shaped-not-asserted>' — the recorded value is redacted, its shape is asserted
  actual:   'ValidationException' — reported as shape_mismatch

Smithy (services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice): CreatePromptRouter errors = AccessDeniedException(403), ConflictException(400), InternalServerException(500), ResourceNotFoundException(404), ServiceQuotaExceededException(400), ThrottlingException(429), TooManyTagsException(400), ValidationException(400); promptRouterName @required @length 1..64 @pattern ^([0-9a-zA-Z][ _-]?)+$.

affected_count: 1 (no further cluster members).

## Steps to Reproduce
1. Call ListPromptRouters(type='default') and borrow a default router's models and fallbackModel.
2. Call CreatePromptRouter with a fresh promptRouterName N, those models, fallbackModel, and routingCriteria {'responseQualityDifference': 10.0}. It succeeds and returns a promptRouterArn.
3. Call CreatePromptRouter again with the SAME promptRouterName N (any routingCriteria).
4. Inspect the refusal: HTTP status, the x-amzn-errortype header and the body's message field.
   Observed: 400 with x-amzn-errortype 'ValidationException' and message 'Failed to create the resource because the prompt router with name N already exists.'
   Recorded AWS: 400 with an errortype whose shape rejects 'ValidationException' and message 'A router named N already exists: <id-of-existing-router>.'
5. Equivalent replay: replay fixture bedrock-custom-prompt-router-create-list-delete and read step task#4.
