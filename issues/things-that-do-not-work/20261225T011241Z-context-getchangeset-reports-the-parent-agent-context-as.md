Issue-Source: trace-sweep-divergence
Issue-Trace: context-change-set-missing-and-invalid-requests
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: context-change-set-missing-and-invalid-requests
Issue-Shape-Id: com.amazonaws.context#Context
Issue-Key: context|GetChangeSet|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.context#Context
Issue-Trace-Services: com.amazonaws.context#Context
Issue-Commit: d041d433ea5e480287216fd7b96ac76e813ea786

# context GetChangeSet reports the parent agent context as the missing resource instead of the change set the request addresses

> _Note: this issue was identified against the code base at commit `d041d433ea5e480287216fd7b96ac76e813ea786`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetChangeSet

## Description
One root cause in the com.amazonaws.context emulator's change-set read path. It is the only divergence cluster of the wire corpus simparity-wire-aws-v1 that is neither blocked by a scaffold stub nor owned by an open issue (the other ten clusters carry owned_by pointing at 20261224T101800Z-context-deleteconnection-answers-http-204-instead-of-the.md and 20261223T160722Z-context-curation-policy-lifecycle-7-causes-createcurationpolicy-answers.md). No open context issue covers GetChangeSet: the curation-policy bundle covers CreateCurationPolicy/GetCurationPolicy, 20261223T124917Z-context-2-net-new-causes-createconnection-s-clienttoken.md covers CreateConnection and ConnectionMapping, 20261223T124917Z-context-createchangeset-stub.md and 20261223T124917Z-context-listchangesets-stub.md cover the unwritten WRITE/LIST operations of this resource, not GetChangeSet, which is implemented.

Service wire identity used throughout (Smithy: com.amazonaws.context#Context, protocols: [rpcv2Cbor], sigv4Name context). Under Smithy RPC v2 CBOR every @http trait on an operation is INERT (the model query reports httpBindingsInert: true for GetChangeSet's GET /api/v1/agent-contexts/{agentContextId}/change-sets/{changeSetId}), so both agentContextId and changeSetId arrive as members of the CBOR request document and the refusal is a CBOR error document with __type and message.

Cause 1 of 1: a GetChangeSet whose change set does not exist is refused as 'Agent context not found: <agent-context ARN>' instead of AWS's 'ChangeSet not found: <changeSetId>'.
AWS: Smithy: GetChangeSet takes changeSetId -> ChangeSetId (required, @length 1..64, @pattern ^[a-z0-9]+(-[a-z0-9]+)*$, doc "The change set to fetch, by its opaque instance ID") and agentContextId -> AgentContextIdentifier (required, @length 1..180, @pattern ^(arn:(aws|aws-cn|aws-us-gov):context:[a-z0-9\-]{1,32}:\d{12}:agent-context/)?[a-z0-9]+(-[a-z0-9]+)*$, doc "The agent context that owns the change set, by its ID or ARN"); error ResourceNotFoundException, errorKind client, httpError 404, documented as "The specified resource was not found. Check that the ID is correct and that the resource exists in your account and Region." The resource GetChangeSet addresses is the CHANGE SET, and the recorded response shows AWS refusing such a request with HTTP 404 ResourceNotFoundException whose message is 'ChangeSet not found: <changeSetId>' — fixed text 'ChangeSet not found: ' followed by one variable part, the changeSetId exactly as the request sent it (the recorded instance cs-f018fa02b6cc766d91178587405ed79a is a per-run value filling that template). Recorded behavior only for the precedence: the model does not state which of the two identifiers a 404 names, and the recording shows the change set named even where the request's agentContextId resolves to nothing in the account, so AWS does not let the parent lookup pre-empt the refusal about the addressed resource.
Emulator: answers the same HTTP 404 and the same ResourceNotFoundException shape, but with the message 'Agent context not found: arn:aws:context:<region>:<account>:agent-context/<agentContextId>' — fixed text 'Agent context not found: ', with the variable part rebuilt as the fully qualified agent-context ARN from the request's identifier (recorded instance 'Agent context not found: arn:aws:context:us-west-2:000000000000:agent-context/ac-5282ff3047d9f7ca3a534dff65ec4d88'). The handler resolves the change set first and, on a miss, checks the parent agent context and returns crate::state::agent_context_not_found(&region, &input.agent_context_id) whenever that parent lookup also misses, only reaching crate::state::change_set_not_found(&input.change_set_id) when the parent does resolve. So the refusal names a different resource (the parent, not the change set), a different noun ('Agent context' vs 'ChangeSet'), and a different identifier form (a derived ARN vs the request's own id).
Why: a client that branches on the 404's message or resource noun to decide what to re-create or re-poll is told the agent context is gone when the agent context is not what it asked about; a retry loop that re-creates the agent context, or an error path that reports the wrong resource to its caller, is driven off a refusal AWS never emits. Because the status and the exception shape match, nothing but the message exposes the difference, so the mis-attribution is silent.
Fix: the GetChangeSet handler's refusal path in services/service-com-amazonaws-context-context/src/ops/get_change_set.rs — on a change-set miss it must refuse with the change-set 404 naming the requested changeSetId, rather than letting the parent agent-context existence check (settled_agent_context / crate::state::agent_context_not_found) substitute a different resource's refusal. The agent-context message formatter itself is correct for operations that genuinely address an agent context and is not the thing to change.
Traces: context-change-set-missing-and-invalid-requests#task#2.

## Evidence
Replay of wire corpus simparity-wire-aws-v1 against the emulator built from this checkout (branch issues/finder-wi-df8f055275e14b589757d14aef7b6d06-1798159935317): emulator_up true, 9 fixtures replayed, 68 steps — 18 passed, 49 mismatched, 1 blocked, score 26.5%, 11 divergence clusters.

Cluster (the only one with empty stub_path AND empty owned_by) — fixture context-change-set-missing-and-invalid-requests, step task#2, service context, operation GetChangeSet, verdict mismatch, divergence_key 'service=context|GetChangeSet|status=404->404|keys=$.message', affected_count 1:
  status: expected 404, got 404 (the status and the ResourceNotFoundException shape agree; only the message diverges)
  $.message: value_mismatch (expected 'ChangeSet not found: cs-f018fa02b6cc766d91178587405ed79a', got 'Agent context not found: arn:aws:context:us-west-2:000000000000:agent-context/ac-5282ff3047d9f7ca3a534dff65ec4d88')

Message anatomy — expected: fixed text 'ChangeSet not found: ' + the changeSetId the request carried. Actual: fixed text 'Agent context not found: ' + an ARN the emulator derives from the request's agentContextId (partition/region/account are this emulator's, so that whole tail is a per-environment value, not a requirement).

Code (services/service-com-amazonaws-context-context/src/ops/get_change_set.rs:195-211):
  let Some(change_set) = store.settled_change_set(&input.agent_context_id, &input.change_set_id, now) else {
      if store.settled_agent_context(&input.agent_context_id, now).is_none() {
          return Err(GetChangeSetErrorModeled::ResourceNotFoundException(
              crate::state::agent_context_not_found(&region, &input.agent_context_id)).into());
      }
      return Err(GetChangeSetErrorModeled::ResourceNotFoundException(
          crate::state::change_set_not_found(&input.change_set_id)).into());
  };
The in-file comment states the assumption the recording contradicts: "a request naming an agent context this account does not hold addresses no change set either".
Message formatters: services/service-com-amazonaws-context-context/src/state.rs:1140-1167 — agent_context_not_found(region, identifier) builds arn = agent_context_arn(region, agent_context_id_of(identifier)) and formats "{noun} not found: {named}" through not_found_naming, so the sentence reports the ARN form rather than the change set.

Model evidence (services/service-com-amazonaws-context-context/smithy-model/com-amazonaws-context-context.json): service com.amazonaws.context#Context, protocols [rpcv2Cbor], sigv4Name context; GetChangeSet input {agentContextId: AgentContextIdentifier required len 1..180 pattern ^(arn:(aws|aws-cn|aws-us-gov):context:[a-z0-9\-]{1,32}:\d{12}:agent-context/)?[a-z0-9]+(-[a-z0-9]+)*$, changeSetId: ChangeSetId required len 1..64 pattern ^[a-z0-9]+(-[a-z0-9]+)*$}; errors ResourceNotFoundException (client, httpError 404), AccessDeniedException 403, ValidationException 400, ThrottlingException 429, InternalServerException 500; http {GET /api/v1/agent-contexts/{agentContextId}/change-sets/{changeSetId}, code 200 defaulted} with httpBindingsInert true, reason "RPC protocol (awsJson/awsQuery/ec2Query/rpcv2Cbor): @http/httpLabel/httpQuery/httpHeader are ignored on the wire"; ResourceNotFoundException doc "The specified resource was not found. Check that the ID is correct and that the resource exists in your account and Region."

## Steps to Reproduce
1. git clone the repo and boot the emulator built from this checkout; confirm /__admin/health answers 200 and the data listener accepts.
2. Replay wire corpus simparity-wire-aws-v1 (replay_wire_corpus) and look at fixture context-change-set-missing-and-invalid-requests, step task#2 (service context, operation GetChangeSet).
3. Directly: send GetChangeSet over rpcv2Cbor with a well-formed changeSetId that names no existing change set (e.g. 'cs-' + 32 hex digits, matching ^[a-z0-9]+(-[a-z0-9]+)*$ and within @length 1..64) and an agentContextId in either accepted form (bare id or full arn:aws:context:<region>:<account>:agent-context/<id>) that this account does not hold.
4. Observe the response: HTTP 404 with __type com.amazonaws.context#ResourceNotFoundException and message 'Agent context not found: arn:aws:context:<region>:<account>:agent-context/<id>'.
5. Expected (recorded AWS behavior): HTTP 404 ResourceNotFoundException whose message is 'ChangeSet not found: <changeSetId>' — the noun is the change set the request addressed and the identifier is the changeSetId the request sent, not a derived agent-context ARN.
6. Also check the already-correct branch for regression: with an agent context that DOES exist and a changeSetId that does not, the emulator already answers 'ChangeSet not found: <changeSetId>'; the fix must make that the answer in both cases.
