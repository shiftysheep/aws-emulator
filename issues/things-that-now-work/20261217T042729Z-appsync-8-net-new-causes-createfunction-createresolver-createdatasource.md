Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appsync.create-function-runtime-without-code-rejected appsync.update-function-code-without-runtime-rejected appsync.create-function-unsupported-function-version-rejected appsync.create-resolver-none-source-without-request-template-rejected appsync.event-api-none-data-source-rejected appsync.http-data-source-non-http-endpoint-scheme-rejected appsync.list-types-json-entry-equals-get-type-without-block-description appsync.domain-api-association-lifecycle
Issue-Shape-Id: com.amazonaws.appsync#AWSDeepdishControlPlaneService
Issue-Key: appsync.create-function-runtime-without-code-rejected|run#9|AssertionError|assert got == ("BadRequestException", "Code must be provided for the provided runtime."), (
Issue-Key: appsync.update-function-code-without-runtime-rejected|run#13|AssertionError|assert got == ("BadRequestException", "Runtime must be supplied."), (
Issue-Key: appsync.create-function-unsupported-function-version-rejected|_refusal#9|AssertionError|raise AssertionError(f"the call was accepted where a refusal was expected: {answer!r}")
Issue-Key: appsync.create-resolver-none-source-without-request-template-rejected|_refusal#8|AssertionError|raise AssertionError(f"the resolver was created without its template: {reply!r}")
Issue-Key: appsync.event-api-none-data-source-rejected|_refusal#14|AssertionError|raise AssertionError(f"the call was expected to be refused but succeeded: {result!r}")
Issue-Key: appsync.http-data-source-non-http-endpoint-scheme-rejected|_refusal#10|AssertionError|raise AssertionError(f"the call was expected to be refused but succeeded: {result!r}")
Issue-Key: appsync.list-types-json-entry-equals-get-type-without-block-description|run#14|AssertionError|assert "description" not in single and "description" not in entry, (
Issue-Key: appsync.domain-api-association-lifecycle|_create_domain_name_expect_rejection#8|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.appsync#AWSDeepdishControlPlaneService
Issue-Trace-Services: com.amazonaws.appsync#AWSDeepdishControlPlaneService
Issue-Commit: a002c20ab9e7f9ca380a32e0484493f0b42f3be8

# appsync: 8 net-new causes — CreateFunction/CreateResolver/CreateDataSource skip or mis-word their BadRequestException refusals, GetType/ListTypes leak an SDL block description, and the DomainName lifecycle never settles

> _Note: this issue was identified against the code base at commit `a002c20ab9e7f9ca380a32e0484493f0b42f3be8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateFunction

## Description
Eight independent control-plane divergences in the AppSync emulator, all grounded in failing behavioral checks. Each cause is numbered; a fixer must close all eight.

Cause 1 of 8: CreateFunction with a runtime but no code — refusal message wording.
AWS: Smithy (appsync CreateFunction) models BadRequestException (httpError 400) and members runtime: AppSyncRuntime and code (length 1..32768). A CreateFunction naming a runtime without code is refused 400 BadRequestException with the fixed text "Code must be provided for the provided runtime." (no variable parts).
Emulator: refuses with the right code but the message "Invalid code given. Code is required when a runtime is specified."
Why: a client matching on the documented message (or a test harness comparing it) does not recognise the refusal; the message is part of the contract.
Fix: CreateFunction's validation/refusal wording in its handler.
Traces: appsync.create-function-runtime-without-code-rejected

Cause 2 of 8: UpdateFunction with code but no runtime — refusal message wording.
AWS: refused 400 BadRequestException with the fixed text "Runtime must be supplied."
Emulator: answers BadRequestException "Invalid runtime given. A runtime is required when code is specified."
Why: same as cause 1 — the wording clients are shown diverges.
Fix: UpdateFunction's validation/refusal wording in its handler.
Traces: appsync.update-function-code-without-runtime-rejected

Cause 3 of 8: CreateFunction accepts a functionVersion other than 2018-05-29.
AWS: functionVersion is modeled as a free String, and AWS refuses any value but 2018-05-29 with 400 BadRequestException, fixed text "Invalid function version, supported versions are (2018-05-29)"; nothing is created (ListFunctions stays empty).
Emulator: CreateFunction with functionVersion="2017-02-28" returns HTTP 200 and a functionConfiguration echoing functionVersion "2017-02-28", so an unsupported VTL function version becomes persistent state.
Why: a client that relies on AWS refusing a stale function version silently gets a function AWS would never create, and the resolver pipeline built on it behaves differently from production.
Fix: CreateFunction's input validation in its handler.
Traces: appsync.create-function-unsupported-function-version-rejected

Cause 4 of 8: CreateResolver (UNIT, VTL) accepted with no requestMappingTemplate.
AWS: Smithy marks requestMappingTemplate optional on the shape (it is required for a VTL UNIT resolver), and AWS refuses the create with 400 BadRequestException, fixed text "Request mapping template not specified."; afterwards GetResolver answers NotFoundException "No resolver found."
Emulator: returns HTTP 200 and creates the resolver, with the response carrying only responseMappingTemplate.
Why: a resolver AWS would never create exists in the emulator, so a client's negative path (and the subsequent GetResolver 404) never happens.
Fix: CreateResolver's validation in its handler.
Traces: appsync.create-resolver-none-source-without-request-template-rejected

Cause 5 of 8: CreateDataSource type NONE accepted on an Event API.
AWS: refuses with 400 BadRequestException, fixed text "NONE data sources are not supported for Event APIs."; GetDataSource then answers NotFoundException with the message "Data source <name> not found" (<name> from the request).
Emulator: returns HTTP 200 with dataSource {name, type: "NONE", dataSourceArn} on an Event API.
Why: a client gets a data source that an Event API cannot use, and never sees the refusal that tells it to use a supported type.
Fix: CreateDataSource's validation in its handler (Event API vs GraphQL API branch).
Traces: appsync.event-api-none-data-source-rejected

Cause 6 of 8: HTTP data source with a non-http(s) endpoint scheme accepted.
AWS: CreateDataSource type HTTP with httpConfig.endpoint whose scheme is neither http nor https (e.g. ftp://…) is refused 400 BadRequestException with the fixed text "Invalid endpoint configuration."; GetDataSource then answers NotFoundException "Data source <name> not found".
Emulator: returns HTTP 200 and stores httpConfig.endpoint with the ftp:// scheme.
Why: an endpoint AppSync can never call is accepted, so the client discovers the problem only at resolver time (or not at all).
Fix: CreateDataSource httpConfig validation in its handler.
Traces: appsync.http-data-source-non-http-endpoint-scheme-rejected

Cause 7 of 8: GetType/ListTypes surface a `description` for a type whose SDL carries a block-string description.
AWS: Type.description exists in the model but AWS does not populate it from an SDL block-string description: GetType (JSON and SDL) and the matching ListTypes entry carry no `description` member at all, and the block string appears in neither definition.
Emulator: both GetType and the ListTypes (JSON) entry return description = the SDL block string (recorded value: the type's doc text).
Why: a client comparing ListTypes/GetType against the schema it uploaded sees a member AWS never sends, and round-tripping the type definition reintroduces documentation AWS strips.
Fix: the type projection used by GetType/ListTypes (its serializer/state), which must not carry SDL descriptions.
Traces: appsync.list-types-json-entry-equals-get-type-without-block-description

Cause 8 of 8: the DomainName lifecycle never reaches its terminal refusal.
AWS: CreateDomainName with a certificate of self-signed provenance is refused 400 BadRequestException "Certificate is invalid."; GetDomainName then answers NotFoundException "Domain name not found", ListDomainNames omits the name, and AssociateApi answers NotFoundException "Domain name not found." (note the trailing period on AssociateApi's message and its absence on GetDomainName's).
Emulator: recorded behavior only — the check never reaches those assertions and is cut off after its 60 s budget while CreateDomainName is being retried, i.e. the emulator never produces a settled, non-transient refusal for this call. The open issue 20261025T182150Z-appsync-createdomainname-stub.md (CreateDomainName scaffold stub) may share this cause; this check was not marked as blocked by it.
Why: a client cannot complete the domain-name negative path at all: the call neither succeeds nor settles into the modeled refusal.
Fix: CreateDomainName's handler (certificate validation and its refusal), and the GetDomainName/ListDomainNames/AssociateApi not-found paths that follow it.
Traces: appsync.domain-api-association-lifecycle

## Evidence
appsync.create-function-runtime-without-code-rejected: expected ('BadRequestException', 'Code must be provided for the provided runtime.'), got ('BadRequestException', 'Invalid code given. Code is required when a runtime is specified.').
appsync.update-function-code-without-runtime-rejected: expected ('BadRequestException', 'Runtime must be supplied.'), got ('BadRequestException', 'Invalid runtime given. A runtime is required when code is specified.').
appsync.create-function-unsupported-function-version-rejected: expected BadRequestException 'Invalid function version, supported versions are (2018-05-29)'; got HTTP 200 with functionConfiguration{functionVersion: '2017-02-28'} (ids/arns in the recording are per-run values).
appsync.create-resolver-none-source-without-request-template-rejected: expected BadRequestException 'Request mapping template not specified.'; got HTTP 200 with resolver{typeName Query, fieldName greeting, kind UNIT} and no requestMappingTemplate.
appsync.event-api-none-data-source-rejected: expected BadRequestException 'NONE data sources are not supported for Event APIs.'; got HTTP 200 with dataSource{type 'NONE'}.
appsync.http-data-source-non-http-endpoint-scheme-rejected: expected BadRequestException 'Invalid endpoint configuration.'; got HTTP 200 with httpConfig{endpoint 'ftp://<host:port>'}.
appsync.list-types-json-entry-equals-get-type-without-block-description: assertion "a description surfaced: get='A part held in stock' list='A part held in stock'" — AWS sends no description member.
appsync.domain-api-association-lifecycle: 'Check timed out after 60.0s' — the CreateDomainName refusal never settles.

## Steps to Reproduce
1. CreateGraphqlApi (API_KEY) and StartSchemaCreation; create a NONE data source.
2. CreateFunction with runtime {APPSYNC_JS,1.0.0} and no code -> observe the message. UpdateFunction with code and no runtime -> observe the message.
3. CreateFunction with functionVersion='2017-02-28' plus request/response mapping templates -> observe HTTP 200 instead of BadRequestException; ListFunctions shows the function.
4. CreateResolver kind=UNIT with dataSourceName and only responseMappingTemplate -> observe HTTP 200.
5. CreateApi (Event API) then CreateDataSource type=NONE -> observe HTTP 200.
6. CreateDataSource type=HTTP with httpConfig.endpoint='ftp://host:port' -> observe HTTP 200.
7. StartSchemaCreation with a type carrying a """block description"""; GetType(format=JSON) and ListTypes(format=JSON) -> observe a description member.
8. ImportCertificate (self-signed) then CreateDomainName with it -> the call never settles into BadRequestException 'Certificate is invalid.'
