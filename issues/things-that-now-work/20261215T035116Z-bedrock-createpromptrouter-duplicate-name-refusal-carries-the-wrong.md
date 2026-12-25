Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-custom-prompt-router-create-list-delete
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-custom-prompt-router-create-list-delete
Issue-Shape-Id: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Key: bedrock|CreatePromptRouter|4xx->4xx|$.message
Issue-Key: bedrock|CreatePromptRouter|4xx->4xx|$headers.x-amzn-errortype
Issue-Finder-Service: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Commit: 6f275652b7db9842527b78446893a2a91ee7973c

# bedrock CreatePromptRouter duplicate-name refusal carries the wrong error class and a reworded message

> _Note: this issue was identified against the code base at commit `6f275652b7db9842527b78446893a2a91ee7973c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePromptRouter

## Description
Cause 1 of 1: CreatePromptRouter's duplicate-prompt-router-name refusal is answered in the wrong modeled error class and with the emulator's own message text instead of AWS's, so a client that branches on the error code or parses the message cannot identify the collision or the router it collided with (fixture bedrock-custom-prompt-router-create-list-delete, step task#4).

AWS: Smithy (services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice/smithy-model/com-amazonaws-bedrock-amazonbedrockcontrolplaneservice.json) models CreatePromptRouter POST /prompt-routers with promptRouterName @required PromptRouterName (length 1..64, pattern ^([0-9a-zA-Z][ _-]?)+$) and with BOTH ConflictException (client, httpError 400, documented "Error occurred because of a conflict while performing an operation") and ValidationException (client, httpError 400) among its errors. The recorded response for a second CreatePromptRouter using an already-taken promptRouterName is HTTP 400 whose message is "A router named <promptRouterName> already exists: <existingPromptRouterId>." — the FIXED text is "A router named " + " already exists: " + "."; the variable parts are the promptRouterName taken verbatim from the request and the identifier of the already-existing prompt router read out of service state (in the recording, name sim2real-probe-bedrock-router-d0c35ce2 and id 0000015mk3bc — per-run values that fill the template, not part of it). The recording's x-amzn-errortype header value is redacted by the corpus ('<shaped-not-asserted>'), so only its SHAPE is a requirement; the recorded shape is not the bare single-token name the emulator emits. Hypothesis: AWS classifies the name collision as ConflictException (the shape modeled on this operation for exactly this kind of conflict) and announces it with the protocol's qualified errortype form.

Emulator: answers 400 with $.message = "Failed to create the resource because the prompt router with name sim2real-probe-bedrock-router-d0c35ce2 already exists." and $headers.x-amzn-errortype = "ValidationException". Both diverge: the message is the emulator's own wording (it drops the existing router's id entirely and rewords the sentence), and the errortype header's shape does not match the recorded one (verdict shape_mismatch).

Why: a client that distinguishes a name collision from an input-validation failure — SDK error-shape matching, "name already taken, pick another" retry wrappers, or idempotency logic keyed on ConflictException — does not recognize the refusal and treats a retryable naming collision as a malformed request. A client that parses the message to recover the id of the conflicting router (to adopt or delete it) finds no id at all, because the emulator's wording omits it. Error-handling written against the emulator therefore breaks on real AWS, and vice versa.

Fix: the CreatePromptRouter handler's duplicate-name pre-condition in the bedrock control-plane crate — it must raise the conflict in the class the recording shows (ConflictException per the modeled error set), with AWS's fixed message text interpolating the request's promptRouterName and the existing router's id from state, and serialize x-amzn-errortype in the shape AWS uses, rather than a bare ValidationException with emulator-authored wording.

Related open issue that does NOT cover this divergence: 20261213T213441Z-bedrock-createpromptrouter-refuses-a-duplicate-prompt-router-name.md. That one is a BEHAVIORAL finding from the simparity-behavioral-aws-v1 suite and carries no wire replay key for this fixture step (owned_by is empty for this cluster); it also asserts the opposite classification (it demands ValidationException with "Failed to create the resource because the prompt router with name ... already exists.", which is precisely the emulator's current behavior that this recorded AWS response contradicts). Whoever fixes this must reconcile the two: the wire recording is the authority on the status, class and message shown here.

Traces: bedrock-custom-prompt-router-create-list-delete#task#4.

## Evidence
Fixture bedrock-custom-prompt-router-create-list-delete, step task#4, operation CreatePromptRouter, expected status 400 / actual status 400:
  $.message: value_mismatch — expected 'A router named sim2real-probe-bedrock-router-d0c35ce2 already exists: 0000015mk3bc.', got 'Failed to create the resource because the prompt router with name sim2real-probe-bedrock-router-d0c35ce2 already exists.'
  $headers.x-amzn-errortype: shape_mismatch — expected '<shaped-not-asserted>' (literal redacted; shape asserted), got 'ValidationException'
  divergence_key: service=bedrock|CreatePromptRouter|status=400->400|keys=$.message,$headers.x-amzn-errortype
  owned_by: [] (net-new), stub_path: "", affected_count: 1

Message template (requirement): fixed text "A router named " <promptRouterName> " already exists: " <existingPromptRouterId> "." — promptRouterName from the request, existingPromptRouterId from the emulator's own prompt-router state. The names/ids above are this recording's per-run values.

Smithy: CreatePromptRouter errors = [AccessDeniedException 403, ConflictException 400, InternalServerException 500, ResourceNotFoundException 404, ServiceQuotaExceededException 400, ThrottlingException 429, TooManyTagsException 400, ValidationException 400]; input promptRouterName @required, length 1..64, pattern ^([0-9a-zA-Z][ _-]?)+$; http POST /prompt-routers, success 200.

Replay summary: trace_set_id simparity-wire-aws-v1, emulator_up true, 362 steps (322 passed, 40 mismatched, 0 errored, 0 blocked), score 89.0%, divergence_count 9.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 wire corpus.
2. Replay fixture bedrock-custom-prompt-router-create-list-delete up to step task#4. Steps before it list the default prompt routers and create a custom prompt router with some promptRouterName N (models/fallbackModel taken from a default router, routingCriteria.responseQualityDifference set).
3. Step task#4 issues POST /prompt-routers (CreatePromptRouter) again with the SAME promptRouterName N.
4. Observe the refusal: the emulator answers 400 with x-amzn-errortype 'ValidationException' and message "Failed to create the resource because the prompt router with name N already exists."
5. The recorded AWS response for the same request is 400 with message "A router named N already exists: <id of the router created in the earlier step>." and an x-amzn-errortype whose shape is not the bare 'ValidationException' token (ConflictException is the class modeled for this conflict).
