Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda-web__logs.web-function-console-output-lands-in-its-centralized-and-local-log-groups lambda-web__logs.web-function-server-that-throws-at-startup-is-refused-and-logs-its-error-beside-a-serving-twin
Issue-Key: lambda-web__logs.web-function-console-output-lands-in-its-centralized-and-local-log-groups|run#28|PublishedUrlRejected|url = ctx.endpoint_url(endpoint["domainName"]) + "/hello"
Issue-Key: lambda-web__logs.web-function-server-that-throws-at-startup-is-refused-and-logs-its-error-beside-a-serving-twin|run#27|PublishedUrlRejected|domains[fn] = ctx.endpoint_url(endpoint["domainName"]) + "/start"
Issue-Finder-Service: com.amazonaws.lambdaweb#LambdaWeb
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.lambdaweb#LambdaWeb
Issue-Commit: 78259c51607ac82766bb27d9df56f1bd61b1566e

# lambda-web__logs: web-function console output and startup-failure logging are unobservable because the endpoint is published on an unroutable domainName

> _Note: this issue was identified against the code base at commit `78259c51607ac82766bb27d9df56f1bd61b1566e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateWebFunction

## Description
Cause 1 of 1 — the web function's endpoint is published on a host the emulator does not serve, so no request ever reaches the function and nothing is logged.
AWS: after CreateWebFunction the endpoint's domainName serves the function's HTTP server; a request that makes the handler write to stdout/stderr lands as log events in both the centralized and the function-local CloudWatch Logs log groups, and a server that throws at startup makes the endpoint refuse requests while its error is logged beside a healthy twin (recorded behavior only; Smithy: LoggingConfig.logGroup defaults to '/aws/lambda/web/{functionName}').
Emulator: endpoint.domainName is a synthetic label '<32-hex>.lambda-web.<region>.localhost' (e.g. 'https://9926ff9eec7f368be96330e53ce7b8db.lambda-web.us-west-2.localhost'), which is not one of the emulator's own hosts and resolves nowhere, so the replay is refused before any request is sent: 'endpoint_url was given https://<hash>.lambda-web.<region>.localhost (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:<port>/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener'.
Why: a client cannot invoke a deployed web function, and therefore never sees the console output or startup-failure diagnostics AWS writes to its log groups — both the data plane and its logging pipeline are unobservable.
Fix: the endpoint publisher/serializer that fills endpoint.domainName must announce a host:port the emulator listens on, and the data-plane listener must serve the function so its stdout/stderr reaches the configured log groups. Same root cause as the lambda-web issue filed in this sweep; filed separately because it belongs to a different service heading.
Traces: lambda-web__logs.web-function-console-output-lands-in-its-centralized-and-local-log-groups, lambda-web__logs.web-function-server-that-throws-at-startup-is-refused-and-logs-its-error-beside-a-serving-twin.

## Evidence
Expected: an HTTPS request to endpoint.domainName reaches the handler, whose console output appears as events in the centralized and local log groups; a server that throws at startup causes the endpoint to refuse requests and logs its error.
Actual: simparity.published.PublishedUrlRejected — "endpoint_url was given https://9926ff9eec7f368be96330e53ce7b8db.lambda-web.us-west-2.localhost (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:37759/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener". The hex label and port vary per run; the defect is the published name not being an address the emulator serves.

## Steps to Reproduce
1. Clone the repo and run the behavioral suite (simparity-behavioral-aws-v1).
2. CreateWebFunction with a Node.js app that writes to console.log, with revisionConfig.serviceConfig.telemetryConfig.loggingConfig pointing at a centralized log group.
3. Wait for the revision to reach Active and read endpoint.domainName.
4. Send an HTTPS GET to that domainName — the host does not resolve to the emulator, so no invocation happens and no log events are written to either log group.
5. Repeat with a server that throws at startup beside a healthy twin: the refusal and its logged error are equally unobservable.
