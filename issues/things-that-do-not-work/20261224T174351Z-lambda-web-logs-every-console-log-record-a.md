Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda-web__logs.web-function-console-output-lands-in-its-centralized-and-local-log-groups lambda-web__logs.web-function-server-that-throws-at-startup-is-refused-and-logs-its-error-beside-a-serving-twin
Issue-Key: lambda-web__logs.web-function-console-output-lands-in-its-centralized-and-local-log-groups|run#35|AssertionError|assert event == expected, f"{name}: log event {event!r}, expected {expected!r}"
Issue-Key: lambda-web__logs.web-function-server-that-throws-at-startup-is-refused-and-logs-its-error-beside-a-serving-twin|_poll#38|AssertionError|raise AssertionError(f"{what}: not reached in time; last value {value!r}")
Issue-Finder-Service: com.amazonaws.lambdaweb#LambdaWeb
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.lambdaweb#LambdaWeb
Issue-Commit: 51442d0ab52c84b7c00b2b9d8671765594155287

# lambda-web__logs: every console log record a web function writes to its CloudWatch Logs groups omits the `region` field

> _Note: this issue was identified against the code base at commit `51442d0ab52c84b7c00b2b9d8671765594155287`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateWebFunction

## Description
Cause 1 of 1: the structured log records the lambda-web execution environment writes for a web function's console output are missing the `region` field, so no application log line in either the centralized group (/aws/lambda/web/<functionName>) or the local group (/aws/lambda/web/<functionName>.local) matches the record AWS emits. Failing checks: lambda-web__logs.web-function-console-output-lands-in-its-centralized-and-local-log-groups, lambda-web__logs.web-function-server-that-throws-at-startup-is-refused-and-logs-its-error-beside-a-serving-twin.

  AWS: the log-record schema is not in the API model — Smithy (services/service-com-amazonaws-lambdaweb-lambdaweb) models only the control plane (CreateWebFunction PUT /2025-03-07/web-functions, revisionConfig.serviceConfig.environmentVariables; GetWebFunctionEndpoint GET /2025-03-07/web-functions/{functionName}/endpoints/{endpointName} with required endpointName and domainName) and says nothing about log emission, so this is recorded behavior only. The recording shows that each line a web function's server writes to stdout/stderr lands in BOTH of the function's log groups as one JSON record carrying, at minimum: `timestamp` (ISO 8601 UTC to milliseconds), `level` ("INFO" for stdout, "ERROR" for a runtime/init error), `message` (the application text) and `region` — the AWS region the environment runs in, i.e. the same region value the caller's client is configured with. A line written while serving a request additionally carries `requestId` and `endpointName`. The region value itself is environment-specific and is not part of the requirement; the presence of the member and the fact that it is the running region are.

  Emulator: the record carries only `timestamp`, `level` and `message` — `region` is absent. Replay of the first check, after both groups were listed and the boot line arrived, got log event {'level': 'INFO', 'message': '<marker> boot'} where AWS produces {'level': 'INFO', 'message': '<marker> boot', 'region': '<the client's region>'} (the marker text is a per-run value supplied through revisionConfig.serviceConfig.environmentVariables; the member set is the requirement). The second check never saw a record equal to its expected boot line at all for the same reason and exhausted its log-wait budget with last value [{'level': 'INFO', 'message': '<marker> boot'}].

  Why: a client reading its function's logs loses the field that tells it which region produced the line. A multi-region web function (endpointType HomeRegion plus replicated regions, where GetWebFunctionEndpoint reports a `regions` list and `regionalEndpoints` map) writes to log groups whose records are indistinguishable per region, so any consumer that filters, routes, or groups records by `region` — a Logs Insights query `filter region = "..."`, a metric filter on the JSON member, a log-shipping pipeline that tags events by origin — silently matches nothing and drops or mis-attributes every event. Code asserting on the record shape fails even though the message text is correct.

  Fix: the lambda-web log-emission component in the lambda-web service crate — the execution environment's console-capture/log-pump that formats a captured stdout/stderr line into the JSON record and puts it to the function's centralized and local log groups. It must include the running region in every application record (and keep it alongside `requestId`/`endpointName` on request-scoped lines), not just timestamp/level/message. The other open lambda-web issues (20261217T010742Z-lambda-web-2-net-new-causes-the-endpoint.md — request-id shape and the nodejs24.x runtime environment; 20261218T055222Z-lambda-web-web-function-create-get-list-responses.md — control-plane response fields) cover different components and do not cover the log-record shape.

  Traces: lambda-web__logs.web-function-console-output-lands-in-its-centralized-and-local-log-groups (assertion on the boot record in the centralized group), lambda-web__logs.web-function-server-that-throws-at-startup-is-refused-and-logs-its-error-beside-a-serving-twin (poll for the application lines in the serving twin's centralized group).

## Evidence
Verbatim from the replay:

  AssertionError: /aws/lambda/web/<function>: log event {'level': 'INFO', 'message': 'mark-fea15261a992 boot'}, expected {'level': 'INFO', 'message': 'mark-fea15261a992 boot', 'region': 'us-west-2'}

  AssertionError: the application lines reaching /aws/lambda/web/<function>: not reached in time; last value [{'level': 'INFO', 'message': 'mark-ab4019eb9bfb boot'}]

The marker strings, the generated function names and 'us-west-2' are per-run values (the marker comes from the revision's environmentVariables, the region from the runner's client); the requirement is that the record carry a `region` member holding the running region. Both checks reached these assertions only after their positive controls passed — both log groups were created and listed, and the application text arrived in both groups — so the delivery path works and the record's member set is the divergence. The second check never reaches its platform.initReport assertions because the application-line poll never settles.

## Steps to Reproduce
1. Create an IAM role that lambda.amazonaws.com can assume with logs:CreateLogGroup/CreateLogStream/PutLogEvents on /aws/lambda/web/<fn>:* and /aws/lambda/web/<fn>.local:*.
2. Put a nodejs zip in a versioned S3 bucket whose index.js does `console.log(process.env.LOG_MARKER + ' boot')` and then listens on AWS_LAMBDA_HTTP_ENDPOINT, answering 200.
3. CreateWebFunction with revisionConfig.buildConfig.runtimeConfig.runtime = "nodejs24.x", the s3Object code config, serviceConfig.executionRoleArn = that role and environmentVariables {LOG_MARKER: <marker>}, and endpointConfig {endpointName: "site", endpointType: "HomeRegion", authType: "IamAuth"}.
4. Poll GetWebFunctionEndpoint until state == "Active"; signed-GET https://<domainName>/hello and observe 200.
5. Wait for both /aws/lambda/web/<fn> and /aws/lambda/web/<fn>.local to be listed, then FilterLogEvents for the marker in each group and JSON-parse each message.
6. Observed: {"timestamp": "...", "level": "INFO", "message": "<marker> boot"}. Expected: the same record plus "region": "<the region the function runs in>" (and, for the line logged while serving /hello, "requestId" and "endpointName" as well).
