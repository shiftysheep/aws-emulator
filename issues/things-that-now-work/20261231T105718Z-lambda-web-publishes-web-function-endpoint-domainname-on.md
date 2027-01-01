Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda-web.signed-https-get-on-web-function-endpoint-serves-handler-response lambda-web.unsigned-https-get-on-web-function-endpoint-rejected lambda-web.endpoint-auth-type-enforces-sigv4-for-iamauth-and-allows-unsigned-for-applicationmanaged lambda-web.iamauth-endpoint-forged-sigv4-signature-rejected-while-the-valid-signature-is-served lambda-web.nodejs24-web-function-server-loads-a-bundled-package-imports-http2-and-sees-fetch-globals
Issue-Shape-Id: com.amazonaws.lambdaweb#LambdaWeb
Issue-Key: lambda-web.signed-https-get-on-web-function-endpoint-serves-handler-response|run#2|PublishedUrlRejected|url = ctx.endpoint_url(domain_name)
Issue-Key: lambda-web.unsigned-https-get-on-web-function-endpoint-rejected|run#2|PublishedUrlRejected|url = ctx.endpoint_url(domain_name)
Issue-Key: lambda-web.endpoint-auth-type-enforces-sigv4-for-iamauth-and-allows-unsigned-for-applicationmanaged|_http#23|PublishedUrlRejected|target, route_headers = ctx.endpoint_route(url)
Issue-Key: lambda-web.iamauth-endpoint-forged-sigv4-signature-rejected-while-the-valid-signature-is-served|run#22|PublishedUrlRejected|url = ctx.endpoint_url(endpoint["domainName"]) + "/probe"
Issue-Key: lambda-web.nodejs24-web-function-server-loads-a-bundled-package-imports-http2-and-sees-fetch-globals|run#27|PublishedUrlRejected|url = ctx.endpoint_url(endpoint["domainName"]) + "/report"
Issue-Finder-Service: com.amazonaws.lambdaweb#LambdaWeb
Issue-Trace-Services: com.amazonaws.lambdaweb#LambdaWeb
Issue-Commit: a29902234f75c046df0d12316644781b356e9d93

# lambda-web publishes web-function endpoint domainName on an unroutable host, so the entire endpoint data plane (signed/unsigned GETs, IamAuth enforcement, Node.js 24 runtime) is unreachable

> _Note: this issue was identified against the code base at commit `a29902234f75c046df0d12316644781b356e9d93`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetWebFunctionEndpoint

## Description
Cause 1 of 1: the web-function endpoint address the emulator publishes is not an address the emulator serves, so every data-plane check against a web-function endpoint is blocked before a single HTTP request is issued.

AWS: CreateWebFunction (Smithy: PUT /2025-03-07/web-functions, 202) returns endpoint (FunctionEndpointSummary) and GetWebFunctionEndpoint (Smithy: GET /2025-03-07/web-functions/{functionName}/endpoints/{endpointName}) returns the required member domainName (target DomainName, @length 4..256, @pattern '^([a-z0-9-]+\.)+[a-z]+$'), together with authType (enum ApplicationManaged | IamAuth; the model documents 'IamAuth - Lambda uses IAM to authorize requests, which must be signed with Signature Version 4 (SigV4)'). In AWS an HTTPS request to that domainName reaches the web function's HTTP server: with authType IamAuth a correctly SigV4-signed request is served and an unsigned or forged-signature request is refused, with authType ApplicationManaged an unsigned request is served, and the function's configured runtime (e.g. nodejs24) executes the bundled server. Endpoint reachability itself is recorded behavior only — the model constrains the shape of domainName but not what it resolves to.

Emulator: domainName is filled with a synthetic label of the form '<32-hex>.lambda-web.<region>.localhost' (observed values include 'https://29bfc5c35bf72a4da8c7217596f70a11.lambda-web.us-west-2.localhost', 'https://286eb57164117de25aeea4f9f06f7bb8.lambda-web.us-west-2.localhost', 'https://8f3dca5c9017cb3f6a353723cba13531.lambda-web.us-west-2.localhost', 'https://4e7fdaa4ca013a6803ed852ce4e80dc6.lambda-web.us-west-2.localhost', 'https://cafbbf193664a1fed4d9b63fda089ec9.lambda-web.us-west-2.localhost/'; the hex label and the port in the message are per-run values, not part of the requirement). That host is not one of the emulator's own hosts and resolves nowhere, so the replay refuses to issue the request: simparity.published.PublishedUrlRejected - 'endpoint_url was given <url> (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:<port>/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener'. The emulator announced an address other than the one it is reached on.

Why: a client that creates a web function and reads endpoint.domainName has no way to invoke it. Nothing downstream of the control plane is observable: a SigV4-signed GET never returns the handler response, IamAuth never rejects an unsigned or forged signature, ApplicationManaged never serves an unsigned request, and a nodejs24 server that loads a bundled package, imports node:http2 and uses the fetch globals is never executed. Every behaviour that depends on the endpoint being reachable silently cannot be exercised.

Fix: the endpoint publisher/serializer that fills domainName in the CreateWebFunction endpoint summary and in GetWebFunctionEndpoint (and regionalEndpoints) - it must announce a host:port the emulator actually listens on - plus the data-plane listener that serves the web function and applies authType. Related open issues 20261229T135648Z-kms-lambda-web-a-cmk-encrypted-web-function.md and 20261229T135648Z-lambda-web-logs-web-function-console-output-and.md report the same unroutable-domainName symptom under the kms__lambda-web and lambda-web__logs headings; neither covers the lambda-web checks listed here, which is why this is filed separately for the lambda-web heading.

Traces: lambda-web.signed-https-get-on-web-function-endpoint-serves-handler-response, lambda-web.unsigned-https-get-on-web-function-endpoint-rejected, lambda-web.endpoint-auth-type-enforces-sigv4-for-iamauth-and-allows-unsigned-for-applicationmanaged, lambda-web.iamauth-endpoint-forged-sigv4-signature-rejected-while-the-valid-signature-is-served, lambda-web.nodejs24-web-function-server-loads-a-bundled-package-imports-http2-and-sees-fetch-globals.

## Evidence
Expected: GetWebFunctionEndpoint (and the endpoint summary returned by CreateWebFunction) publishes a domainName that the emulator serves; an HTTPS GET to it returns the web function handler's response (HTTP 200 with the handler body) when the request is authorized for the endpoint's authType, and is refused when it is not (unsigned or forged SigV4 against an IamAuth endpoint -> 403 Forbidden).

Actual: all five lambda-web endpoint checks fail identically with simparity.published.PublishedUrlRejected raised at context.py:756 from endpoint_route (context.py:740): "endpoint_url was given https://<32-hex>.lambda-web.us-west-2.localhost (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:<port>/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener". The 32-hex label and the 127.0.0.1 port differ per run and are not part of the requirement; the defect is that the published name is not an address the emulator serves, so no request is ever issued and no response status, body or auth outcome can be compared.

## Steps to Reproduce
1. Clone the repo and run the behavioral suite (simparity-behavioral-aws-v1).
2. CreateWebFunction with a code revision and endpointConfig {endpointName, endpointType 'HomeRegion', authType 'IamAuth'}; wait for the function and revision to become Active.
3. Call GetWebFunctionEndpoint and read domainName - it is '<32-hex>.lambda-web.<region>.localhost', a host the emulator does not listen on.
4. Send a SigV4-signed HTTPS GET to 'https://<domainName>/': the name does not resolve to the emulator, so the handler response is never served.
5. Repeat with authType 'ApplicationManaged' (unsigned GET must be served), with a forged SigV4 signature against the IamAuth endpoint (must be refused), and with a nodejs24 revision bundling a package that imports node:http2 and uses fetch globals - all are blocked by the same unroutable published address.
