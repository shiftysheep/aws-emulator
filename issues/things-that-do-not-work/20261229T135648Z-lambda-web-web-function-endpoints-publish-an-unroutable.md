Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda-web.signed-https-get-on-web-function-endpoint-serves-handler-response lambda-web.unsigned-https-get-on-web-function-endpoint-rejected lambda-web.endpoint-auth-type-enforces-sigv4-for-iamauth-and-allows-unsigned-for-applicationmanaged lambda-web.iamauth-endpoint-forged-sigv4-signature-rejected-while-the-valid-signature-is-served lambda-web.nodejs24-web-function-server-loads-a-bundled-package-imports-http2-and-sees-fetch-globals lambda-web.create-web-function-name-longer-than-64-characters-rejected lambda-web.create-web-function-log-group-off-its-name-pattern-rejected lambda-web.create-web-function-endpoint-region-off-its-pattern-rejected lambda-web.create-web-function-runtime-off-its-identifier-pattern-rejected lambda-web.create-web-function-endpoint-name-longer-than-64-characters-rejected lambda-web.create-web-function-revision-description-over-256-characters-rejected lambda-web.create-web-function-code-version-id-over-1024-characters-rejected lambda-web.create-web-function-tag-key-outside-its-character-set-rejected lambda-web.create-web-function-empty-environment-variable-name-rejected
Issue-Shape-Id: com.amazonaws.lambdaweb#LambdaWeb
Issue-Key: lambda-web.signed-https-get-on-web-function-endpoint-serves-handler-response|run#2|PublishedUrlRejected|url = ctx.endpoint_url(domain_name)
Issue-Key: lambda-web.unsigned-https-get-on-web-function-endpoint-rejected|run#2|PublishedUrlRejected|url = ctx.endpoint_url(domain_name)
Issue-Key: lambda-web.endpoint-auth-type-enforces-sigv4-for-iamauth-and-allows-unsigned-for-applicationmanaged|_http#23|PublishedUrlRejected|target, route_headers = ctx.endpoint_route(url)
Issue-Key: lambda-web.iamauth-endpoint-forged-sigv4-signature-rejected-while-the-valid-signature-is-served|run#22|PublishedUrlRejected|url = ctx.endpoint_url(endpoint["domainName"]) + "/probe"
Issue-Key: lambda-web.nodejs24-web-function-server-loads-a-bundled-package-imports-http2-and-sees-fetch-globals|run#27|PublishedUrlRejected|url = ctx.endpoint_url(endpoint["domainName"]) + "/report"
Issue-Key: lambda-web.create-web-function-name-longer-than-64-characters-rejected|run#17|AssertionError|assert (code, message) == ("ValidationException", expected), (
Issue-Key: lambda-web.create-web-function-log-group-off-its-name-pattern-rejected|run#14|AssertionError|assert message == (
Issue-Key: lambda-web.create-web-function-endpoint-region-off-its-pattern-rejected|run#22|AssertionError|assert (code, message) == ("ValidationException", (
Issue-Key: lambda-web.create-web-function-runtime-off-its-identifier-pattern-rejected|run#10|AssertionError|assert message == (
Issue-Key: lambda-web.create-web-function-endpoint-name-longer-than-64-characters-rejected|run#10|AssertionError|assert message == (
Issue-Key: lambda-web.create-web-function-revision-description-over-256-characters-rejected|run#10|AssertionError|assert message == (
Issue-Key: lambda-web.create-web-function-code-version-id-over-1024-characters-rejected|run#10|AssertionError|assert message == (
Issue-Key: lambda-web.create-web-function-tag-key-outside-its-character-set-rejected|_refused#19|AssertionError|raise AssertionError(f"the request was accepted where a refusal was expected: {answer!r}")
Issue-Key: lambda-web.create-web-function-empty-environment-variable-name-rejected|_refused#19|AssertionError|raise AssertionError(f"the request was accepted where a refusal was expected: {answer!r}")
Issue-Finder-Service: com.amazonaws.lambdaweb#LambdaWeb
Issue-Trace-Services: com.amazonaws.lambdaweb#LambdaWeb
Issue-Commit: 78259c51607ac82766bb27d9df56f1bd61b1566e

# lambda-web: web-function endpoints publish an unroutable domainName, and CreateWebFunction's ValidationException messages and map-key validation diverge from AWS (8 causes)

> _Note: this issue was identified against the code base at commit `78259c51607ac82766bb27d9df56f1bd61b1566e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateWebFunction

## Description
Eight distinct root causes found in the lambda-web emulator by the behavioral suite. All are in the lambda-web service; a fixer must close all eight before submitting.

Cause 1 of 8 — the endpoint data plane is published on a host the emulator does not serve.
AWS: CreateWebFunction/GetWebFunctionEndpoint return endpoint.domainName, and an HTTPS request to that name reaches the web function's HTTP server (recorded behavior only; the Smithy model types domainName as a string and says nothing about reachability). A customer resolves the published name and gets the handler's response.
Emulator: the published domainName is a synthetic DNS label of the form '<32-hex>.lambda-web.<region>.localhost' (e.g. 'https://621dec0e782253c67a3073fe5ff2e51a.lambda-web.us-west-2.localhost'). That host is not one of the emulator's own hosts and resolves nowhere; the replay refuses it with 'endpoint_url was given https://<hash>.lambda-web.<region>.localhost (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:<port>/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener'. Every check that signs or sends a request to the endpoint dies before issuing it, so auth-type enforcement (IamAuth SigV4 required, ApplicationManaged unsigned allowed), forged-signature rejection and the Node.js server behaviours were never exercised.
Why: a client that reads domainName and calls it gets a name-resolution failure instead of the handler's response — the entire web-function data plane is unreachable, so nothing can invoke a deployed function.
Fix: the endpoint publisher/serializer that fills endpoint.domainName must announce a host:port the emulator actually listens on (the emulator's own host, or a per-resource listener), and the data-plane router must serve the web function's HTTP server at that address.
Traces: lambda-web.signed-https-get-on-web-function-endpoint-serves-handler-response, lambda-web.unsigned-https-get-on-web-function-endpoint-rejected, lambda-web.endpoint-auth-type-enforces-sigv4-for-iamauth-and-allows-unsigned-for-applicationmanaged, lambda-web.iamauth-endpoint-forged-sigv4-signature-rejected-while-the-valid-signature-is-served, lambda-web.nodejs24-web-function-server-loads-a-bundled-package-imports-http2-and-sees-fetch-globals.

Cause 2 of 8 — functionName length refusals use a made-up message and the wrong bound.
AWS: Smithy: CreateWebFunction.functionName @length min 1 max 256. A name of 65 characters is refused with ValidationException and the message 'Invalid function name or ARN '<name>'' (fixed text 'Invalid function name or ARN ' plus the requested name in single quotes); a name of 257 characters is refused with ValidationException and '1 validation error detected: Value '<name>' at 'functionName' failed to satisfy constraint: Member must have length less than or equal to 256' (fixed text, with the requested name as the variable part). An empty name gives '... Member must have length greater than or equal to 1'.
Emulator: ValidationException with message 'Member must have length less than or equal to 64: functionName' — neither AWS message shape, no '1 validation error detected:' prefix, no echoed value, the member name trailing after a colon, and the bound stated as 64 where the model and service say 256 (64 is the service-level name limit AWS reports through the 'Invalid function name or ARN' message instead).
Why: a client matching on AWS's message text or parsing the 'N validation error(s) detected' envelope sees an unrecognised string, and a client that trusts the stated bound believes names of 65–256 characters are structurally illegal.
Fix: CreateWebFunction/GetWebFunction input validation and the ValidationException message builder for functionName.
Traces: lambda-web.create-web-function-name-longer-than-64-characters-rejected.

Cause 3 of 8 — pattern constraint messages are rendered with the regex anchors.
AWS: a @pattern violation is reported as '... failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>' where <pattern> is rendered WITHOUT the leading ^ and trailing $ anchors — e.g. for LoggingConfig.logGroup (Smithy @pattern '^[a-zA-Z0-9\.\-_/#]+$') AWS renders '[a-zA-Z0-9\.\-_/#]+', and for Region (Smithy @pattern '^([a-z]{2,}-){2,}[0-9]$') it renders '([a-z]{2,}-){2,}[0-9]'.
Emulator: it echoes the model pattern verbatim, anchors included: '... Member must satisfy regular expression pattern: ^[a-zA-Z0-9\.\-_/#]+$' for a logGroup containing a colon, and '... pattern: ^([a-z]{2,}-){2,}[0-9]$' for a region.
Why: a client comparing the message to AWS's, or echoing the pattern to a user, gets text AWS never emits.
Fix: the ValidationException message formatter shared by the operation's validation — strip the anchors when rendering a @pattern trait.
Traces: lambda-web.create-web-function-log-group-off-its-name-pattern-rejected, lambda-web.create-web-function-endpoint-region-off-its-pattern-rejected, lambda-web.create-web-function-runtime-off-its-identifier-pattern-rejected.

Cause 4 of 8 — list-member violations are reported per element instead of AWS's aggregated collection form.
AWS: an illegal member of endpointConfig.regions is reported against the LIST, with the whole list as the value and every member constraint aggregated: '1 validation error detected: Value '[<region>]' at 'endpointConfig.regions' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 50, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: ([a-z]{2,}-){2,}[0-9]]' (Smithy: RegionList member @length 1..50, @pattern '^([a-z]{2,}-){2,}[0-9]$'). Fixed text is everything outside the value; the variable part is the rendered list.
Emulator: it reports the single element and a single constraint: '1 validation error detected: Value 'US-WEST-2' at 'endpointConfig.regions.1.member' failed to satisfy constraint: Member must satisfy regular expression pattern: ^([a-z]{2,}-){2,}[0-9]$' — an indexed '.1.member' path AWS does not use here, the bare element as the value, and only the pattern constraint.
Why: a client that keys off the member path ('endpointConfig.regions') or reads the aggregated constraint list to report which bound was missed cannot interpret the emulator's message.
Fix: the collection-member validation path and its message builder for CreateWebFunction's endpointConfig.regions.
Traces: lambda-web.create-web-function-endpoint-region-off-its-pattern-rejected.

Cause 5 of 8 — the runtime constraint pattern reported omits the runtime-ARN alternative.
AWS: refusing runtime 'nodejs24.X' gives ValidationException '1 validation error detected: Value 'nodejs24.X' at 'revisionConfig.buildConfig.runtimeConfig.runtime' failed to satisfy constraint: Member must satisfy regular expression pattern: ([a-z][a-z0-9]*(\.[a-z0-9]+)*|arn:(aws[a-z-]*):lambda:[a-z0-9-]+:[0-9]{12}:.+)' — the service accepts either a runtime identifier or a Lambda ARN, and the message states that alternation.
Emulator: '... Member must satisfy regular expression pattern: ^[a-z][a-z0-9]*(\.[a-z0-9]+)*$' — the on-disk model's RuntimeConfig.runtime @pattern only, without the ARN alternative (and with anchors, see Cause 3).
Why: a client is told a runtime ARN is illegal where AWS's own message says it is accepted; the emulator may also refuse valid ARN-form runtimes.
Fix: the runtime validation for revisionConfig.buildConfig.runtimeConfig.runtime and the pattern text its ValidationException reports.
Traces: lambda-web.create-web-function-runtime-off-its-identifier-pattern-rejected.

Cause 6 of 8 — over-length string refusals do not echo the rejected value.
AWS: a @length violation echoes the request's value verbatim between single quotes: '1 validation error detected: Value '<the value as sent>' at '<member path>' failed to satisfy constraint: Member must have length less than or equal to <max>' (Smithy: EndpointConfig.endpointName @length max 256; RevisionConfig.description @length max 256; S3Object.versionId @length max 1024). The echoed value is the variable part, the rest is fixed text.
Emulator: the correct member path and bound, but the value is abbreviated with a byte count instead of echoed — 'Value 'mmmm…mmm... [257 bytes]' at 'endpointConfig.endpointName' ...', 'Value 'dddd…ddd... [257 bytes]' at 'revisionConfig.description' ...', 'Value 'vvvv…vvv... [1025 bytes]' at 'revisionConfig.buildConfig.codeConfig.s3Object.versionId' ...'.
Why: a client that reads back the offending value from the message (to point at the field it sent) gets a truncated placeholder, and any text comparison against AWS's message fails.
Fix: the ValidationException message builder for @length violations — render the full value as submitted, with no elision.
Traces: lambda-web.create-web-function-endpoint-name-longer-than-64-characters-rejected, lambda-web.create-web-function-revision-description-over-256-characters-rejected, lambda-web.create-web-function-code-version-id-over-1024-characters-rejected.

Cause 7 of 8 — tag keys are not validated at all.
AWS: Smithy: Tags key @length 1..128, @pattern '^[a-zA-Z0-9 _\.:/=+\-@]+$'. A key outside that set ('cost#centre', 'cost!centre', 'cost$centre', 'coût') is refused with ValidationException '1 validation error detected: Value '{<key>=<value>}' at 'tags' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [a-zA-Z0-9 _\.:/=+\-@]+]' — fixed text apart from the rendered map entry; nothing is created, and GetWebFunction then answers ResourceNotFoundException 'The function <function ARN> does not exist.'
Emulator: the request is ACCEPTED with HTTP 202 and the function, revision and endpoint are created under the illegal tag key.
Why: a client writes tags AWS would reject, so its code paths for the refusal never run and the emulator's state holds resources real AWS would not have created.
Fix: CreateWebFunction's input validation for the tags map keys (and its ValidationException message), before any state is written.
Traces: lambda-web.create-web-function-tag-key-outside-its-character-set-rejected.

Cause 8 of 8 — environment-variable names are not validated.
AWS: Smithy: EnvironmentVariables (sensitive map) key @length min 1, @pattern '^[a-zA-Z]([a-zA-Z0-9_])*$'. An empty variable name is refused with ValidationException '1 validation error detected: Value at 'revisionConfig.serviceConfig.environmentVariables' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [a-zA-Z]([a-zA-Z0-9_])*]' — because the map is sensitive, the message names the member WITHOUT echoing any value; the whole string is fixed text apart from the member path. Nothing is created, and GetWebFunction then answers ResourceNotFoundException 'The function <function ARN> does not exist.'
Emulator: the request is ACCEPTED with HTTP 202 and the function/revision/endpoint are created.
Why: a client gets a function built with an environment variable AWS would have refused, and never sees the refusal it handles.
Fix: CreateWebFunction's input validation for revisionConfig.serviceConfig.environmentVariables map keys, plus the sensitive-aware (value-free) ValidationException message.
Traces: lambda-web.create-web-function-empty-environment-variable-name-rejected.

## Evidence
Cause 1: replay aborts with simparity.published.PublishedUrlRejected: "endpoint_url was given https://621dec0e782253c67a3073fe5ff2e51a.lambda-web.us-west-2.localhost (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:39369/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener". CreateWebFunction's response carries endpoint.domainName = '45b3d3122687d4dbfaffea57037d9a78.lambda-web.us-west-2.localhost'. Expected: a domainName the emulator serves, which answers the handler's response over HTTPS.
Cause 2: expected (65 chars) ValidationException "Invalid function name or ARN '<name>'"; expected (257 chars) "1 validation error detected: Value '<name>' at 'functionName' failed to satisfy constraint: Member must have length less than or equal to 256"; actual ValidationException 'Member must have length less than or equal to 64: functionName'.
Cause 3: expected "... Member must satisfy regular expression pattern: [a-zA-Z0-9\.\-_/#]+"; actual "... pattern: ^[a-zA-Z0-9\.\-_/#]+$". Same for regions: expected "([a-z]{2,}-){2,}[0-9]", actual "^([a-z]{2,}-){2,}[0-9]$".
Cause 4: expected "1 validation error detected: Value '[US-WEST-2]' at 'endpointConfig.regions' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 50, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: ([a-z]{2,}-){2,}[0-9]]"; actual "1 validation error detected: Value 'US-WEST-2' at 'endpointConfig.regions.1.member' failed to satisfy constraint: Member must satisfy regular expression pattern: ^([a-z]{2,}-){2,}[0-9]$".
Cause 5: expected pattern text "([a-z][a-z0-9]*(\.[a-z0-9]+)*|arn:(aws[a-z-]*):lambda:[a-z0-9-]+:[0-9]{12}:.+)"; actual "^[a-z][a-z0-9]*(\.[a-z0-9]+)*$" for value 'nodejs24.X' at 'revisionConfig.buildConfig.runtimeConfig.runtime'.
Cause 6: expected "Value '<257-character value>' at 'endpointConfig.endpointName' ..."; actual "Value 'mmmm... [257 bytes]' at 'endpointConfig.endpointName' ..."; likewise '... [257 bytes]' at 'revisionConfig.description' and '... [1025 bytes]' at 'revisionConfig.buildConfig.codeConfig.s3Object.versionId'.
Cause 7: expected ValidationException for tag key 'cost#centre'; actual HTTP 202 with functionArn 'arn:aws:lambda:<region>:<account>:web-function/<name>', state Active, revision rev-00002 Pending ("the request was accepted where a refusal was expected").
Cause 8: expected ValidationException for environmentVariables key ''; actual HTTP 202 with the function created ("the request was accepted where a refusal was expected").

## Steps to Reproduce
1. Clone the repo and run the behavioral suite (simparity-behavioral-aws-v1) against the emulator.
2. Cause 1: CreateWebFunction with endpointConfig {endpointName 'main', endpointType 'HomeRegion', authType 'IamAuth'}, wait for the revision to go Active, read endpoint.domainName and send an HTTPS GET (SigV4-signed) to it — the host does not resolve to the emulator.
3. Cause 2: CreateWebFunction with a 65-character and then a 257-character functionName; compare code and message.
4. Cause 3: CreateWebFunction with revisionConfig.serviceConfig.telemetryConfig.loggingConfig.logGroup = '/sim2real/web/<name>:app', and with endpointConfig.regions = ['US-WEST-2']; compare the rendered pattern.
5. Cause 4: CreateWebFunction with endpointConfig.regions = ['US-WEST-2'] (and with the region's numeric suffix dropped); compare the member path and constraint list.
6. Cause 5: CreateWebFunction with runtimeConfig.runtime = 'nodejs24.X'; compare the pattern text.
7. Cause 6: CreateWebFunction with a 257-character endpointConfig.endpointName, a 257-character revisionConfig.description, and a 1025-character codeConfig.s3Object.versionId; check the echoed Value.
8. Cause 7: CreateWebFunction with tags {'cost#centre': 'outside the set'} — observe HTTP 202 instead of ValidationException.
9. Cause 8: CreateWebFunction (with botocore parameter_validation disabled) with revisionConfig.serviceConfig.environmentVariables {'': 'nameless'} — observe HTTP 202 instead of ValidationException.
