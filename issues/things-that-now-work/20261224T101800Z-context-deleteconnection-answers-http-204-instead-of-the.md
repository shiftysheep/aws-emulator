Issue-Source: trace-sweep-divergence
Issue-Trace: context-connection-request-envelopes
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: context-connection-request-envelopes
Issue-Shape-Id: com.amazonaws.context#Context
Issue-Key: context|DeleteConnection|2xx->2xx|status
Issue-Finder-Service: com.amazonaws.context#Context
Issue-Trace-Services: com.amazonaws.context#Context
Issue-Commit: 861709e36fcc07234f69a48cae2cfae2f4f0482a

# context DeleteConnection answers HTTP 204 instead of the rpcv2Cbor success status 200

> _Note: this issue was identified against the code base at commit `861709e36fcc07234f69a48cae2cfae2f4f0482a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteConnection

## Description
One net-new root cause in the com.amazonaws.context emulator, grounded in the wire replay of fixture context-connection-request-envelopes step task#4.

Nearest open work, and why neither covers this: 20261224T060338Z-context-deleteconnection-s-in-use-conflictexception-is-emulator.md is also on DeleteConnection, but its cause is the TEXT of the 409 ConflictException on the in-use path (bare id instead of ARN, emulator-worded sentence, agent-context ids spliced in) — a refusal branch that is correctly reached and whose status is already right. This cause is on the SUCCESS branch and is the HTTP status line itself, which that issue never asserts on. 20261223T124917Z-context-2-net-new-causes-createconnection-s-clienttoken.md is on CreateConnection idempotency and the connectionMappings[].connectionId serializer, and 20261223T160722Z-context-curation-policy-lifecycle-7-causes-createcurationpolicy-answers.md is on the curation-policy resource; neither touches the connection delete path. No fixed issue claims this call.

Cause 1 of 1: a successful DeleteConnection is answered with HTTP 204 No Content instead of the protocol's success status 200.

AWS: the Context service speaks a single RPC protocol — Smithy: service com.amazonaws.context#Context, protocols [rpcv2Cbor], version 2022-07-26, sigv4Name context. Under an RPC protocol the operation's HTTP bindings are inert: smithy_query reports DeleteConnection's http binding as {method DELETE, uri /api/v1/connections/{connectionId}, code 204} with httpBindingsInert: true, reason "RPC protocol (awsJson/awsQuery/ec2Query/rpcv2Cbor): @http/httpLabel/httpQuery/httpHeader are ignored on the wire; dispatch by X-Amz-Target (or query action), payload in the body". So the modeled 204 describes a REST binding the wire never uses, and an rpcv2Cbor success response is HTTP 200 carrying the CBOR-encoded output shape in the body — here DeleteConnectionResponse, which is modeled with no members and therefore serializes as an empty CBOR map, not as an absent body. The recorded response confirms this: status 200. DeleteConnection is @idempotent, and its documented success branches (deleting a connection that does not exist, and deleting one already DELETING) take the same success status.

Emulator: the same call answers HTTP 204. Replay detail for context-connection-request-envelopes#task#4: "status: expected 200, got 204". The status is the only divergence in the cluster — no body member mismatched — so the handler's result is right and only the status selection is wrong.

Why: a client that relies on AWS's behavior for this operation gets a response the protocol does not define. An rpcv2Cbor client decodes the output shape from the response body on a success status; a 204 is specified as having no body at all, so a strict client either errors on a missing/empty payload or, where it tolerates it, cannot distinguish this response from a protocol-level no-content reply. Generic HTTP middleware between client and service (proxies, retry and logging layers, anything that keys on 2xx subcodes) also classifies 204 differently from 200. Because the divergence is on the success path of an idempotent delete, it hits every caller of DeleteConnection, including the two documented no-op success branches, not just an error corner.

Hypothesis: the response path is taking the status from the operation's modeled @http code (204) rather than from the service's protocol, so any Context operation whose model carries a non-200 @http code will diverge the same way; only DeleteConnection is exercised by this corpus.

Fix: the context service crate's response serializer / success-status selection for the rpcv2Cbor protocol — the layer that turns the handler's Ok(DeleteConnectionOutput {}) into a response. The handler itself needs no change: it already returns the correct empty output on all three success branches. The status must come from the protocol (200 for rpcv2Cbor), not from the inert @http trait, and the body must be the CBOR serialization of the empty output shape. File and line citations under Traces.

Traces: context-connection-request-envelopes#task#4.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up true; /__admin/health answered 200 and the :45307 data listener accepts). 9 fixtures replayed, 68 steps: 18 passed, 49 mismatched, 1 blocked, score 26.5%. 10 divergence clusters; 9 of them are marked OWNED by 20261223T160722Z-context-curation-policy-lifecycle-7-causes-createcurationpolicy-answers.md and were skipped. This is the only net-new cluster.

[mismatch] fixture context-connection-request-envelopes, step task#4, service context, operation DeleteConnection
  divergence_key: service=context|DeleteConnection|status=200->204|keys=status
  expected_status: 200
  actual_status:   204
  detail: "status: expected 200, got 204"
  affected (1): context-connection-request-envelopes#task#4
  stub_path: "" (not blocked by an unimplemented operation), owned_by: [] (no open issue carries this replay key)

No response member diverged — `keys=status` is the whole cluster key — so the emulator's output document matches the recording and only the HTTP status line differs.

Model evidence (services/service-com-amazonaws-context-context/smithy-model/com-amazonaws-context-context.json):
  - service Context: protocols [rpcv2Cbor], protocol_config rpcv2Cbor {http: [http/1.1]}, authSchemes [sigv4], version 2022-07-26.
  - DeleteConnection: input DeleteConnectionRequest {connectionId (httpLabel, required, length 1-180, pattern ^(arn:(aws|aws-cn|aws-us-gov):context:[a-z0-9\-]{1,32}:\d{12}:connection/)?[a-z0-9]+(-[a-z0-9]+)*$), deletionMode (httpQuery)}, output DeleteConnectionResponse {} (no members), idempotent: true.
  - DeleteConnection http: {method: DELETE, uri: /api/v1/connections/{connectionId}, code: 204, inert: true}, httpBindingsInert: true with reason "RPC protocol (awsJson/awsQuery/ec2Query/rpcv2Cbor): @http/httpLabel/httpQuery/httpHeader are ignored on the wire". The 204 is therefore part of an unused REST binding; it is not this operation's wire status.

Source evidence (services/service-com-amazonaws-context-context/src/ops/delete_connection.rs): all three success branches return the same empty output and never choose a status — line 166 returns Ok(DeleteConnectionOutput {}) for a connection that no longer exists, line 175 after removing an already-DELETING record, and line 200 after begin_deletion marks the record. The 204 is applied outside this handler, by the response layer that reads the operation's modeled code.

## Steps to Reproduce
1. git_clone the repo and boot the emulator built from that checkout.
2. Replay the wire corpus simparity-wire-aws-v1 (replay_wire_corpus).
3. Fixture context-connection-request-envelopes, step task#4: after the fixture's earlier steps have created a connection and left no agent context mapping it, call context.DeleteConnection with connectionId set to that connection (bare id or full ARN both address it) over the service's rpcv2Cbor endpoint.
4. Observe the response status line: the emulator answers HTTP 204 No Content. AWS answers HTTP 200 with the CBOR-encoded (empty-map) DeleteConnectionResponse body, as the recording shows.
5. The same divergence is reachable on the operation's other success branches — repeat the call for an already-deleted connection id and for one left in DELETING — since none of them select the status.
