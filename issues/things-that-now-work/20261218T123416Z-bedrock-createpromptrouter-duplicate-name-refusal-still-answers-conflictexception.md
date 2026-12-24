Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock.create-prompt-router-duplicate-name-conflict-rejected
Issue-Shape-Id: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Key: bedrock.create-prompt-router-duplicate-name-conflict-rejected|run#8|AssertionError|assert code == "ValidationException", f"expected ValidationException, got {code!r}"
Issue-Finder-Service: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Commit: 32924ce52896d9498f3855ff52c14eeb38d40da3

# bedrock CreatePromptRouter duplicate-name refusal still answers ConflictException instead of ValidationException "... already exists."

> _Note: this issue was identified against the code base at commit `32924ce52896d9498f3855ff52c14eeb38d40da3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePromptRouter

## Description
REOPENS 20261213T213441Z-bedrock-createpromptrouter-refuses-a-duplicate-prompt-router-name.md: its fix left the call refused.

Cause 1 of 1: CreatePromptRouter's duplicate-prompt-router-name pre-condition is still raised in the wrong modeled error class, so the second create of a name that is already taken is refused with a code the client cannot match. Failing check: bedrock.create-prompt-router-duplicate-name-conflict-rejected.

AWS: Smithy (services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice/smithy-model/com-amazonaws-bedrock-amazonbedrockcontrolplaneservice.json) models CreatePromptRouter as POST /prompt-routers (success 200) with promptRouterName @required PromptRouterName (@length 1..64, pattern ^([0-9a-zA-Z][ _-]?)+$) and errors [AccessDeniedException 403, ConflictException 400, InternalServerException 500, ResourceNotFoundException 404, ServiceQuotaExceededException 400, ThrottlingException 429, TooManyTagsException 400, ValidationException 400]. The model does not state the message text, so for the wording this is recorded behavior only: a CreatePromptRouter whose promptRouterName equals an existing custom router's name is refused HTTP 400 ValidationException with the message "Failed to create the resource because the prompt router with name <promptRouterName> already exists." The FIXED text of that message is "Failed to create the resource because the prompt router with name " + " already exists."; the only VARIABLE part is <promptRouterName>, taken verbatim from the request (no ARN, id, number or timestamp appears in it). The refusal must also leave the pre-existing router untouched: exactly one router is listed under the name and its routingCriteria is unchanged, and a create under a fresh name still succeeds and is readable through GetPromptRouter.

Emulator: the second CreatePromptRouter with the same promptRouterName is refused with error code 'ConflictException' (replay: "AssertionError: expected ValidationException, got 'ConflictException'"). The check stops at the code comparison, so AWS's message text was never compared; since a different error shape is raised, the body carries that shape's own wording and not AWS's "Failed to create the resource because the prompt router with name ... already exists." sentence. ConflictException is modeled on this operation, but for resource-state conflicts, not for this name collision.

Why: a client that branches on the error code — SDK error-shape matching, an idempotency/retry wrapper, or a "name already taken, pick another" path keyed on ValidationException — does not recognize the refusal and treats a name collision as an unrelated state conflict. Error handling written against the emulator breaks on real AWS and vice versa, and the client also never sees the sentence that names which router name collided.

Fix: the duplicate-name pre-condition in the CreatePromptRouter handler of the bedrock control-plane crate must raise ValidationException carrying AWS's fixed message text with the request's promptRouterName interpolated, instead of ConflictException. The surrounding assertions of this check (one unchanged router under the name, a fresh name still creating a readable router) are not in evidence because the check aborts at the error-code assertion and must be re-verified after the class is corrected.

Related open issue that does NOT cover this check: 20261215T035116Z-bedrock-createpromptrouter-duplicate-name-refusal-carries-the-wrong.md. It is a WIRE finding whose recording demands the OPPOSITE classification (ConflictException with the message "A router named <name> already exists: <existingPromptRouterId>.") and it carries no replay key for this behavioral check. The emulator's current ConflictException is exactly what that issue asked for, which is why this behavioral check now fails; whoever works either one MUST reconcile the two before closing, because satisfying one as written re-breaks the other.

Traces: bedrock.create-prompt-router-duplicate-name-conflict-rejected.

## Evidence
Check bedrock.create-prompt-router-duplicate-name-conflict-rejected (verdict: mismatch):
  File "check_bedrock_create_prompt_router_duplicate_name_conflict_rejected.py", line 41, in run
    assert code == "ValidationException", f"expected ValidationException, got {code!r}"
  AssertionError: expected ValidationException, got 'ConflictException'

Expected (AWS): HTTP 400, error code ValidationException, Message = "Failed to create the resource because the prompt router with name <promptRouterName> already exists." — fixed text "Failed to create the resource because the prompt router with name " ... " already exists.", variable part <promptRouterName> taken from the request. Effect absent: exactly one router under that name, routingCriteria unchanged.
Actual (emulator): error code ConflictException, with that shape's own message (never compared, the check aborts at the code assertion).

Smithy consulted: CreatePromptRouter http POST /prompt-routers code 200; input clientRequestToken (IdempotencyToken 1..256), promptRouterName @required (1..64, ^([0-9a-zA-Z][ _-]?)+$), models @required, routingCriteria @required, fallbackModel @required, tags (0..200); errors AccessDeniedException 403, ConflictException 400, InternalServerException 500, ResourceNotFoundException 404, ServiceQuotaExceededException 400, ThrottlingException 429, TooManyTagsException 400, ValidationException 400.

Prior claim: 20261213T213441Z-bedrock-createpromptrouter-refuses-a-duplicate-prompt-router-name.md is marked FIXED and claimed to replace this ConflictException with ValidationException; the identical refusal is still returned on replay.

## Steps to Reproduce
1. bedrock.list_prompt_routers(type='default') and take models + fallbackModel from one default router.
2. bedrock.create_prompt_router(promptRouterName=<N>, models=<models>, routingCriteria={'responseQualityDifference': 10.0}, fallbackModel=<fallback>) -> succeeds and returns promptRouterArn.
3. Call create_prompt_router again with the SAME promptRouterName=<N> (e.g. responseQualityDifference 20.0).
4. Observe the refusal: the emulator answers error code ConflictException. AWS answers 400 ValidationException with "Failed to create the resource because the prompt router with name <N> already exists."
5. (Blocked by step 4 in the emulator) list_prompt_routers(type='custom') must show exactly one router named <N> still carrying responseQualityDifference 10.0, and a create under a fresh name must still succeed and be readable via get_prompt_router.
6. Replay check bedrock.create-prompt-router-duplicate-name-conflict-rejected to confirm.
