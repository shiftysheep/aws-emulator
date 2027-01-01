Issue-Source: trace-sweep-divergence
Issue-Trace: bacc-payment-connector-create-length-bounds
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bacc-payment-connector-create-length-bounds bacc-payment-connector-create-pattern-bounds bedrock-agentcore-control-catalog-list-evaluators bedrock-agentcore-control-get-policy-id-length-edges
Issue-Shape-Id: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Key: bedrock-agentcore-control|CreatePaymentConnector|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|CreatePaymentConnector|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: bedrock-agentcore-control|CreatePaymentConnector|4xx->4xx|status
Issue-Key: bedrock-agentcore-control|ListEvaluators|2xx->2xx|$.evaluators[*]
Issue-Key: bedrock-agentcore-control|GetPolicy|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Trace-Services: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Commit: 76ff8406b0469f2304631dabb9d126a811c54a13

# bedrock-agentcore-control: payment-connector refusal, builtin evaluator catalog and GetPolicy not-found text diverge from AWS

> _Note: this issue was identified against the code base at commit `76ff8406b0469f2304631dabb9d126a811c54a13`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePaymentConnector

## Description
Three independent bedrock-agentcore-control causes, all of them a response the emulator composes from its own state/ordering instead of the one AWS serves. THREE causes must be closed before this issue is submitted.

Cause 1 of 3 — CreatePaymentConnector decides the path resource's existence before it validates credentialProviderArn, so a request AWS refuses 400 ValidationException is refused 404 ResourceNotFoundException (fixture bacc-payment-connector-create-length-bounds, step task#2).
AWS: POST /payments/managers/{paymentManagerId}/connectors carrying a credentialProviderConfigurations entry whose credentialProviderArn is at a length or pattern bound and references no existing payment credential provider is refused 400 ValidationException with the message 'credentialProviderArn does not reference an existing payment credential provider' — the whole sentence is fixed text with no variable part — EVEN WHEN the paymentManagerId in the path names no existing payment manager. Smithy: CreatePaymentConnector input paymentManagerId @httpLabel @required (length 12..211, pattern ^([0-9a-z][-]?){1,100}-[0-9a-z]{10}$), credentialProviderConfigurations (length 0..1) whose PaymentCredentialProviderConfiguration.credentialProviderArn is @required with length 69..2048 and an arn pattern; modelled errors include ValidationException (400) and ResourceNotFoundException (404). Hypothesis: AWS validates the request body's credential-provider reference ahead of resolving the path's payment manager; the precedence itself is recorded behavior only — the recording shows the 400 for a request whose manager is absent.
Emulator: answers 404 with x-amzn-errortype ResourceNotFoundException and the emulator-authored message 'Payment manager not found: managerId=<paymentManagerId>' (here managerId=absentmgr-p4w8z2c6n0), never reaching the credentialProviderArn check. Four steps across two fixtures diverge identically.
Why: a client exercising the connector-creation input contract gets the wrong error class — 404 ResourceNotFoundException instead of 400 ValidationException — so retry/validation logic keyed on ValidationException (and on the credentialProviderArn sentence) never fires, and SDK error-type dispatch routes the failure to the not-found branch.
Fix: CreatePaymentConnector's handler/validation ordering — run the credentialProviderConfigurations[].credentialProviderArn reference validation before the paymentManagerId state lookup, and word the ValidationException exactly as AWS does.
Traces: bacc-payment-connector-create-length-bounds#task#2, #task#4; bacc-payment-connector-create-pattern-bounds#task#2, #task#4.

Cause 2 of 3 — ListEvaluators serves a short, re-ordered, re-worded builtin evaluator catalog (fixture bedrock-agentcore-control-catalog-list-evaluators, step task#1).
AWS: ListEvaluators (GET-equivalent POST /evaluators, 200) returns the service-published builtin evaluator catalog — the recording carries 32 EvaluatorSummary entries (indices 0..31), each with evaluatorArn 'arn:aws:bedrock-agentcore:::evaluator/<evaluatorId>', evaluatorId/evaluatorName 'Builtin.<Name>', evaluatorType 'Builtin', provider 'AWS', a level, status 'ACTIVE', lockedForModification true and the catalog's fixed createdAt/updatedAt, in a stable published order (e.g. Builtin.Coherence at index 5 described 'Response Quality Metric. Evaluates whether the response is logically structured and coherent', Builtin.InstructionFollowing at index 6 described 'Response Quality Metric. Measures how well the agent follows the provided system instructions'). Smithy: ListEvaluators output evaluators @required EvaluatorSummaryList, EvaluatorSummary members evaluatorArn/evaluatorId/evaluatorName/evaluatorType/status/createdAt/updatedAt @required plus description, provider, level, lockedForModification. The catalog's membership, order and description text are recorded behavior only (the model does not enumerate the builtins).
Emulator: serves a catalog that matches only through index 4 and then diverges — every index from 5 to 31 mismatches: the list is shorter than AWS's, the surviving entries are shifted (Builtin.Relevance occupies index 5 where AWS has Builtin.Coherence, Builtin.Coherence occupies index 6 where AWS has Builtin.InstructionFollowing), and their descriptions are emulator-authored rather than AWS's (Builtin.Coherence reads "Response Quality Metric. Evaluates whether the agent's response is internally consistent and follows a logical order" instead of AWS's 'Response Quality Metric. Evaluates whether the response is logically structured and coherent').
Why: a client that discovers evaluators through this call cannot see most of the builtins AWS publishes, so any evaluation configuration that references one of the absent evaluatorIds appears unavailable; code that indexes or displays the catalog also gets the wrong entry at a given position and the wrong description text.
Fix: the ListEvaluators handler's builtin-catalog seed/state — restore the full published builtin set, its order, and each entry's description text.
Traces: bedrock-agentcore-control-catalog-list-evaluators#task#1.

Cause 3 of 3 — GetPolicy's 404 names the policy when AWS names the policy engine (fixture bedrock-agentcore-control-get-policy-id-length-edges, step task#1).
AWS: GET /policy-engines/{policyEngineId}/policies/{policyId} against identifiers at the length edge where neither resource exists is refused 404 ResourceNotFoundException with the message 'Policy engine with ID <policyEngineId> not found' — fixed text 'Policy engine with ID ' and ' not found' around the policyEngineId taken verbatim from the request path — because the engine is resolved first. Smithy: GetPolicy input policyEngineId and policyId are both @httpLabel @required ResourceId (length 12..59, pattern ^[A-Za-z][A-Za-z0-9_]*-[a-z0-9_]{10}$); modelled errors include ResourceNotFoundException (404) whose message member is a NonBlankString. The sentence template is recorded behavior only.
Emulator: returns the right status (404) and error code but the wrong sentence — 'Policy with ID <policyId> not found', naming the policy id from the path instead of the policy engine id, i.e. it resolves (and reports on) the policy before the engine that contains it.
Why: a client that distinguishes 'the engine does not exist' from 'the engine exists but the policy does not' — to decide whether to create the engine or just the policy — is told the wrong resource is missing, and message-matching tests/log triage key on the wrong identifier.
Fix: the GetPolicy handler's lookup ordering and its ResourceNotFoundException message construction — resolve policyEngineId first and emit AWS's engine-not-found sentence.
Traces: bedrock-agentcore-control-get-policy-id-length-edges#task#1.

No open issue covers these three: the nearest neighbours are 20261217T033722Z-bedrock-agentcore-request-validation-preempts-authorization-payments-and-cross-account.md (validation vs authorization precedence, not resource-resolution precedence), 20261220T152615Z-bedrock-agentcore-control-policy-generation-reads-settle-generate-failed-with-an.md and 20261217T010516Z-bedrock-agentcore-control-iam-bedrock-agentcore-control-plane-accepts-create-calls-aws.md — none carries these replay keys.

## Evidence
Replay of simparity-wire-aws-v1 (175 fixtures, 1019 steps, 985 passed, score 96.7%).

Cause 1 — CreatePaymentConnector, fixture bacc-payment-connector-create-length-bounds step task#2 (cluster of 4; also #task#4 and bacc-payment-connector-create-pattern-bounds#task#2/#task#4):
  status: expected 400, got 404
  $.message: expected 'credentialProviderArn does not reference an existing payment credential provider', got 'Payment manager not found: managerId=absentmgr-p4w8z2c6n0'
  $headers.x-amzn-errortype: expected a shaped error type, got 'ResourceNotFoundException'

Cause 2 — ListEvaluators, fixture bedrock-agentcore-control-catalog-list-evaluators step task#1, status 200 both sides:
  $.evaluators[5]: expected {evaluatorId 'Builtin.Coherence', description 'Response Quality Metric. Evaluates whether the response is logically structured and coherent', evaluatorType 'Builtin', provider 'AWS', level 'TRACE', status 'ACTIVE', lockedForModification true}, got {evaluatorId 'Builtin.Relevance', description "Response Quality Metric. Evaluates whether the agent's response stays on the subject of the conversation"}
  $.evaluators[6]: expected 'Builtin.InstructionFollowing' ('...Measures how well the agent follows the provided system instructions'), got 'Builtin.Coherence' with the emulator's own description "...is internally consistent and follows a logical order"
  diverging keys: $.evaluators[5] through $.evaluators[31] — 27 of 32 entries

Cause 3 — GetPolicy, fixture bedrock-agentcore-control-get-policy-id-length-edges step task#1, status 404 both sides:
  $.message: expected 'Policy engine with ID Readenginekkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkk-r4t8w2m6q0 not found', got 'Policy with ID Readpolicykkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkk-r4t8w2m6q0 not found'
(The identifiers above are this recording's values filling the templates; the requirement is the sentence template and which path identifier fills it.)

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 wire corpus.
2. Cause 1: replay fixture bacc-payment-connector-create-length-bounds, step task#2 — POST /payments/managers/<absent-manager-id>/connectors with a credentialProviderConfigurations entry whose credentialProviderArn is at a length bound and references no existing payment credential provider. Expect 400 ValidationException with message 'credentialProviderArn does not reference an existing payment credential provider'; observe 404 ResourceNotFoundException 'Payment manager not found: managerId=<id>'. Same for task#4 and for fixture bacc-payment-connector-create-pattern-bounds task#2/task#4.
3. Cause 2: replay fixture bedrock-agentcore-control-catalog-list-evaluators, step task#1 — call ListEvaluators and compare the evaluators list element-by-element against the recorded 32-entry builtin catalog; entries from index 5 onward diverge in identity, order and description.
4. Cause 3: replay fixture bedrock-agentcore-control-get-policy-id-length-edges, step task#1 — GET /policy-engines/<absent-engine-id>/policies/<absent-policy-id> with both identifiers at the 59-character length edge. Expect 404 'Policy engine with ID <policyEngineId> not found'; observe 404 'Policy with ID <policyId> not found'.
