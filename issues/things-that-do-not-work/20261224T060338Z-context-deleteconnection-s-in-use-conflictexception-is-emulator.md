Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: context.connection-delete-refused-while-agent-context-maps-it
Issue-Shape-Id: com.amazonaws.context#Context
Issue-Key: context.connection-delete-refused-while-agent-context-maps-it|run#35|AssertionError|assert msg == (
Issue-Finder-Service: com.amazonaws.context#Context
Issue-Trace-Services: com.amazonaws.context#Context
Issue-Commit: 3034b427ba9a540229b833ad43a771bc2f56cc77

# context: DeleteConnection's in-use ConflictException is emulator-worded, names the bare connection id instead of its ARN, and splices the mapping agent-context ids into the message

> _Note: this issue was identified against the code base at commit `3034b427ba9a540229b833ad43a771bc2f56cc77`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteConnection

## Description
One net-new root cause in the com.amazonaws.context emulator, grounded in failing behavioral check context.connection-delete-refused-while-agent-context-maps-it. The nearest open work is 20261223T124917Z-context-2-net-new-causes-createconnection-s-clienttoken.md (CreateConnection clientToken-reuse wording + connectionMappings[].connectionId ARN resolution) — it does NOT cover this one: that issue's causes are on CreateConnection's idempotency path and on the agent-context mapping serializer, while this is the DeleteConnection handler's 409 message construction. No fixed issue claims this call; the refusal itself is correct, only its text diverges, so this is not a REOPENS.

Cause 1 of 1: DeleteConnection on a connection an ACTIVE agent context still maps is correctly refused with ConflictException/409, but the message is the emulator's own sentence, built from the operation's documentation prose, and identifies the connection by its bare id while listing the mapping agent contexts.
AWS: recorded behavior only for the message text (Smithy: DeleteConnection errors include ConflictException, errorKind client, httpError 409; ConflictException.message is a required String documented as "A message that describes the error"; the operation doc states "While any agent context still uses the connection, the request fails with ConflictException"). The recorded refusal's message is a template with ONE variable part — the connection's full ARN — and fixed text otherwise: "Connection <connection ARN> is linked by one or more graphs; unlink via UpdateAgentContext first, then retry DeleteConnection". The ARN is arn:<partition>:context:<region>:<account>:connection/<connectionId>, taken from the request's connection and the caller's endpoint/credentials. AWS names NO agent context in the message, and does not restate the documentation's "wait until AWS Context has removed the connection's data" sentence.
Emulator: 409 ConflictException (status and code correct) with the message "Connection <connectionId> is used by agent context(s) <agentContextIds>. Remove the connection from each agent context with UpdateAgentContext, and wait until AWS Context has removed the connection's data from the agent context, before you retry." — different fixed text, the connection named by its BARE id rather than its ARN, and the ids of the agent contexts that map it interpolated into the sentence. (Recorded instance: "Connection conn-38eb49b054a2481fb65bcced66e9a3b8 is used by agent context(s) ac-8a512bd22a774d73a0916d683a14e51b. ..." — those two ids are per-run values filling the emulator's template, not part of the requirement.)
Why: a client that matches, logs or surfaces AWS's refusal sentence for an in-use connection sees a different sentence; one that parses the connection out of the message to re-address it gets a bare id where AWS gives a full ARN; and the emulator discloses the identities of the mapping agent contexts in a text where AWS discloses only the connection (the agent-context identities belong in ConflictException.resourceId/resourceType, where the handler already puts them).
Fix: the DeleteConnection handler's conflict branch and its message builder in the context service crate — emit AWS's fixed sentence with the connection's resolved ARN as its only interpolation, and stop splicing the agent-context ids into the message text. File and line citations under Traces.
Traces: context.connection-delete-refused-while-agent-context-maps-it.

## Evidence
Replay of suite simparity-behavioral-aws-v1 against the emulator built from this checkout; service `context` scored 1/22 (5%), 21 failed. Every other failure is marked ALREADY FILED (blocked by the unimplemented scaffold stubs CreateChangeSet, StartTask, CreateCurationPolicyVersion, UpdateCurationPolicy, ExecuteSql, ListConnections, GetResourcePolicy, PutResourcePolicy, ListChangeSets, UpdateConnection) or OWNED by 20261223T124917Z-context-2-net-new-causes-createconnection-s-clienttoken.md, and was skipped.

[mismatch] context.connection-delete-refused-while-agent-context-maps-it, at check_context_connection_delete_refused_while_agent_context_maps_it.py line 199:
  AssertionError: conflict message "Connection conn-38eb49b054a2481fb65bcced66e9a3b8 is used by agent context(s) ac-8a512bd22a774d73a0916d683a14e51b. Remove the connection from each agent context with UpdateAgentContext, and wait until AWS Context has removed the connection's data from the agent context, before you retry."
  The check asserts:
    assert code == "ConflictException"            -> PASSED (status 409 / code correct)
    assert msg == f"Connection {conn_arn} is linked by one or more graphs; unlink via UpdateAgentContext first, then retry DeleteConnection"  -> FAILED
  Because the message assertion raises, the check's later assertions (the connection still reads ACTIVE after the refused delete, the agent context still reads ACTIVE, and the post-delete-of-the-agent-context DeleteConnection then succeeding with GetConnection answering ResourceNotFoundException "Connection not found: <id>") were never reached; this issue is grounded only in the message divergence.

Source evidence (services/service-com-amazonaws-context-context/src/ops/delete_connection.rs): lines 181-186 raise ConflictException via `still_in_use(&id, &users)`; the builder at lines 217-228 formats "Connection {connection_id} is used by agent context(s) {…}. Remove the connection from each agent context with UpdateAgentContext, and wait until AWS Context has removed the connection's data from the agent context, before you retry." from the bare `id` produced at line 161 by `crate::state::connection_id_of`, i.e. the doc prose quoted in the module header (lines 49-56) was turned into the wire message, and the ARN is never reconstructed.

Model evidence (services/service-com-amazonaws-context-context/smithy-model/com-amazonaws-context-context.json): DeleteConnection -> errors [ConflictException (409), AccessDeniedException, InternalServerException, ThrottlingException, ValidationException]; ConflictException.message required; ConflictException.resourceId documented as "The ID of the resource that caused the conflict. When several resources caused it, a comma-separated list of their IDs" and resourceType an enum including `agent-context` — the place the mapping agent contexts belong.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay suite simparity-behavioral-aws-v1 (run_behavioral_suite).
3. Run check context.connection-delete-refused-while-agent-context-maps-it: opt Glue catalog discovery in (glue.put_catalog_discovery Mode=OPTED_IN), create an ingestion IAM role and a Glue database, then context.CreateConnection(dataSource GLUE_DATA_CATALOG on the catalog ARN, scope selector naming that database, ingestionConfig.roleArn) and note the returned `arn` (arn:aws:context:<region>:<account>:connection/conn-...).
4. context.CreateAgentContext(connectionMappings=[{connectionId: <that conn- id>, ontologyMappings: [...], pathSegments: [...]}]) and poll GetAgentContext until status ACTIVE.
5. Call context.DeleteConnection(connectionId=<that conn- id>). It is refused 409 ConflictException (correct), but Error.Message reads "Connection <bare conn- id> is used by agent context(s) <agent context id>. Remove the connection from each agent context with UpdateAgentContext, and wait until AWS Context has removed the connection's data from the agent context, before you retry." instead of AWS's "Connection <connection ARN> is linked by one or more graphs; unlink via UpdateAgentContext first, then retry DeleteConnection".
