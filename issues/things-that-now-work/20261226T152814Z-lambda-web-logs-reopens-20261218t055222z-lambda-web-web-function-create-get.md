Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda-web__logs.web-function-console-output-lands-in-its-centralized-and-local-log-groups lambda-web__logs.web-function-server-that-throws-at-startup-is-refused-and-logs-its-error-beside-a-serving-twin
Issue-Key: lambda-web__logs.web-function-console-output-lands-in-its-centralized-and-local-log-groups|run#28|PublishedUrlRejected|url = ctx.endpoint_url(endpoint["domainName"]) + "/hello"
Issue-Key: lambda-web__logs.web-function-server-that-throws-at-startup-is-refused-and-logs-its-error-beside-a-serving-twin|run#27|PublishedUrlRejected|domains[fn] = ctx.endpoint_url(endpoint["domainName"]) + "/start"
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.lambdaweb#LambdaWeb
Issue-Commit: f2daa9206387f5d1426ee3fe21060bbb4a3d6432

# REOPENS 20261218T055222Z-lambda-web-web-function-create-get-list-responses.md: the endpoint domainName is now a DNS-shaped `*.lambda.localhost` host the emulator does not serve, so every data-plane call to a web function endpoint is refused (1 cause)

> _Note: this issue was identified against the code base at commit `f2daa9206387f5d1426ee3fe21060bbb4a3d6432`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetWebFunctionEndpoint

## Description
REOPENS 20261218T055222Z-lambda-web-web-function-create-get-list-responses.md: its fix left the call refused.

That issue's Cause 4 of 4 required the web function endpoint's `domainName` to stop being a `host:port` authority and to become a DNS-style name matching the modelled pattern, explicitly noting that any port needed to reach the local data plane must be carried "outside this member". The member is now DNS-shaped, but the name it publishes resolves to nothing the emulator listens on, so the endpoint's data plane went from reachable-but-wrongly-shaped to correctly-shaped-but-unreachable. Both lambda-web__logs checks now stop before they ever reach the data plane.

Cause 1 of 1: the published web-function endpoint domainName names a host that is not one of the emulator's own hosts, so no customer of the emulator can dial the endpoint.
Failing checks: lambda-web__logs.web-function-console-output-lands-in-its-centralized-and-local-log-groups, lambda-web__logs.web-function-server-that-throws-at-startup-is-refused-and-logs-its-error-beside-a-serving-twin.

  AWS: Smithy (services/service-com-amazonaws-lambdaweb-lambdaweb) — GetWebFunctionEndpointResponse.domainName and FunctionEndpointSummary.domainName are both @required and target com.amazonaws.lambdaweb#DomainName, a string with @length 4..256 and @pattern "^([a-z0-9-]+\\.)+[a-z]+$", documented as "The domain name assigned to the endpoint." GetWebFunctionEndpointResponse also carries @required `state` (EndpointState) and `regionalEndpoints`. The model states the FORM of the member; the recorded behavior is what makes it meaningful: the domain name AWS assigns to an Active endpoint is the address a client actually dials — an HTTPS request to https://<domainName>/<path> reaches the revision's HTTP server and is answered by it (200 for a serving revision, 502 with the Application.InitCodeError error page for one that throws before it listens). Both members are, in AWS, an address the caller can resolve and connect to.

  Emulator: the emulator publishes a domain name of the form `<endpointName>.<functionName>.<region>.lambda.localhost`. It matches the modelled pattern, but the emulator serves no listener on that host, and it announces an address other than the one it is reached on — the emulator's own host/port is a loopback address with a port. Every attempt to use the published value is refused before a byte is sent:
    simparity.published.PublishedUrlRejected: endpoint_url was given https://site.<function-name>.<region>.lambda.localhost (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:<port>/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener
  The host label, the generated function name, the region and the port are per-run values; the defect is that the announced host is not a host the emulator answers on and is not mapped to one.

  Why: the endpoint domainName is the only address a client is given for a web function's data plane. A client that follows the documented flow — CreateWebFunction, poll GetWebFunctionEndpoint until state == Active, then GET/POST https://<domainName>/<path> — gets a connection/name-resolution failure instead of the revision's response. Nothing downstream of the request can be exercised either: no 200 from a serving revision, no 502 Application.InitCodeError page for a revision that throws at startup, no lambda-web-request-id header, and none of the request-scoped console output that would otherwise be delivered to /aws/lambda/web/<functionName> and /aws/lambda/web/<functionName>.local. The whole lambda-web data plane is unusable even though the control plane answers correctly.

  Fix: the lambda-web endpoint serializer together with the endpoint/listener state that backs it — the value written into domainName (in GetWebFunctionEndpoint, CreateWebFunction's endpoint block, CreateWebFunctionEndpoint, UpdateWebFunctionEndpoint and ListWebFunctionEndpoints, plus regionalEndpoints) must be a host the emulator actually answers on, either by binding/aliasing the DNS-shaped name to the emulator's own host or by publishing one of the emulator's own hosts, while still satisfying DomainName's @pattern. Carry any port needed to reach the local data plane the way the earlier fix was asked to: outside the member, or on a per-resource listener the published host resolves to.

  Related open issue that does NOT cover this: 20261224T174351Z-lambda-web-logs-every-console-log-record-a.md lists the same two check ids but keys on the log-record member set (a missing `region` field) reached after a successful data-plane request; the suite did not mark either check OWNED by it, because both now fail earlier, on the published endpoint URL, and never reach a log assertion at all. Closing that issue will not make these checks pass.

  Traces: lambda-web__logs.web-function-console-output-lands-in-its-centralized-and-local-log-groups (fails at the endpoint_url it builds from the Active endpoint's domainName, before any request), lambda-web__logs.web-function-server-that-throws-at-startup-is-refused-and-logs-its-error-beside-a-serving-twin (same, on the serving twin's endpoint).

## Evidence
Verbatim from the replay, both checks under `### lambda-web__logs`:

[mismatch] lambda-web__logs.web-function-console-output-lands-in-its-centralized-and-local-log-groups
  File "context.py", line 740, in endpoint_route
    return self._published_target(url, "endpoint_url"), {}
  File "context.py", line 756, in _published_target
    raise PublishedUrlRejected(f"{message}: {problem[1]}", problem[0], value_class(value))
  simparity.published.PublishedUrlRejected: endpoint_url was given https://site.sim2real-xsvc-lwlog-fn-a73df6161113.us-west-2.lambda.localhost (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:46763/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener

[mismatch] lambda-web__logs.web-function-server-that-throws-at-startup-is-refused-and-logs-its-error-beside-a-serving-twin
  simparity.published.PublishedUrlRejected: endpoint_url was given https://site.sim2real-xsvc-lwboot-ok-d43ca0666b3c.us-west-2.lambda.localhost (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:46279/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener

The generated function names (sim2real-xsvc-lwlog-fn-..., sim2real-xsvc-lwboot-ok-...), the region label and the loopback ports (46763, 46279) are per-run values. The requirement is that the host published in domainName be one the emulator answers on. Both checks had already created the function, attached the "site" endpoint and read it back Active — the control plane answered — so the divergence is confined to the address that read-back publishes.

Model evidence: com.amazonaws.lambdaweb#DomainName = string @length(4,256) @pattern("^([a-z0-9-]+\\.)+[a-z]+$"); GetWebFunctionEndpointResponse.domainName @required -> DomainName ("The domain name assigned to the endpoint."); FunctionEndpointSummary.domainName @required -> DomainName ("The domain name of the endpoint.").

Prior claim: 20261218T055222Z-lambda-web-web-function-create-get-list-responses.md, Cause 4 of 4, recorded `$.endpoint.domainName: expected a DomainName matching ^([a-z0-9-]+\\.)+[a-z]+$ (shape asserted), got '127.0.0.1:43179'` and asked for "a DNS-style domain name matching the modelled pattern" with the port "carried ... outside this member". The pattern is now satisfied and the address is no longer dialable.

## Steps to Reproduce
1. git_clone() and boot the emulator built from the checkout.
2. Create an IAM role lambda.amazonaws.com can assume with logs:CreateLogGroup/CreateLogStream/PutLogEvents on /aws/lambda/web/<fn>:* and /aws/lambda/web/<fn>.local:*.
3. Put a nodejs zip in a versioned S3 bucket whose index.js does `console.log(process.env.LOG_MARKER + ' boot')` and then listens on AWS_LAMBDA_HTTP_ENDPOINT, answering 200.
4. CreateWebFunction with revisionConfig.buildConfig.runtimeConfig.runtime = "nodejs24.x", the s3Object code config, serviceConfig.executionRoleArn = that role and environmentVariables {LOG_MARKER: <marker>}, and endpointConfig {endpointName: "site", endpointType: "HomeRegion", authType: "IamAuth"}.
5. Poll GetWebFunctionEndpoint(functionName, endpointName="site") until state == "Active" and read `domainName`.
6. Observe the value is <endpointName>.<functionName>.<region>.lambda.localhost. Try to dial https://<domainName>/hello (SigV4-signed for IamAuth): the host is not one the emulator serves, so the request never reaches the emulator — the harness refuses the published URL outright, naming the emulator's own loopback host:port as the only reachable address.
7. Expected (AWS): the published domainName is the address the endpoint is reached on — the signed GET is answered by the revision's HTTP server (200 for a serving revision; 502 with the Application.InitCodeError page and a lambda-web-request-id header for a revision that throws before it listens).
