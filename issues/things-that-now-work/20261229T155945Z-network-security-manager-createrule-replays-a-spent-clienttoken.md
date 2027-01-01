Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: network-security-manager.create-rule-reused-client-token-with-changed-configuration-rejected
Issue-Shape-Id: com.amazonaws.networksecuritymanager#PiccoloCustomerAPIService
Issue-Key: network-security-manager.create-rule-reused-client-token-with-changed-configuration-rejected|_refusal#9|AssertionError|raise AssertionError(f"the call was expected to be refused but answered {answer!r}")
Issue-Finder-Service: com.amazonaws.networksecuritymanager#PiccoloCustomerAPIService
Issue-Trace-Services: com.amazonaws.networksecuritymanager#PiccoloCustomerAPIService
Issue-Commit: 7c892294bcdec5c957f6d59b92db7685bc78928a

# network-security-manager CreateRule replays a spent clientToken instead of refusing a changed request with ValidationException

> _Note: this issue was identified against the code base at commit `7c892294bcdec5c957f6d59b92db7685bc78928a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateRule

## Description
Cause 1 of 1: CreateRule does not compare a reused clientToken against the parameters it was originally spent on, so a second CreateRule that reuses a token with a DIFFERENT request body is silently answered with the original rule instead of being refused.

AWS: Smithy (com.amazonaws.networksecuritymanager#CreateRule) models `clientToken` as `IdempotencyToken` with `@idempotencyToken` (len 1..64, pattern ^[\x21-\x7E]+$) and documents it as "If you retry a request with the same client token and the same parameters, the service returns the result of the original successful request." — the replay contract is conditioned on the parameters being the SAME. CreateRule models `ValidationException` (errorKind client, httpError 400, members message required, reason, fieldList) for this class. Recorded behavior: a CreateRule reusing a clientToken already spent on an accepted CreateRule, with a changed `configuration` (DefaultAction Allow -> DefaultAction Block) and everything else unchanged, is refused with HTTP 400, error code `ValidationException` and message `The clientToken was already used for a different request. Use a new clientToken for a new request, or resend the original request unchanged.` That message is entirely FIXED text for this error class — it interpolates nothing from the request or from state (no token, name, id or member name appears in it), so it must be reproduced verbatim. No rule is created for the changed request; the original rule keeps its original configuration at version 1, and a fresh clientToken carrying the same changed body IS accepted as a new, distinct rule.

Emulator: the second call is accepted. It answers HTTP 201 with the FIRST request's stored record — ruleType CONFIGURATION, configuration {"DefaultAction": {"Allow": {}}}, status ACTIVE, version "1" — i.e. the changed `configuration` in the request is ignored and the original result is replayed unconditionally. `src/ops/create_rule.rs` looks the token up with `state::idempotency_key(Self::NAME, token)` and, on a hit, returns `output_of(existing)` with no comparison of the current `input` against the parameters recorded for that key; its own comment asserts "this service models no parameter-mismatch error, so a replay never becomes a failure", which the recorded behavior contradicts (ValidationException IS modeled on this operation).

Why: a client relying on AWS's behavior loses its safety net for token reuse. A caller that mutates its request but forgets to roll the idempotency token — a very common bug in retry/queue-driven provisioning code — gets a 201 that looks like "your Block rule was created", while the account actually holds only the earlier Allow rule. Against the emulator the bug is invisible and the subsequent GetRule/ListRules reads appear consistent; against AWS the same code takes a 400 it never handled. The divergence inverts a refusal into an apparent success and silently drops the caller's requested configuration.

Fix: the CreateRule handler's idempotency path in services/service-com-amazonaws-networksecuritymanager-piccolocustomerapiservice/src/ops/create_rule.rs, plus the idempotent-call record in crate::state that it reads: the remembered call must retain enough of the original request (the idempotency-relevant members: ruleName, firewallType, ruleType, configuration, ruleDescription, isPublished, tags) for the handler to compare the incoming input against it. On a match, replay as today; on any difference, return CreateRuleErrorModeled::ValidationException with HTTP 400 and the fixed message above, and mint nothing.

Traces: the failing check below; the emulator's accepted 201 body is quoted in its AssertionError.

## Evidence
Check network-security-manager.create-rule-reused-client-token-with-changed-configuration-rejected.

Sequence: CreateRule{ruleName=N, firewallType=WAF, ruleType=CONFIGURATION, configuration={DefaultAction:{Allow:{}}}, isPublished=true, clientToken=T} -> accepted (rule R1, configuration Allow, version 1). Then CreateRule with the SAME body except configuration={DefaultAction:{Block:{}}} and the SAME clientToken=T.

Expected (recorded AWS): HTTP 400, Error.Code = "ValidationException", Error.Message = "The clientToken was already used for a different request. Use a new clientToken for a new request, or resend the original request unchanged." (fixed text, no interpolated values). No new rule; GetRule on R1 still reads configuration {DefaultAction:{Allow:{}}} at version "1"; ListRules settles on exactly the two ACCEPTED creates (original + the fresh-token Block create).

Actual (emulator): HTTP 201 with the original record replayed:
  {'ResponseMetadata': {'HTTPStatusCode': 201, ...}, 'ruleId': '718038bbe625513072f42e1830ffa6931', 'ruleArn': 'arn:aws:network-security-manager:us-west-2:000000000000:rule:718038bbe625513072f42e1830ffa6931', 'ruleName': 'sim2real-behav-nsm-tokmis-1bf7407cc4b8', 'firewallType': 'WAF', 'ruleType': 'CONFIGURATION', 'configuration': {'DefaultAction': {'Allow': {}}}, 'status': 'ACTIVE', 'version': '1', 'updateToken': 'd3c31974-...', 'isSnapshot': False, 'hasPublishedVersion': True, 'updatedAt': ...}
(the ids, ARN, name, updateToken and timestamp above are per-run values, not requirements; the requirement is the 400/ValidationException/message vs the observed 201 replay)

The harness reports: AssertionError: the call was expected to be refused but answered {...}.

Smithy citations: CreateRule.clientToken -> IdempotencyToken, @idempotencyToken, length 1..64, pattern ^[\x21-\x7E]+$; CreateRule errors include ValidationException (client, httpError 400) with members message (required), reason (ValidationExceptionReason), fieldList (max 100).

## Steps to Reproduce
1. nsm = client("network-security-manager"); name = <unique>; token = <unique>.
2. body(action) = {ruleName: name, firewallType: "WAF", ruleType: "CONFIGURATION", configuration: {"DefaultAction": {action: {}}}, isPublished: true, clientToken: token}.
3. nsm.create_rule(**body("Allow")) -> 201, configuration {DefaultAction:{Allow:{}}}, version "1".
4. nsm.create_rule(**body("Block")) with the SAME clientToken.
   Expected: ClientError, HTTP 400, Code "ValidationException", Message "The clientToken was already used for a different request. Use a new clientToken for a new request, or resend the original request unchanged."
   Observed: HTTP 201 replaying the step-3 rule (configuration {DefaultAction:{Allow:{}}}, version "1").
5. nsm.create_rule(**body("Block")) with a FRESH clientToken -> accepted as a distinct rule (this neighbour behaves correctly today).
6. list_rules filtered on ruleName == name must settle on exactly the two accepted rules.
