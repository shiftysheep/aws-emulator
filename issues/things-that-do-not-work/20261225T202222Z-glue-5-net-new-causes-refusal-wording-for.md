Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: glue.concurrent-glossary-delete-conflict-detected glue.delete-schema-versions-range-over-25-versions-rejected glue.deleted-connection-type-keeps-its-connections-and-refuses-new-ones glue.register-connection-type-rejects-a-response-configuration-on-the-validation-endpoint glue.resource-link-with-storage-descriptor-rejected
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue.concurrent-glossary-delete-conflict-detected|run#10|AssertionError|assert update_outcome["error"] in (None, conflict, not_found), outcomes
Issue-Key: glue.delete-schema-versions-range-over-25-versions-rejected|run#19|AssertionError|assert odd == {}, f"never-registered versions reported other errors: {odd!r}"
Issue-Key: glue.deleted-connection-type-keeps-its-connections-and-refuses-new-ones|run#21|AssertionError|assert after_url == _BASE_URL, f"after the type was deleted the connection URL is {after_url!r}"
Issue-Key: glue.register-connection-type-rejects-a-response-configuration-on-the-validation-endpoint|run#12|AssertionError|assert got == (
Issue-Key: glue.resource-link-with-storage-descriptor-rejected|run#16|AssertionError|assert got == (
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: aabae10d68927bbd4edba92c54e9e31d9e270938

# Glue: 5 net-new causes — refusal wording for resource links and connection types, DeleteSchemaVersions per-version error details, a glossary refusal without the JSON envelope, and a connection losing its URL property

> _Note: this issue was identified against the code base at commit `aabae10d68927bbd4edba92c54e9e31d9e270938`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteSchemaVersions

## Description
FIVE net-new root causes in the Glue (sdkId glue, com.amazonaws.glue#AWSGlue) control plane, all surviving the replay's own ownership marking (none of the five checks was marked ALREADY FILED or OWNED by). Each cause must be closed before this issue is submitted.

Cause 1 of 5 — UpdateGlossary's not-found refusal serves the bare sentence instead of the JSON Message envelope (check: glue.concurrent-glossary-delete-conflict-detected).
AWS: Smithy (com.amazonaws.glue#AWSGlue) binds EntityNotFoundException to UpdateGlossary (errorKind client, httpError 400); UpdateGlossary.Identifier is @required @length 1..36 @pattern ^[a-z0-9]+$. The JSON-document envelope around the sentence is recorded behavior only: the exception's Message member is the literal string {"Message":"Business glossary <Identifier> not found."}. Fixed text: `Business glossary ` and the trailing ` not found.` inside the {"Message":...} envelope; the only variable part is the glossary id copied verbatim from the request's Identifier. When UpdateGlossary races DeleteGlossary on one glossary, AWS either commits the update, or refuses the loser with ConcurrentModificationException, or — when the delete lands first — with exactly that enveloped EntityNotFoundException.
Emulator: HTTP 400 and code EntityNotFoundException are right, but the message is the inner sentence with no envelope: 'Business glossary <id> not found.'
Why: every SDK surfaces Error.Message verbatim. A client that decodes this member as the JSON document these metadata-catalog APIs return gets a parse failure where it expected a not-found, so its race-loser branch (retry vs treat-as-deleted) never runs.
Fix: the shared Glue error serializer behind the glossary handlers, on UpdateGlossary's not-found path.
Related, but NOT covering this: open issue 20261225T184525Z-glue-metadata-catalog-refusals-serve-the-bare-sentence.md lists this check in its Cause 1 traces, but its replay key pins a different assertion of the check (the post-race GetGlossary read), so the replay did not mark this failure owned; the failure replayed here is the UpdateGlossary racer's own refusal and stays broken if only the GetGlossary path is fixed.
Traces: glue.concurrent-glossary-delete-conflict-detected.

Cause 2 of 5 — DeleteSchemaVersions reports never-registered version numbers with the wrong ErrorCode and a diagnostic message (check: glue.delete-schema-versions-range-over-25-versions-rejected).
AWS: Smithy: DeleteSchemaVersions.Versions @required @pattern ^[1-9][0-9]*|[1-9][0-9]*-[1-9][0-9]*$; output SchemaVersionErrors is a list of SchemaVersionErrorItem{VersionNumber: long 1..100000, ErrorDetails: {ErrorCode, ErrorMessage}}. Recorded behavior for the per-version entries: a version number covered by the accepted range for which no version was ever registered is reported with ErrorDetails.ErrorCode = `ResourceNotFoundException` and ErrorDetails.ErrorMessage = `Version number not found` — that message is entirely fixed text with no variable parts; the only variable part of the entry is VersionNumber. (The range-width refusal itself, InvalidInputException / 'Can only delete upto 25 Versions.', matched.)
Emulator: the same entries carry ErrorCode `EntityNotFoundException` and ErrorMessage `Schema version is not found. RegistryName: <registry>, SchemaName: <schema>, SchemaArn: null, VersionNumber: <n>, isLatestVersion: false` — a different code plus a diagnostic string that leaks an unresolved `SchemaArn: null`.
Why: a client reconciling a bulk delete branches on ErrorDetails.ErrorCode per version; `EntityNotFoundException` is not the code AWS reports there, so benign "this version never existed" entries are misread as a schema/registry lookup failure and the reconciliation aborts.
Fix: the per-version error construction in the DeleteSchemaVersions handler.
Traces: glue.delete-schema-versions-range-over-25-versions-rejected.

Cause 3 of 5 — a connection of a custom REST connection type loses its URL property from GetConnection (check: glue.deleted-connection-type-keeps-its-connections-and-refuses-new-ones).
AWS: recorded behavior only (Smithy: GetConnection.Name @required, output Connection; DeleteConnectionType output is empty). Deleting a custom connection type is not blocked by, and does not disturb, an existing connection of that type: GetConnection(Name, HidePassword=true) still returns the connection with its ConnectionType, with AuthenticationConfiguration.AuthenticationType = BASIC, and with the URL it was created with readable under the ConnectionProperties key `URL` (the value is whatever the CreateConnection ConnectionInput supplied for the type's Url property).
Emulator: after DeleteConnectionType the connection does read back with its ConnectionType, but ConnectionProperties has no `URL` entry at all — the check's ConnectionProperties.get('URL') is None.
Hypothesis: the emulator keys ConnectionProperties by the property name as literally supplied by the caller/type definition (`Url`) instead of the catalog's canonical uppercase key, or drops properties whose connection type can no longer be resolved.
Why: a client reading a connection back to reach the endpoint it describes finds no URL and cannot use the connection, even though the connection is reported as alive.
Fix: GetConnection's serialization of ConnectionProperties and the stored connection state that must outlive its connection type.
Traces: glue.deleted-connection-type-keeps-its-connections-and-refuses-new-ones.

Cause 4 of 5 — RegisterConnectionType's refusal message for a ResponseConfiguration on the validation endpoint (check: glue.register-connection-type-rejects-a-response-configuration-on-the-validation-endpoint).
AWS: Smithy: RegisterConnectionType.RestConfiguration is @required and binds InvalidInputException (errorKind client, httpError 400). Recorded behavior: registering a type whose RestConfiguration.ValidationEndpointConfiguration carries a ResponseConfiguration is refused with HTTP 400, code InvalidInputException, and message `[RestConfiguration.ValidationEndpointConfiguration.ResponseConfiguration is not supported.]` — fixed text is the bracketed list form `[<member path> is not supported.]`, the variable part being the dotted path of the unsupported member in the request; nothing is registered under that name afterwards.
Emulator: the status 400, the code InvalidInputException and the "registers nothing" part are right, but the message is `The validation endpoint configuration cannot have a response configuration.` — different wording and no member path, so a client cannot see which member it must drop.
Fix: the RestConfiguration validation in the RegisterConnectionType handler (message construction only).
Traces: glue.register-connection-type-rejects-a-response-configuration-on-the-validation-endpoint.

Cause 5 of 5 — CreateTable's refusal message for a resource link that also carries a StorageDescriptor (check: glue.resource-link-with-storage-descriptor-rejected).
AWS: Smithy: CreateTable binds InvalidInputException (errorKind client, httpError 400); TableInput carries both TargetTable and StorageDescriptor, and a TableInput with both is refused. Recorded behavior: HTTP 400, code InvalidInputException, message `Resource path / storage descriptor and resource link cannot exist together in a table!` — the message is entirely fixed text with no variable parts, and no table is created.
Emulator: the status 400 and the code InvalidInputException are right, but the message is `Resource link cannot have a storage descriptor.`
Why: clients and IaC tooling match this refusal by message text to tell an invalid link definition from any other InvalidInputException on CreateTable; different wording routes the failure to the wrong handler.
Fix: the resource-link validation in the CreateTable handler (message construction only).
Traces: glue.resource-link-with-storage-descriptor-rejected.

## Evidence
All five checks replayed with verdict=mismatch against the booted emulator; in causes 1, 4 and 5 the HTTP status and error code matched and only Error.Message diverged.

Cause 1 — glue.concurrent-glossary-delete-conflict-detected: racing UpdateGlossary against DeleteGlossary, the update racer was refused with ('EntityNotFoundException', 'Business glossary <glossaryId> not found.') where the recorded form is ('EntityNotFoundException', '{"Message":"Business glossary <glossaryId> not found."}'). AssertionError at check line 36: assert update_outcome["error"] in (None, conflict, not_found).

Cause 2 — glue.delete-schema-versions-range-over-25-versions-rejected: after three registered versions, DeleteSchemaVersions(Versions='2-26') correctly reported errors for versions 4..26, but every entry read ('EntityNotFoundException', 'Schema version is not found. RegistryName: <registry>, SchemaName: <schema>, SchemaArn: null, VersionNumber: <n>, isLatestVersion: false') where ('ResourceNotFoundException', 'Version number not found') was recorded. AssertionError: "never-registered versions reported other errors".

Cause 3 — glue.deleted-connection-type-keeps-its-connections-and-refuses-new-ones: after RegisterConnectionType (IntegrationType REST, ConnectionProperties {Url: USER_INPUT}), CreateConnection with ConnectionProperties {'Url': 'https://inventory.example.com'} and then DeleteConnectionType, GetConnection(HidePassword=True) returned a Connection whose ConnectionProperties has no 'URL' key — AssertionError: "after the type was deleted the connection URL is None".

Cause 4 — glue.register-connection-type-rejects-a-response-configuration-on-the-validation-endpoint: got ('InvalidInputException', 'The validation endpoint configuration cannot have a response configuration.'); expected ('InvalidInputException', '[RestConfiguration.ValidationEndpointConfiguration.ResponseConfiguration is not supported.]').

Cause 5 — glue.resource-link-with-storage-descriptor-rejected: got ('InvalidInputException', 'Resource link cannot have a storage descriptor.'); expected ('InvalidInputException', 'Resource path / storage descriptor and resource link cannot exist together in a table!').

(Registry, schema, glossary, database and connection names above are this run's generated values; the requirement is the fixed text plus whatever identifiers the request carried.)

## Steps to Reproduce
1. Boot the emulator and replay the behavioral checks listed in trace_ids.
2. Cause 1: glue.create_glossary(Name='g') -> Id; from two threads simultaneously call glue.update_glossary(Identifier=Id, Description='x') and glue.delete_glossary(Identifier=Id); read Error.Message of whichever racer is refused as not-found — AWS returns the document '{"Message":"Business glossary <Id> not found."}', the emulator the bare sentence.
3. Cause 2: create a registry and an AVRO schema, register two more versions (versions 1-3 exist), then glue.delete_schema_versions(SchemaId=..., Versions='2-26') and inspect SchemaVersionErrors — every entry for versions 4..26 must be ErrorCode 'ResourceNotFoundException' / ErrorMessage 'Version number not found'.
4. Cause 3: glue.register_connection_type(ConnectionType='REST-X', IntegrationType='REST', ConnectionProperties={'Url': {...USER_INPUT}}, ...), glue.create_connection(ConnectionInput={'ConnectionType':'REST-X','ConnectionProperties':{'Url':'https://inventory.example.com'}, ...}), glue.delete_connection_type(ConnectionType='REST-X'), then glue.get_connection(Name=..., HidePassword=True) and read Connection['ConnectionProperties']['URL'].
5. Cause 4: glue.register_connection_type(..., RestConfiguration={'ValidationEndpointConfiguration': {'RequestMethod':'GET','RequestPath':'/v3/status','ResponseConfiguration':{'ResultPath':'$.state'}}, ...}) and compare Error.Message.
6. Cause 5: create two databases and a table in the first, then glue.create_table(DatabaseName=<second>, TableInput={'Name':'ledger_alias','TargetTable':{...},'StorageDescriptor':{...}}) and compare Error.Message.
