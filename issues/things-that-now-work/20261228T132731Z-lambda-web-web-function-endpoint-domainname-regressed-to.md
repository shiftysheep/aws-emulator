Issue-Source: trace-sweep-divergence
Issue-Trace: lambda-web-web-function-timestamps-are-rfc3339-strings
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lambda-web-web-function-timestamps-are-rfc3339-strings
Issue-Shape-Id: com.amazonaws.lambdaweb#LambdaWeb
Issue-Key: lambda-web|CreateWebFunction|2xx->2xx|$.endpoint.domainName
Issue-Finder-Service: com.amazonaws.lambdaweb#LambdaWeb
Issue-Trace-Services: com.amazonaws.lambdaweb#LambdaWeb
Issue-Commit: 828ec297093f83c93e4c484249a94c6234ea0655

# lambda-web web function endpoint domainName regressed to a bare host:port authority, violating DomainName's modelled pattern

> _Note: this issue was identified against the code base at commit `828ec297093f83c93e4c484249a94c6234ea0655`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateWebFunction

## Description
CreateWebFunction returns 202 with the correct response skeleton, but the `endpoint` block's required `domainName` member is serialized as the emulator's own loopback authority (`<ip>:<port>`) instead of a domain name. The value is not a DNS name at all: it carries a port, and its labels are numeric, so it cannot satisfy the member's modelled pattern.

Cause 1 of 1: `CreateWebFunctionResponse.endpoint.domainName` is a host:port authority rather than a DomainName.

  AWS: Smithy (services/service-com-amazonaws-lambdaweb-lambdaweb) — CreateWebFunction is PUT /2025-03-07/web-functions with HTTP 202; its output member `endpoint` targets com.amazonaws.lambdaweb#FunctionEndpointSummary, whose `domainName` is @required and targets com.amazonaws.lambdaweb#DomainName: string, @length(min 4, max 256), @pattern "^([a-z0-9-]+\\.)+[a-z]+$", documented as "The domain name of the endpoint." The pattern admits only dot-separated lowercase alphanumeric/hyphen labels ending in an all-alphabetic TLD label — it admits no colon, hence no port, and no all-numeric final label. In AWS the value is additionally the address the endpoint is reached on: a client resolves it and dials https://<domainName>/<path> to reach the revision's HTTP server. Recorded behavior only for the fixture's own assertion: the fixture asserts the SHAPE of this member, not any literal value.

  Emulator: the replay reports `$.endpoint.domainName: value_mismatch (expected '<shaped-not-asserted>', got '127.0.0.1:33805')` — the member is the emulator's data listener authority, i.e. an IPv4 address plus a colon plus a port. The fixed part of the defect is the FORM (`<ip>:<port>`); the particular address and port in the recording are per-run values and are not themselves the requirement. The HTTP status (202) and the rest of the response matched, so the divergence is confined to this member's value.

  Why: a client relying on AWS's behavior treats `domainName` as a DNS host. Any SDK or validator that enforces the modelled @pattern on the response rejects or fails to deserialize the endpoint summary outright. A client that follows the documented flow — CreateWebFunction, then dial https://<domainName>/<path> — builds a URL with a port embedded inside the host component (https://127.0.0.1:33805/path only works by accident of the authority happening to round-trip, and breaks entirely once the client appends a scheme-default port, normalizes the host, uses it as an SNI/Host header value, or stores it as a CNAME/alias target). Downstream resources that consume the published name as a DNS record cannot use it at all.

  Fix: the lambda-web endpoint serializer and the endpoint/listener state behind it — the value written into `domainName` wherever a FunctionEndpointSummary or GetWebFunctionEndpointResponse is emitted (CreateWebFunction's endpoint block, CreateWebFunctionEndpoint, GetWebFunctionEndpoint, UpdateWebFunctionEndpoint, ListWebFunctionEndpoints, plus regionalEndpoints) must be a DNS-form name satisfying DomainName's @pattern AND must be a host the emulator actually answers on, with any port needed to reach the local data plane carried outside this member (e.g. a per-resource listener the published host resolves to, or an alias of the published name onto one of the emulator's own hosts).

  Related open issue that does NOT cover this: 20261226T152814Z-lambda-web-logs-reopens-20261218t055222z-lambda-web-web-function-create-get.md is a BEHAVIORAL issue describing the OPPOSITE failure mode — a `*.lambda.localhost` name that satisfies the pattern but resolves to nothing the emulator serves. It carries no wire replay key, and this replay marked the step neither blocked nor owned. The value observed here is back to a host:port authority, so that issue's pointer does not exercise this step and closing it will not make this fixture pass. Both constraints must hold simultaneously: pattern-conformant AND served.

  Traces: lambda-web-web-function-timestamps-are-rfc3339-strings#task#6 (CreateWebFunction, 202/202, key $.endpoint.domainName).

## Evidence
Verbatim from the replay (trace_set_id simparity-wire-aws-v1, 61/62 steps passed, score 98.4%):

  service: lambda-web
  operation: CreateWebFunction
  verdict: mismatch
  expected_status: 202, actual_status: 202
  fixture_id: lambda-web-web-function-timestamps-are-rfc3339-strings
  step_key: task#6
  detail: $.endpoint.domainName: value_mismatch (expected '<shaped-not-asserted>', got '127.0.0.1:33805')
  divergence_key: service=lambda-web|CreateWebFunction|status=202->202|keys=$.endpoint.domainName
  affected: lambda-web-web-function-timestamps-are-rfc3339-strings#task#6
  stub_path: (empty), owned_by: (empty)

Expected: `endpoint.domainName` is a value of com.amazonaws.lambdaweb#DomainName — @length(4,256), @pattern ^([a-z0-9-]+\.)+[a-z]+$ — and the host the endpoint is served on. The fixture asserts the shape, not a literal ('<shaped-not-asserted>').
Actual: `127.0.0.1:33805`, a host:port authority. It fails the pattern on two counts: the ':' and port are not permitted characters, and the final label ('1:33805'/'1') is not an all-alphabetic TLD label.

Model evidence: com.amazonaws.lambdaweb#DomainName = string @length(min 4, max 256) @pattern("^([a-z0-9-]+\\.)+[a-z]+$"); FunctionEndpointSummary.domainName @required -> DomainName ("The domain name of the endpoint."); CreateWebFunction http {method: PUT, uri: /2025-03-07/web-functions, code: 202}, output member `endpoint` -> FunctionEndpointSummary.

The IP literal and the port number (33805) are per-run values; the requirement is the FORM of the member (a pattern-conformant DNS name) and that the name be an address the emulator answers on.

## Steps to Reproduce
1. git_clone() and boot the emulator built from the checkout.
2. Replay fixture `lambda-web-web-function-timestamps-are-rfc3339-strings`, step `task#6` — or issue the equivalent call directly:
   PUT /2025-03-07/web-functions with a body carrying `functionName`, a `revisionConfig` and an `endpointConfig` (endpointName, endpointType, authType).
3. Observe the response is 202 with the expected member set.
4. Inspect `$.endpoint.domainName` in the response body: it is the emulator's own data-listener authority, `<ip>:<port>` (e.g. 127.0.0.1:33805).
5. Validate that value against com.amazonaws.lambdaweb#DomainName's @pattern ^([a-z0-9-]+\.)+[a-z]+$ — it does not match.
6. Expected (AWS): a pattern-conformant DNS-form domain name that is also the address the endpoint is reached on, so that https://<domainName>/<path> resolves to and is answered by the revision's HTTP server; any port needed locally is carried outside this member.
