Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda-web__logs.web-function-server-that-throws-at-startup-is-refused-and-logs-its-error-beside-a-serving-twin
Issue-Key: lambda-web__logs.web-function-server-that-throws-at-startup-is-refused-and-logs-its-error-beside-a-serving-twin|_poll#30|AssertionError|raise AssertionError(f"{what}: not reached in time; last value {value!r}")
Issue-Finder-Service: com.amazonaws.lambdaweb#LambdaWeb
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.lambdaweb#LambdaWeb
Issue-Commit: e169566162958e238ccf4b2e1c5e5974a08d8355

# lambda-web__logs: a web function whose server throws before it listens is never reported as an init failure — the endpoint answers a generic plain-text 502 with no lambda-web-error-type header, and no Application.InitCodeError log line or failed platform.initReport is written

> _Note: this issue was identified against the code base at commit `e169566162958e238ccf4b2e1c5e5974a08d8355`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetWebFunctionEndpoint

## Description
Cause 1 of 1: when a web function revision's server process throws during startup (before it binds its port), the emulator reports it as an unattributed gateway failure instead of a Lambda-Web init failure, so neither the HTTP answer nor the log groups identify the cause. Failing check: lambda-web__logs.web-function-server-that-throws-at-startup-is-refused-and-logs-its-error-beside-a-serving-twin.

AWS: the endpoint data plane published by GetWebFunctionEndpointResponse$domainName is not modelled, so this is recorded behavior only. The recording shows that a revision whose code throws at load reaches an Active endpoint (the control twin in the same check, identical code except for the throw, is served normally), and a signed request to the throwing function's domain is answered:
  HTTP 502,
  response header lambda-web-error-type: Application.InitCodeError,
  body, content-type text/html, whose FIXED text is exactly
    <!DOCTYPE html>\n<html>\n<head>\n    <title>HTTP Error 502</title>\n</head>\n<body>\n    <h1>502 Bad Gateway</h1>\n    <p>Request failed due to an application error.</p>\n    <p>Request ID: {request-id}</p>\n</body>\n</html>
  whose only VARIABLE part, {request-id}, is that response's own lambda-web-request-id header value (a per-response value; no recorded id is part of the requirement).
And both of the function's log groups — /aws/lambda/web/<functionName> and /aws/lambda/web/<functionName>.local — receive the application's own stdout line plus an ERROR record whose message is "Application.InitCodeError: could not load customer code: <the thrown error's message>" (fixed prefix "Application.InitCodeError: could not load customer code: ", variable tail = the message the customer code threw), and a platform.initReport event for that revisionId whose outcome is {"status": "failure", "errorType": "Application.InitCodeError"} (the serving twin's is {"status": "success"}).

Emulator: the throwing function's endpoint answers
  HTTP 502, content-type text/plain; charset=utf-8, body "The web function did not produce a response.\n",
with NO lambda-web-error-type response header at all. The answer therefore never names an error type, so a client cannot tell an init failure from any other upstream failure, and the check's poll — which reads until a 200 or an answer carrying lambda-web-error-type — never sees a terminal answer and is killed by its deadline with that response as its last value. Because the request never resolves to an init failure, none of the init-failure observability is reached either: the ERROR "Application.InitCodeError: could not load customer code: ..." line and the failure platform.initReport in /aws/lambda/web/<fn> and /aws/lambda/web/<fn>.local are unverified and, on the evidence of the unattributed 502, not produced.

Why: the single most common deployment failure — code that throws at import/startup — is undiagnosable against the emulator. A client gets a generic 502 with no error type, so it cannot distinguish "your code failed to load" from a cold-start timeout or a crash mid-request, and its log-based alarms on Application.InitCodeError / a failed platform.initReport never fire. The identical 502 shape is also what an operator's runbook keys on, so the operator is sent looking at the wrong layer.

Fix: the init/startup failure path of the lambda-web endpoint data plane in the lambda-web service crate — the component that supervises a revision's server process must detect a process that exits or throws before it binds, classify it as Application.InitCodeError, and have the endpoint answer 502 with the lambda-web-error-type header and the HTML error page built from that response's request id (instead of the generic "The web function did not produce a response." plain-text body), and the same classification must drive the log writer that emits the ERROR "could not load customer code" record and the platform.initReport event into both the centralized and .local log groups. Note: once the answer carries lambda-web-error-type, this check next asserts the lambda-web-request-id header shape; that cause is filed separately as the lambda-web request-id issue from this same sweep and is not re-filed here.

Traces: lambda-web__logs.web-function-server-that-throws-at-startup-is-refused-and-logs-its-error-beside-a-serving-twin.

## Evidence
Expected (AWS, recorded): a signed GET of the throwing function's endpoint answers
  (502, lambda-web-error-type: "Application.InitCodeError", body = the HTTP Error 502 HTML page with this response's request id in its "Request ID: " line),
and each of /aws/lambda/web/<fn> and /aws/lambda/web/<fn>.local holds exactly the application lines [{"level":"INFO","message":"<marker> boot"}, {"level":"ERROR","message":"Application.InitCodeError: could not load customer code: <marker> refused to start"}] plus a platform.initReport for the revision with {"status":"failure","errorType":"Application.InitCodeError"}; the serving twin's groups hold only the boot line and a {"status":"success"} initReport.

Actual (emulator), verbatim from the replay:
  AssertionError: the throwing function's endpoint answering: not reached in time; last value (502, {'content-type': 'text/plain; charset=utf-8', 'content-length': '45', 'lambda-web-request-id': '0cf28cc4-333b-4436-a3b0-9ce30a127c17', 'connection': 'close', 'date': 'Thu, 17 Dec 2026 01:01:37 GMT'}, 'The web function did not produce a response.\n')
The status (502) is right; the divergences are the absent lambda-web-error-type: Application.InitCodeError header and the body, which is the emulator-authored plain-text sentence "The web function did not produce a response.\n" instead of the HTML error page. The content-length, date and request-id in that header map are per-run values and are not part of the requirement. The check's positive control passed — the serving twin answered 200 "up /start" — so the failure is specific to the startup-throw path.

## Steps to Reproduce
1. Create two web functions from zips that differ only in one line: both log `<marker> boot` to stdout, one then starts an HTTP server on AWS_LAMBDA_HTTP_ENDPOINT, the other `throw new Error(marker + ' refused to start')` before listening. Use revisionConfig.buildConfig.runtimeConfig.runtime "nodejs24.x", serviceConfig.environmentVariables {LOG_MARKER: <marker>}, and endpointConfig {endpointName: "site", endpointType: "HomeRegion", authType: "IamAuth"}.
2. Poll GetWebFunctionEndpoint for both until state is terminal; both reach Active.
3. Signed HTTPS GET /start on the serving twin's domain — 200 "up /start" (control).
4. Signed HTTPS GET /start on the throwing function's domain.
5. Observed: 502, content-type text/plain; charset=utf-8, body "The web function did not produce a response.\n", no lambda-web-error-type header. Expected: 502 with lambda-web-error-type: Application.InitCodeError and the HTML "HTTP Error 502 / Request failed due to an application error. / Request ID: <this response's lambda-web-request-id>" page.
6. logs: FilterLogEvents on /aws/lambda/web/<throwing-fn> and /aws/lambda/web/<throwing-fn>.local. Expected the INFO boot line, an ERROR "Application.InitCodeError: could not load customer code: <marker> refused to start", and a platform.initReport for that revisionId with {"status":"failure","errorType":"Application.InitCodeError"}; the emulator never classifies the start as an init failure, so these are absent.
