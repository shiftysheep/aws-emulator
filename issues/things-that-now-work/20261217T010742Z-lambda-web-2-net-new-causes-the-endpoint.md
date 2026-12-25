Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda-web.iamauth-endpoint-forged-sigv4-signature-rejected-while-the-valid-signature-is-served lambda-web.nodejs24-web-function-server-loads-a-bundled-package-imports-http2-and-sees-fetch-globals lambda-web__logs.web-function-console-output-lands-in-its-centralized-and-local-log-groups
Issue-Key: lambda-web.iamauth-endpoint-forged-sigv4-signature-rejected-while-the-valid-signature-is-served|run#27|AssertionError|assert re.fullmatch(r"[A-Z0-9]{26}", request_id), (
Issue-Key: lambda-web.nodejs24-web-function-server-loads-a-bundled-package-imports-http2-and-sees-fetch-globals|run#30|AssertionError|assert report == _EXPECTED_REPORT, (
Issue-Key: lambda-web__logs.web-function-console-output-lands-in-its-centralized-and-local-log-groups|run#32|AssertionError|assert re.fullmatch(r"[A-Z0-9]{26}", request_id), (
Issue-Finder-Service: com.amazonaws.lambdaweb#LambdaWeb
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.lambdaweb#LambdaWeb
Issue-Commit: e169566162958e238ccf4b2e1c5e5974a08d8355

# lambda-web: 2 net-new causes — the endpoint data plane's lambda-web-request-id header is a UUID instead of AWS's 26-character request id, and the nodejs24.x runtime has neither dynamic ESM import of node: builtins nor the WHATWG fetch globals

> _Note: this issue was identified against the code base at commit `e169566162958e238ccf4b2e1c5e5974a08d8355`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetWebFunctionEndpoint

## Description
Two net-new root causes in the lambda-web endpoint data plane.

Cause 1 of 2: every response the web function endpoint data plane serves carries a lambda-web-request-id header whose value is a hyphenated UUID, not the request id format AWS's Lambda Web endpoints emit. Failing checks: lambda-web.iamauth-endpoint-forged-sigv4-signature-rejected-while-the-valid-signature-is-served, lambda-web__logs.web-function-console-output-lands-in-its-centralized-and-local-log-groups (and it is also the next assertion lambda-web__logs.web-function-server-that-throws-at-startup-is-refused-and-logs-its-error-beside-a-serving-twin reaches once its own cause is fixed).

  AWS: the endpoint data plane published by GetWebFunctionEndpointResponse$domainName (Smithy: required, length 4..256, pattern ^([a-z0-9-]+\.)+[a-z]+$) is not itself modelled, so this is recorded behavior only: every answer from that address — a 200 served by the customer's server and a 403 refusal alike — carries a lambda-web-request-id response header whose value is a 26-character uppercase-alphanumeric id, i.e. it matches ^[A-Z0-9]{26}$ (26 characters drawn from A-Z and 0-9, no hyphens and no lower case). That id is also the value interpolated into the "Request ID: {request-id}" line of the refusal page, so the two must agree. The id itself is a per-response value and no recorded id is part of the requirement; only its shape and its agreement with the page are.

  Emulator: the header carries a lower-case hyphenated UUID, e.g. 'c374324a-b31f-4057-bf6e-6852609c4072' on the 403 the forged-signature request is refused with and '1a83d723-0916-4007-8e28-59b45e5ee85f' on the 200 the signed request is served — 36 characters with hyphens and lower-case hex, which cannot match the AWS id shape.

  Why: a client that correlates an endpoint answer with the request id the service reports — in the refusal page, in a support case, or against the requestId the function's own log records carry — gets an identifier of a shape AWS never issues. Any consumer that parses or validates the id (fixed-width fields, log-index keys, regex extraction from the error page) rejects or mis-stores it.

  Fix: the request-id minting in the lambda-web endpoint data plane (the endpoint listener's per-request id generation in the lambda-web service crate's endpoint-plane module), which must produce a 26-character uppercase base32-style id and use that same value for the header and for the Request ID line of the pages it serves, instead of a UUID. Note the fixed issue 20261111T072317Z-lambda-web-iamauth-endpoint-s-unsigned-request-refusal.md added the header and the HTML page but only required the header to be non-empty; it did not constrain the id's shape, so it does not cover this.

Cause 2 of 2: a nodejs24.x web function's server process does not get a Node 24 runtime — a dynamic ESM import of a built-in module fails and the WHATWG fetch globals are absent. Failing check: lambda-web.nodejs24-web-function-server-loads-a-bundled-package-imports-http2-and-sees-fetch-globals.

  AWS: Smithy models only the identifier (RevisionConfig.buildConfig.runtimeConfig.runtime, String length 1..30, pattern ^[a-z][a-z0-9]*(\.[a-z0-9]+)*$, required, "The runtime identifier for the web function"); what that identifier provides is recorded behavior only. The recording shows a web function built with runtime "nodejs24.x" running on Node.js 24, where the server can require() a CommonJS package bundled under node_modules/ in the deployment zip, can `await import('node:http2')` and receive a namespace whose `connect` is a function, and sees `fetch`, `Request`, `Response` and `Headers` as global functions (all four are standard Node 18+ globals and are not flag-gated on Node 24).

  Emulator: the server reports {'required': 'hello', 'imported': 'failed:undefined', 'fetch': 'undefined', 'Request': 'undefined', 'Response': 'undefined', 'Headers': 'undefined'} — only the bundled CommonJS require works. `await import('node:http2')` throws (the handler reports err.code as undefined, so the rejection is not even a Node module-resolution error), and none of the four fetch globals is defined. That is the signature of the code running on an interpreter that is not Node 24 (no ESM dynamic import of node: builtins, no undici globals), not of a missing dependency in the customer package.

  Why: any modern Node server deployed as a web function breaks on the emulator. `fetch` is how Node 18+ code makes outbound HTTP calls and `Request`/`Response`/`Headers` are how web-framework adapters (Hono, Next, Remix, itty-router) type their handlers, so such a server either crashes at import time or silently takes an undefined branch; dynamic `import()` of a built-in — the standard way to lazy-load http2/crypto — fails outright. A developer gets a runtime that claims nodejs24.x and does not behave like it.

  Fix: the web function build/launch path in the lambda-web service crate — the component that maps runtimeConfig.runtime to the interpreter and environment the revision's server process is started with must provide a real Node.js 24 execution environment (ESM dynamic import of node: built-ins and the global fetch/Request/Response/Headers bindings) for runtime "nodejs24.x", rather than an interpreter that only supports CommonJS require.

Traces: the three failing check ids listed under the two causes above.

## Evidence
Cause 1 — verbatim from the replay:
  AssertionError: the refusal's lambda-web-request-id header is 'c374324a-b31f-4057-bf6e-6852609c4072', expected 26 [A-Z0-9]
  AssertionError: the answer's lambda-web-request-id header is '1a83d723-0916-4007-8e28-59b45e5ee85f', expected 26 [A-Z0-9]
The checks assert re.fullmatch(r"[A-Z0-9]{26}", headers["lambda-web-request-id"]) on, respectively, the 403 a forged SigV4 signature is refused with and the 200 a correctly signed GET is served. The quoted ids are per-run values and are not themselves the requirement; the requirement is the 26-character uppercase-alphanumeric shape and that the same value appears in the page's "Request ID: " line. Both checks got past their positive controls, so the status, the refusal page text and the serving path are otherwise as recorded — the header value is the divergence.

Cause 2 — verbatim from the replay:
  AssertionError: the server reported {'required': 'hello', 'imported': 'failed:undefined', 'fetch': 'undefined', 'Request': 'undefined', 'Response': 'undefined', 'Headers': 'undefined'}, expected {'required': 'hello', 'imported': 'ok', 'fetch': 'function', 'Request': 'function', 'Response': 'function', 'Headers': 'function'}
The function's handler builds that report with require('greeting') (a CommonJS package bundled at node_modules/greeting in the zip), `(await import('node:http2')).connect` typeof-checked, and typeof fetch / Request / Response / Headers. 'failed:undefined' is the catch branch reporting err.code for the rejected dynamic import; 'undefined' for the four globals is typeof on an unbound identifier. The request itself was served 200 with a JSON body, so the endpoint plane works — the execution environment does not.

## Steps to Reproduce
Cause 1:
1. CreateWebFunction with a nodejs HTTP server zip in a versioned S3 bucket and endpointConfig {endpointName: "guarded", endpointType: "HomeRegion", authType: "IamAuth"}; poll GetWebFunctionEndpoint until state == "Active" and read domainName.
2. Issue an HTTPS GET /probe to that domain signed with SigV4 for service "lambda-web"; observe 200 and read the lambda-web-request-id response header.
3. Repeat with the Authorization header's signature hex mutated (a forged signature); observe 403 and read the same header.
4. Observed in both: a hyphenated lower-case UUID. Expected in both: a 26-character value matching ^[A-Z0-9]{26}$, equal to the id printed in the response page's "Request ID: " line.

Cause 2:
1. Build a zip containing a server that reports require('greeting') (bundled at node_modules/greeting/{package.json,index.js}), the result of `await import('node:http2')`, and typeof fetch/Request/Response/Headers as JSON.
2. CreateWebFunction with revisionConfig.buildConfig.runtimeConfig.runtime = "nodejs24.x" and an IamAuth HomeRegion endpoint; poll until the endpoint is Active.
3. Signed HTTPS GET the endpoint domain.
4. Observed: {"required":"hello","imported":"failed:undefined","fetch":"undefined","Request":"undefined","Response":"undefined","Headers":"undefined"}. Expected: {"required":"hello","imported":"ok","fetch":"function","Request":"function","Response":"function","Headers":"function"}.
