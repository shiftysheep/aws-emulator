Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: context.create-connection-client-token-reuse-with-other-name-refused context.update-agent-context-renames-and-redescribes
Issue-Shape-Id: com.amazonaws.context#Context
Issue-Key: context.create-connection-client-token-reuse-with-other-name-refused|run#27|AssertionError|assert (code, message) == ("ValidationException", (
Issue-Key: context.update-agent-context-renames-and-redescribes|run#27|AssertionError|assert mapped == [conn_arn], f"connection mappings read {mapped!r}, want [{conn_arn!r}]"
Issue-Finder-Service: com.amazonaws.context#Context
Issue-Trace-Services: com.amazonaws.context#Context
Issue-Commit: 488befaace611a348258a16146d242b89bd3b08d

# context: 2 net-new causes — CreateConnection's clientToken-reuse refusal is emulator-worded and echoes the token, and connectionMappings[].connectionId is served as the bare connection id instead of the resolved connection ARN

> _Note: this issue was identified against the code base at commit `488befaace611a348258a16146d242b89bd3b08d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAgentContext

## Description
Two independent root causes in the com.amazonaws.context emulator, both grounded in failing behavioral checks of this suite. Neither is covered by an open issue; the nearest-sounding filed work is 20261216T224916Z-context-validationexception-messages-interpolate-the-rejected-value-and.md (fixed), which covers the @length/@range/@pattern/required constraint-message formatter only — the idempotency-token-reuse message of Cause 1 is a different message class produced on the CreateConnection idempotency path, not by that formatter, and that fix did not leave any call wrongly refused (the refusal in Cause 1 is the refusal AWS gives; only its wording diverges).

Cause 1 of 2: CreateConnection refuses a clientToken reused with a different request with AWS's error code but not AWS's message, and interpolates the token into it.
AWS: Smithy: CreateConnection.clientToken -> ClientToken (@idempotencyToken, @length 1..64, @pattern ^[\x21-\x7E]+$); its member documentation states "A retry with an identical request returns the original connection. A different request returns ValidationException"; error ValidationException httpError 400. The message AWS returns for this class is fixed text with NO variable part: "Invalid value for `clientToken`: the clientToken was already used with a different request. Reuse a token only to retry an identical request; send a new token to create a different connection." — the token value, the connection name and the operation name are NOT part of it.
Emulator: 400 / ValidationException (code and status correct) with the message "The clientToken <token> was already used for a different CreateConnection request." — a re-worded sentence that additionally splices the caller's token value into the text (recorded instance: "The clientToken b4606103-5e13-418a-90f9-f4ad59f4a37f was already used for a different CreateConnection request."; that UUID is a per-run value filling the emulator's template, not a requirement).
Why: a client that matches, logs or surfaces AWS's documented refusal sentence for a mis-reused idempotency token sees a different sentence, and the echoed token leaks a caller-supplied value into the error text where AWS states the rule without echoing anything — the same echo-the-rejected-value habit already corrected for the constraint formatter.
Fix: the CreateConnection handler's idempotency/client-token comparison branch (services/service-com-amazonaws-context-context, create_connection op + its validation/error construction) — emit AWS's fixed sentence and stop interpolating the token.
Traces: context.create-connection-client-token-reuse-with-other-name-refused.

Cause 2 of 2: an agent context's connectionMappings report connectionId as the bare connection id, never resolved to the connection ARN.
AWS: Smithy: ConnectionMapping.connectionId -> ConnectionIdentifier, required, @length 1..180, @pattern ^(arn:(aws|aws-cn|aws-us-gov):context:[a-z0-9\-]{1,32}:\d{12}:connection/)?[a-z0-9]+(-[a-z0-9]+)*$, documented as "The connection, by its ID (which starts with conn-) or its full ARN. Required. AWS Context resolves an ID to an ARN in your account and the current Region." So an id accepted on input is normalised on write, and every read-back of the mapping (GetAgentContext, the CreateAgentContext/UpdateAgentContext echo, ListAgentContexts item detail) reports the full ARN arn:<partition>:context:<region>:<account>:connection/<connectionId>, with partition/region/account taken from the caller's endpoint and credentials and <connectionId> from the stored mapping.
Emulator: GetAgentContext returns connectionMappings[].connectionId as the bare id exactly as sent — recorded read ['conn-65c7b2cb147e4c6998fc3ebb7bfa4079'] where AWS reports ['arn:aws:context:<region>:<account>:connection/conn-65c7b2cb147e4c6998fc3ebb7bfa4079'] (that id, region and account are per-run values; the ARN FORM is the requirement). The store keeps the raw input instead of the resolved ARN, so the same unresolved value is served everywhere the mapping is read.
Why: a client that reads an agent context and feeds a mapping's connectionId to a cross-service or policy path that requires an ARN (or that compares the read value to the connection's own arn from CreateConnection/GetConnection) gets an id that does not match; round-tripping Get -> Update also silently changes nothing while AWS would have the resolved ARN in hand.
Fix: the connection-mapping resolution/normalisation used by the agent-context state writer (CreateAgentContext/UpdateAgentContext) and by the serializer for GetAgentContext/ListAgentContexts — resolve a bare id to the account/Region connection ARN at write time and serve the ARN on read.
Traces: context.update-agent-context-renames-and-redescribes (the check fails at the first GetAgentContext read-back, before its UpdateAgentContext echo and ListAgentContexts assertions are reached).

## Evidence
Replay of suite simparity-behavioral-aws-v1 against the emulator built from this checkout; service `context` scored 1/22 (5%), 21 failed. All but the two below are marked ALREADY FILED (blocked by unimplemented scaffold stubs: CreateChangeSet, StartTask, DeleteConnection, UpdateConnection, CreateCurationPolicyVersion, UpdateCurationPolicy, ExecuteSql, ListConnections, GetResourcePolicy, PutResourcePolicy, ListChangeSets) and were skipped.

Cause 1 — [mismatch] context.create-connection-client-token-reuse-with-other-name-refused:
  AssertionError: reusing the token with another name answered 'ValidationException': 'The clientToken b4606103-5e13-418a-90f9-f4ad59f4a37f was already used for a different CreateConnection request.'
  expected (code, message) == ('ValidationException', 'Invalid value for `clientToken`: the clientToken was already used with a different request. Reuse a token only to retry an identical request; send a new token to create a different connection.')
  Note the identical-retry assertions BEFORE this one passed, so token idempotency itself works; only the differing-request refusal message diverges.

Cause 2 — [mismatch] context.update-agent-context-renames-and-redescribes:
  AssertionError: connection mappings read ['conn-65c7b2cb147e4c6998fc3ebb7bfa4079'], want ['arn:aws:context:us-west-2:000000000000:connection/conn-65c7b2cb147e4c6998fc3ebb7bfa4079']
  raised at the GetAgentContext read-back after the agent context settled ACTIVE (status ACTIVE, id and ARN forms all correct).

Model evidence (services/service-com-amazonaws-context-context/smithy-model/com-amazonaws-context-context.json): CreateConnection.clientToken is @idempotencyToken with the quoted "A different request returns ValidationException" documentation and ValidationException is httpError 400; ConnectionMapping.connectionId is required ConnectionIdentifier whose documentation states "AWS Context resolves an ID to an ARN in your account and the current Region", and GetAgentContext/UpdateAgentContext both return connectionMappings as ConnectionMappingList.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay suite simparity-behavioral-aws-v1 (run_behavioral_suite).
3. Cause 1: run check context.create-connection-client-token-reuse-with-other-name-refused — opt Glue catalog discovery in, create an ingestion role and a Glue database, CreateConnection(name=A, clientToken=T, GLUE_DATA_CATALOG data source scoped to that database), repeat the identical call (returns the original connection, correct), then call CreateConnection with the SAME clientToken T and name=B. The call is refused 400 ValidationException with 'The clientToken T was already used for a different CreateConnection request.' instead of AWS's 'Invalid value for `clientToken`: the clientToken was already used with a different request. Reuse a token only to retry an identical request; send a new token to create a different connection.'
4. Cause 2: run check context.update-agent-context-renames-and-redescribes — create a Glue-catalog connection, then CreateAgentContext with connectionMappings=[{connectionId: <bare conn- id>, ontologyMappings: [...]}], wait for ACTIVE and call GetAgentContext. connectionMappings[0].connectionId reads back as the bare 'conn-...' id instead of 'arn:aws:context:<region>:<account>:connection/conn-...'.
