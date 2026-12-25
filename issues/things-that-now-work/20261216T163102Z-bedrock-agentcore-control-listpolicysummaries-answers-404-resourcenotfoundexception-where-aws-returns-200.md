Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-agentcore-control-policy-summaries-metadata-listing
Issue-Step: task#12
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-agentcore-control-policy-summaries-metadata-listing
Issue-Shape-Id: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Key: bedrock-agentcore-control|ListPolicySummaries|2xx->4xx|$.policies
Issue-Key: bedrock-agentcore-control|ListPolicySummaries|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Trace-Services: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Commit: 4d2bc50e99ea9ecdf2af8a3c0222c5391e53c830

# ListPolicySummaries answers 404 ResourceNotFoundException where AWS returns 200 with an empty policies page

> _Note: this issue was identified against the code base at commit `4d2bc50e99ea9ecdf2af8a3c0222c5391e53c830`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListPolicySummaries

## Description
1 cause, on the bedrock-agentcore-control policy-summaries read path: a ListPolicySummaries call against an existing policy engine that currently matches NO policies is refused as a missing resource instead of being answered with an empty page.

NOTE ON RELATED OPEN ISSUES: the replay report marks this cluster as unowned (owned_by empty), so it is filed here. Open bedrock-agentcore-control issues touch neighbouring policy read/list paths but none carries this replay key and none describes a status divergence on ListPolicySummaries: 20261210T003726Z-bedrock-agentcore-control-list-path-projections-diverge-listpolicyengines-drops-the-provider.md (ListPolicyEngines/ListMemories/ListPolicies body-shape projections, all status-matching), 20261209T203305Z-bedrock-agentcore-control-listpolicyengines-omits-the-modeled-policyinformationproviderconfiguration-map-from-every.md, and 20261209T223549Z-bedrock-agentcore-control-startpolicygeneration-stub.md. A fixer should not assume any of those closes this.

Cause 1 of 1: an empty-result ListPolicySummaries is answered 404 ResourceNotFoundException instead of 200 with policies: [].
AWS: Smithy (com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl): ListPolicySummaries is @readonly, @paginated (inputToken/outputToken nextToken, items policies, pageSize maxResults) and bound to GET /policy-engines/{policyEngineId}/policy-summaries with http code 200. Its output member `policies` targets PolicySummaryList and is @required with @length(min: 0, max: 100) — min 0, i.e. an EMPTY list is a modeled, valid, successful response, and `nextToken` is optional. The operation's only resource-identity error is ResourceNotFoundException (httpError 404), whose subject is the path-bound `policyEngineId` (@required, @httpLabel, pattern ^[A-Za-z][A-Za-z0-9_]*-[a-z0-9_]{10}$) — a 404 is AWS's answer when the named POLICY ENGINE does not exist, not when the engine exists and the summary projection is empty, and the optional `targetResourceScope` query filter narrowing to zero matches is likewise a 200 with an empty page. The recorded response for this step is HTTP 200 with body {"policies": []}. Recorded behavior only for the exact wording of the 404 message the emulator substitutes.
Emulator: answers HTTP 404 for the same request, with no `policies` member at all — replay reports `status: expected 200, got 404` and `$.policies: missing (expected [], got None)`. The engine itself was created earlier in the same fixture and was addressable on the preceding steps, so the refusal is produced by the empty summary projection rather than by a genuinely absent engine.
Why: a client paginating policy summaries, or probing whether an engine currently has any policy attached to a given target scope, gets a hard resource-not-found failure instead of the modeled empty page. Because 404/ResourceNotFoundException is the signal the SDKs and callers use to mean "this policy engine does not exist", an enumerator cannot distinguish "engine gone" from "engine present, zero policies": retry/caching logic evicts or re-creates an engine that is alive, and any loop that walks summaries until nextToken is absent aborts with an exception on the normal terminal case of an engine whose policies have all been removed (or whose targetResourceScope filter matches nothing). The @required `policies` member is also absent from the error body, so nothing is recoverable from the response.
Fix: the ListPolicySummaries handler and the state lookup behind it — resolve the path-bound policyEngineId ONCE and raise ResourceNotFoundException only when that engine is absent from state; an engine that resolves must always produce a 200 whose `policies` member is serialized (as [] when the filtered projection is empty) and whose nextToken is omitted on the last page. The empty-collection case must not be folded into the not-found branch.
Traces: bedrock-agentcore-control-policy-summaries-metadata-listing#task#12.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator booted from this checkout (trace_set_id=simparity-wire-aws-v1, emulator_up=true, bootstrap_signal=false, 100 fixtures replayed, 729 steps, score 93.1%).

Cluster: service=bedrock-agentcore-control | operation=ListPolicySummaries | verdict=mismatch | divergence_key=service=bedrock-agentcore-control|ListPolicySummaries|status=200->404|keys=$.policies,status
Fixture: bedrock-agentcore-control-policy-summaries-metadata-listing, step task#12 (affected_count=1, no other members).
Expected status 200; actual status 404.
Detail, verbatim:
  status: expected 200, got 404
  $.policies: missing (expected [], got None)

Requirement vs. recording: the status (200), the presence of the @required `policies` member, and its value as an empty JSON array are the requirement. The policy-engine id in the request URI and any generated resource names in the fixture are per-run values and are not part of the requirement. The emulator's 404 carries ResourceNotFoundException semantics (the operation's only 404-mapped error, httpError 404 per the Smithy model); that error is correct ONLY for an absent policyEngineId, and here the engine was created earlier in the same fixture and answered the preceding steps.

owned_by for this cluster is empty and stub_path is empty, so it is neither blocked by an unimplemented operation nor carried by an existing open issue's replay key.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus simparity-wire-aws-v1.
2. Replay fixture bedrock-agentcore-control-policy-summaries-metadata-listing end to end — it stands up a policy engine, exercises the policy/metadata listing surface, and then re-lists the policy summaries once the engine matches no policies.
3. Inspect step task#12 (ListPolicySummaries, GET /policy-engines/{policyEngineId}/policy-summaries): the emulator answers HTTP 404 with a ResourceNotFoundException body and no `policies` member.
4. Compare against the recorded AWS response for the same step: HTTP 200 with body {"policies": []} (the @required PolicySummaryList permits length 0) and no nextToken.
5. Equivalently, minimised: CreateGateway/CreatePolicyEngine to obtain a live policyEngineId, confirm it resolves on GetPolicyEngine, then call ListPolicySummaries on it with no policies attached (or with a targetResourceScope that matches none) — AWS returns 200 + [], the emulator returns 404.
