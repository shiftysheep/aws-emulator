Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__lambda__logs.access-log-error-context-fields-on-gateway-refusals
Issue-Key: apigateway__lambda__logs.access-log-error-context-fields-on-gateway-refusals|run#32|AssertionError|assert lines == want_lines, f"the access log lines read {lines!r}"
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: cdbd9ca9281abf719ce2c7cff156083b5a742b08

# apigateway__lambda__logs: 2 causes — access-log $context.error.responseType and $context.authorizer.error are never populated on gateway refusals, and $context.resourcePath for an unmatched request is not the stage-prefixed path

> _Note: this issue was identified against the code base at commit `cdbd9ca9281abf719ce2c7cff156083b5a742b08`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateStage

## Description
Two root causes in how the emulator renders a stage access-log format on gateway refusals. The HTTP answers themselves are correct here — the check's want_answers assertion (403/429/500/502 with their bodies and x-amzn-ErrorType headers) passed — so the divergence is confined to the $context variables written to the log line.

Cause 1 of 2: $context.error.responseType and $context.authorizer.error are substituted as '-' (unset) for every gateway refusal, instead of the refusal's gateway-response type and the authorizer's error text.
AWS: Smithy: the response-type vocabulary is modeled — GatewayResponseType is an enum whose values include MISSING_AUTHENTICATION_TOKEN, THROTTLED, AUTHORIZER_FAILURE and DEFAULT_5XX; AccessLogSettings.format is documented as 'A single line format of the access logs of data, as specified by selected $context variables. The format must include at least $context.requestId.' The per-variable values are recorded behavior only. The recording shows that for a format containing "type":"$context.error.responseType" and "authorizerError":"$context.authorizer.error", AWS writes: MISSING_AUTHENTICATION_TOKEN for a 403 on an unmatched path; THROTTLED for a 429 from a method-level rate/burst limit of 0; AUTHORIZER_FAILURE for a 500 whose TOKEN authorizer function raised, together with authorizerError 'Execution failed due to an authorizer error' (fixed text); and DEFAULT_5XX for a 502 from an AWS_PROXY reply whose body is not a string. The responseType is always the GatewayResponseType name of the refusal that was served, and it is '-' only where no gateway response was used (the 200 leg).
Emulator: every one of those lines carries "type":"-", and the authorizer line additionally carries "authorizerError":"-". Replay output shows the lines read: missing -> {'resource': '/nope', 'status': '403', 'type': '-', 'message': 'Missing Authentication Token', ...}; throttled -> {'resource': '/limited', 'status': '429', 'type': '-', 'message': 'Too Many Requests', ...}; authorizer -> {'resource': '/guarded', 'status': '500', 'type': '-', 'message': '-', 'authorizerError': '-', ...}; malformed -> {'resource': '/broken', 'status': '502', 'type': '-', 'message': 'Internal server error', ...}. $context.error.message and $context.status are populated correctly, so the context map exists — only the responseType and authorizer.error members are never filled.
Why: $context.error.responseType is the field operators classify refusals by: dashboards, metric filters and alarms built on it see every 4xx/5xx as the same unclassified '-', so a throttle, an unmatched path, an authorizer failure and a backend 502 become indistinguishable in the logs even though the HTTP answers differ. $context.authorizer.error is the only place AWS surfaces why an authorizer-backed request failed, so an operator debugging a 500 AuthorizerConfigurationException gets nothing from the log at all.
Fix: the access-log context population in the apigateway crate's execute-api invoke path — when a gateway response is served, the GatewayResponseType that was selected must be recorded into the request context as error.responseType before the access-log format is rendered, and an authorizer invocation failure must record authorizer.error ('Execution failed due to an authorizer error').
Traces: apigateway__lambda__logs.access-log-error-context-fields-on-gateway-refusals.

Cause 2 of 2: for a request that matches no resource, $context.resourcePath is logged as the raw request path instead of the stage-prefixed path AWS reports.
AWS: recorded behavior only. A request that matches a method has $context.resourcePath equal to that method's resource path ('/open', '/limited', '/guarded', '/broken' in the recording). A request that matches NO resource has no resource path, and AWS fills the field with the stage-prefixed request path — '/<stageName>/<path>', i.e. '/logged/nope' for GET /logged/nope on stage 'logged'. The stage name and the path segment are both taken from the request; the leading slash and the single '/' joiner are fixed.
Emulator: the field is logged as '/nope' — the stage prefix is dropped. Replay output: missing -> {'resource': '/nope', ...} where '/logged/nope' was asserted.
Why: an operator correlating access-log lines with the request line cannot reconstruct which stage an unmatched request was addressed to, and a log consumer that distinguishes a matched resource path from an unmatched request by the stage prefix (the only cue AWS gives) mis-classifies the line as a matched resource named '/nope'.
Fix: the same access-log context population in the apigateway crate's execute-api invoke path — when no resource/method matches, resourcePath must be set to the stage-prefixed request path rather than the bare path.
Traces: apigateway__lambda__logs.access-log-error-context-fields-on-gateway-refusals.

## Evidence
Check apigateway__lambda__logs.access-log-error-context-fields-on-gateway-refusals
Stage access-log format (JSON, one line): {"rid":"$context.requestId","resource":"$context.resourcePath","status":"$context.status","type":"$context.error.responseType","message":"$context.error.message","authorizerError":"$context.authorizer.error","integrationLatency":"$context.integrationLatency","length":"$context.responseLength","waf":"$context.wafResponseCode"}

The HTTP answers all matched AWS (that assertion passed):
  open      -> 200, no x-amzn-ErrorType, {"served": true}
  missing   -> 403, MissingAuthenticationTokenException, {"message":"Missing Authentication Token"}
  throttled -> 429, TooManyRequestsException, {"message":"Too Many Requests"}
  authorizer-> 500, AuthorizerConfigurationException, {"message":null}
  malformed -> 502, InternalServerErrorException, {"message": "Internal server error"}

Access-log lines, expected (real AWS) vs actual (emulator):
  open      expected {resource:/open,      status:200, type:'-',                           message:'-',                      authorizerError:'-'}
            actual   {resource:/open,      status:200, type:'-',                           message:'-',                      authorizerError:'-'}   (matches)
  missing   expected {resource:/logged/nope,status:403, type:MISSING_AUTHENTICATION_TOKEN,  message:Missing Authentication Token, authorizerError:'-'}
            actual   {resource:/nope,      status:403, type:'-',                           message:Missing Authentication Token, authorizerError:'-'}
  throttled expected {resource:/limited,   status:429, type:THROTTLED,                     message:Too Many Requests,        authorizerError:'-'}
            actual   {resource:/limited,   status:429, type:'-',                           message:Too Many Requests,        authorizerError:'-'}
  authorizer expected{resource:/guarded,   status:500, type:AUTHORIZER_FAILURE,            message:'-',                      authorizerError:Execution failed due to an authorizer error}
            actual   {resource:/guarded,   status:500, type:'-',                           message:'-',                      authorizerError:'-'}
  malformed expected {resource:/broken,    status:502, type:DEFAULT_5XX,                   message:Internal server error,    authorizerError:'-'}
            actual   {resource:/broken,    status:502, type:'-',                           message:Internal server error,    authorizerError:'-'}

AssertionError: the access log lines read {'open': {...}, 'missing': {'resource': '/nope', 'status': '403', 'type': '-', ...}, 'throttled': {'resource': '/limited', 'status': '429', 'type': '-', ...}, 'authorizer': {'resource': '/guarded', 'status': '500', 'type': '-', 'authorizerError': '-', ...}, 'malformed': {'resource': '/broken', 'status': '502', 'type': '-', ...}}
($context.status, $context.error.message, $context.responseLength, $context.integrationLatency and $context.wafResponseCode all matched AWS.)

## Steps to Reproduce
1. CreateLogGroup <group> in CloudWatch Logs.
2. Create a Lambda function whose handler raises RuntimeError when event['type'] == 'TOKEN' and otherwise returns {"statusCode": 200, "body": {"not": "a string"}} (a non-string body), plus a Lambda permission for apigateway.amazonaws.com.
3. CreateRestApi (REGIONAL); CreateAuthorizer type=TOKEN over that function with identitySource=method.request.header.Authorization.
4. Create resources /open, /limited, /guarded, /broken. PutMethod GET authorizationType=NONE on /open, /limited and /broken; authorizationType=CUSTOM with the authorizerId on /guarded. PutIntegration MOCK (requestTemplates {'application/json':'{"statusCode": 200}'}) on /open, /limited, /guarded with a 200 method/integration response returning {"served": true}; PutIntegration AWS_PROXY to the function on /broken.
5. CreateDeployment + CreateStage 'logged'.
6. UpdateStage with patchOperations replacing /accessLogSettings/destinationArn with the log-group ARN, /accessLogSettings/format with the JSON format above, and /limited/GET/throttling/rateLimit and /burstLimit with "0".
7. Issue GET {stage}/open, GET {stage}/nope, GET {stage}/limited, GET {stage}/guarded with Authorization: token, and GET {stage}/broken; read each resulting log line by its x-amzn-RequestId.
8. AWS writes the five lines shown in the evidence above. The emulator writes type '-' on all four refusal lines, authorizerError '-' on the /guarded line, and resource '/nope' instead of '/logged/nope' on the unmatched line.
