Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__lambda__logs__sts.url-sourceip-from-tcp-connection-not-client-x-forwarded-for
Issue-Key: iam__lambda__logs__sts.url-sourceip-from-tcp-connection-not-client-x-forwarded-for|_create_url#4|AssertionError|assert not (p := ctx.published_url_mismatch(cfg["FunctionUrl"])), p
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.lambda#AWSGirApiService com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: 854e795800d59204974f83fe0339ca1339833c9d

# iam__lambda__logs__sts: REOPENS — CreateFunctionUrlConfig again publishes a <url-id>.lambda-url.<region>.localhost:<port> FunctionUrl the emulator does not serve, so no function URL can be invoked

> _Note: this issue was identified against the code base at commit `854e795800d59204974f83fe0339ca1339833c9d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateFunctionUrlConfig

## Description
REOPENS 20261205T180910Z-iam-lambda-logs-sts-the-functionurl-published-by.md: its fix left the published function URL on a host the emulator does not answer on, so every function-URL scenario under this service heading is still unreachable. The same defect is tracked for a different service heading by the open issue 20261221T182558Z-cloudfront-lambda-reopens-the-published-lambda-functionurl-again.md; the failing check here is not marked OWNED by it.

Cause 1 of 1 — the FunctionUrl member names a host the emulator does not serve.
AWS: Smithy com.amazonaws.lambda#CreateFunctionUrlConfig returns 201 with FunctionUrl required, @length min 40 max 100; it is an https URL of the form https://<url-id>.lambda-url.<region>.on.aws/ whose host is a per-resource address the service ANSWERS on — a client resolves that host, connects to it and invokes the function over it (the URL is the function's only data-plane address). The requirement is the address FORM plus the invariant that the published address is one the server is reachable on; the concrete host, port and url-id legitimately differ per environment.
Emulator: publishes a URL of the AWS-shaped form but on a host it does not serve — the host's labels name a '.localhost' domain and a port that is not one of the emulator's own listeners, so connecting to the published address fails and nothing can ever be invoked through it. A customer of the emulator can only reach it at its own listener address (or at a per-resource listener the emulator actually binds). The emulator therefore ANNOUNCES an address other than the one it is reached on.
Why: every function-URL behavior is unobservable — invocation, the AuthType gate, the requestContext the function receives (here: that sourceIp is the TCP peer of the connection and not the client's X-Forwarded-For), CORS, and anything downstream (CloudFront/API Gateway origins pointed at a function URL). A client that parses the url id or region out of the host, or that connects to it at all, fails at the first connect.
Fix: the function-URL address construction shared by the CreateFunctionUrlConfig/GetFunctionUrlConfig/UpdateFunctionUrlConfig handlers in the lambda crate, together with the listener/routing that must actually accept requests on whatever per-resource host it publishes (either bind that host, or publish an address on a served listener).
Traces: iam__lambda__logs__sts.url-sourceip-from-tcp-connection-not-client-x-forwarded-for.

## Evidence
Behavioral replay (simparity-behavioral-aws-v1) against this checkout, service heading `iam__lambda__logs__sts`.

iam__lambda__logs__sts.url-sourceip-from-tcp-connection-not-client-x-forwarded-for [mismatch]:
AssertionError: the emulator published https://74463ed9e23c410db70456d9f495bb11.lambda-url.us-west-2.localhost:44549/: its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:36159/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener
(the url-id, the port numbers and the region in that string are this run's values; the divergence is that the published host is not served)

The check never gets past _create_url(), so the behavior it exists to grade — that the function's requestContext.http.sourceIp is the address of the TCP connection and NOT a client-supplied X-Forwarded-For header — is entirely unobservable.
Expected (AWS): the published FunctionUrl is an address a client can connect to and invoke the function on.

## Steps to Reproduce
1. Boot the emulator from this checkout. CreateFunction (python3.12) and CreateFunctionUrlConfig with AuthType NONE.
2. Read FunctionUrl from the response: observed https://<url-id>.lambda-url.<region>.localhost:<port>/ — a host/port the emulator does not listen on.
3. Connect to that URL (HTTP GET). Observed: the address is not served; AWS serves the function there.
4. Re-replay the check id in trace_ids.
