Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-agentcore-control-not-found-error-paths
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-agentcore-control-not-found-error-paths bedrock-agentcore-control-delete-policy-id-length-edges bedrock-agentcore-control-payment-error-paths
Issue-Shape-Id: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Key: bedrock-agentcore-control|GetPolicy|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|DeletePolicy|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|CreatePaymentConnector|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: bedrock-agentcore-control|CreatePaymentConnector|4xx->4xx|status
Issue-Related: 20270101T080610Z-bedrock-agentcore-control-aggregate-validationexception-clauses-ordered-length.md
Issue-Finder-Service: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Trace-Services: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Commit: fab85612ca9c90684859394b59d3ec37d18f426e

# bedrock-agentcore-control not-found refusals name the wrong resource or are preempted by input validation

> _Note: this issue was identified against the code base at commit `fab85612ca9c90684859394b59d3ec37d18f426e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPolicy

## Description
THREE net-new wire divergences on the emulator's not-found paths. Causes 1 and 2 share one fault: a policy read/delete against a policy that does not exist reports the POLICY ENGINE as missing, naming the engine identifier, where AWS reports the POLICY as missing, naming the policy identifier. Cause 3 is the same family of fault one level up: a CreatePaymentConnector against a payment manager that does not exist is refused by a credential-provider input check before the manager is resolved at all, so the call answers 400 ValidationException instead of AWS's 404 not-found. All 3 causes must be fixed before this issue is closed.

Cause 1 of 3: GetPolicy for a missing policy reports the policy engine instead of the policy.
AWS: Smithy GetPolicy (GET /policy-engines/{policyEngineId}/policies/{policyId}, 200), both policyEngineId and policyId are required @httpLabel members targeting ResourceId (@length min 12 max 59, @pattern ^[A-Za-z][A-Za-z0-9_]*-[a-z0-9_]{10}$); modeled error ResourceNotFoundException, errorKind client, httpError 404. The recording shows AWS answering 404 with the message "Policy with ID <policyId> not found". Fixed text: "Policy with ID " and " not found"; the only variable part is the policyId value taken from the request URI. AWS does NOT report the enclosing policy engine on this path.
Emulator: answers 404 (status class correct) but with "Policy engine with ID <policyEngineId> not found" - the wrong resource noun AND the wrong identifier (the engine's, not the policy's).
Why: a client that parses or surfaces the refusal is told the policy ENGINE does not exist, so error-handling branches that would create/repair the missing policy instead go and re-create the engine; the echoed identifier is also not the one the caller asked about, so correlation by id fails.
Fix: GetPolicy's handler and the policy lookup it performs against the policy-engine state - the not-found must be raised for the policy being read, with the policy's own id, rather than short-circuiting on the engine lookup.
Traces: bedrock-agentcore-control-not-found-error-paths#task#4.

Cause 2 of 3: DeletePolicy for a missing policy reports the policy engine instead of the policy.
AWS: Smithy DeletePolicy (DELETE /policy-engines/{policyEngineId}/policies/{policyId}, 202), same two required @httpLabel ResourceId members; modeled error ResourceNotFoundException, httpError 404. Recording: 404 with "Policy with ID <policyId> not found", same fixed text and the policyId from the request.
Emulator: 404 with "Policy engine with ID <policyEngineId> not found".
Why: same as cause 1, on the delete path - an idempotent-delete or teardown path that matches on the resource noun/id in the message mis-identifies what is absent.
Fix: DeletePolicy's handler and the same policy lookup in the policy-engine state.
Traces: bedrock-agentcore-control-delete-policy-id-length-edges#task#1.

Cause 3 of 3: CreatePaymentConnector against a non-existent payment manager answers 400 ValidationException instead of 404 not-found.
AWS: Smithy CreatePaymentConnector (POST /payments/managers/{paymentManagerId}/connectors, 202), paymentManagerId is a required @httpLabel member targeting PaymentManagerId (@length min 12 max 211, @pattern ^([0-9a-z][-]?){1,100}-[0-9a-z]{10}$); modeled errors include ResourceNotFoundException (client, httpError 404) and ValidationException (client, httpError 400). For a well-formed paymentManagerId that names no existing manager, the recording shows AWS resolving the path resource FIRST and answering 404 with "Payment manager not found: managerId=<paymentManagerId>". Fixed text: "Payment manager not found: managerId="; the variable part is the paymentManagerId from the request URI.
Emulator: answers 400 with x-amzn-errortype ValidationException and the message "credentialProviderArn does not reference an existing payment credential provider" - a body-member check is evaluated before the path resource is resolved, so the caller never learns that the manager itself is absent.
Why: the status CLASS is wrong (400 vs 404) as well as the error code and message, so a client distinguishing "bad request, do not retry" from "resource absent, create it first" takes the wrong branch; SDK waiters and retry policies keyed on ResourceNotFoundException never fire, and the reported member (credentialProviderArn) is not the member at fault.
Fix: CreatePaymentConnector's handler ordering - resolve the {paymentManagerId} path resource against the payment-manager state and raise ResourceNotFoundException before running credential-provider body validation.
Traces: bedrock-agentcore-control-payment-error-paths#task#4.

## Evidence
Cause 1 - fixture bedrock-agentcore-control-not-found-error-paths, step task#4, GetPolicy, expected 404 / actual 404, verdict mismatch, diverging key $.message. Replay detail: "$.message: value_mismatch (expected 'Policy with ID Probenofakepolicy-abcdefghij not found', got 'Policy engine with ID Probenofakeengine-abcdefghij not found')". The two identifiers are the fixture's probe values for policyId and policyEngineId; the requirement is the noun "Policy" and the policyId the caller sent, not these literals.

Cause 2 - fixture bedrock-agentcore-control-delete-policy-id-length-edges, step task#1, DeletePolicy, expected 404 / actual 404, diverging key $.message. Replay detail: "$.message: value_mismatch (expected 'Policy with ID Droppolicykkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkk-r4t8w2m6q0 not found', got 'Policy engine with ID Dropenginekkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkk-r4t8w2m6q0 not found')" - same substitution of the engine noun and engine id for the policy noun and policy id.

Cause 3 - fixture bedrock-agentcore-control-payment-error-paths, step task#4, CreatePaymentConnector, expected 404 / actual 400, diverging keys status, $.message and $headers.x-amzn-errortype. Replay detail: "status: expected 404, got 400; $.message: value_mismatch (expected 'Payment manager not found: managerId=missingmgr-aaaaaaaaaa', got 'credentialProviderArn does not reference an existing payment credential provider'); $headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ValidationException')". The recorded manager id is the fixture's probe value filling the "managerId=" slot.

## Steps to Reproduce
1. Replay the wire corpus against the emulator (replay_wire_corpus).
2. Cause 1: fixture bedrock-agentcore-control-not-found-error-paths, step task#4 - GET /policy-engines/{policyEngineId}/policies/{policyId} for a policy that does not exist and compare $.message: AWS answers 404 "Policy with ID <policyId> not found"; the emulator answers 404 "Policy engine with ID <policyEngineId> not found".
3. Cause 2: fixture bedrock-agentcore-control-delete-policy-id-length-edges, step task#1 - DELETE that same URI and compare $.message the same way.
4. Cause 3: fixture bedrock-agentcore-control-payment-error-paths, step task#4 - POST /payments/managers/{paymentManagerId}/connectors with a well-formed paymentManagerId naming no existing manager; AWS answers 404 "Payment manager not found: managerId=<paymentManagerId>", the emulator answers 400 ValidationException about credentialProviderArn.
