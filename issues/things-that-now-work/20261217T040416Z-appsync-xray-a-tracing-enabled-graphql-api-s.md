Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appsync__xray.xray-enabled-api-records-caller-trace-with-resolver-subsegment
Issue-Key: appsync__xray.xray-enabled-api-records-caller-trace-with-resolver-subsegment|run#9|AssertionError|assert echoed == f"Root={root}", f"response trace header {echoed!r}, expected the sent root"
Issue-Finder-Service: com.amazonaws.xray#AWSXRay
Issue-Trace-Services: com.amazonaws.appsync#AWSDeepdishControlPlaneService com.amazonaws.xray#AWSXRay
Issue-Commit: c9cb1dd612a8898acebccefc8a3333dbbdf5a958

# appsync__xray: a tracing-enabled GraphQL API's response omits the X-Amzn-Trace-Id header echoing the caller's trace root

> _Note: this issue was identified against the code base at commit `c9cb1dd612a8898acebccefc8a3333dbbdf5a958`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GraphQL (AppSync data-plane POST /graphql)

## Description
Cause 1 of 1: an xrayEnabled AppSync GraphQL API answers a query that carries an upstream X-Amzn-Trace-Id request header without echoing the trace root back on the response.

AWS: recorded behavior only — the Smithy control-plane model (CreateGraphqlApi.xrayEnabled) says nothing about the data plane. The recording shows that when a POST to an API's GRAPHQL uri carries `X-Amzn-Trace-Id: Root=<root>;Sampled=1`, AppSync joins that trace and the HTTP response carries `X-Amzn-Trace-Id: Root=<root>` — the fixed text is the member name `Root=`, and `<root>` is the 1-<8 hex>-<24 hex> root taken verbatim from the request header. Reference the check cites: https://docs.aws.amazon.com/appsync/latest/devguide/x-ray-tracing.html

Emulator: the query itself is served correctly (HTTP 200, body {"data": {"greeting": "hello from a local resolver"}}), but the response carries no X-Amzn-Trace-Id header at all — the check reads None where the sent root was expected.

Why: a client (or a downstream collector) that reads the response's X-Amzn-Trace-Id to learn which trace served its request gets nothing, so it cannot correlate the call with the AppSync segment, and any caller that propagates the returned root onward loses the trace chain.

Fix: the AppSync data-plane GraphQL endpoint's response serializer — it must emit the X-Amzn-Trace-Id response header holding `Root=<root>` for the root it resolved the request under when the API has tracing enabled.

Traces: appsync__xray.xray-enabled-api-records-caller-trace-with-resolver-subsegment (the assertion at check line 104).

## Evidence
Expected: response header X-Amzn-Trace-Id == "Root=<root>" where <root> is the root sent on the request (fixed text "Root=", variable the request's root id).
Actual: AssertionError: response trace header None, expected the sent root. HTTP status 200 and the GraphQL body were both correct, so only the header is missing.

## Steps to Reproduce
1. CreateGraphqlApi(authenticationType=API_KEY, xrayEnabled=True); StartSchemaCreation with `type Query { greeting: String }`; CreateDataSource(type=NONE); CreateResolver for Query.greeting; CreateApiKey.
2. POST {"query": "{ greeting }"} to the API's uris.GRAPHQL with headers x-api-key and `X-Amzn-Trace-Id: Root=1-<8 hex>-<24 hex>;Sampled=1`.
3. Read the response headers: X-Amzn-Trace-Id is absent; AWS returns `Root=<the sent root>`.
