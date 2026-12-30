Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appconfigcloudextension.get-configuration-identifier-length-bounds-rejected appconfigcloudextension.get-configuration-identifier-length-limits-rejected appconfigcloudextension.get-configuration-serves-deployed-hosted-version appconfigcloudextension.get-flag-context-limits-rejected appconfigcloudextension.get-flag-context-size-bounds-rejected appconfigcloudextension.get-flag-for-undefined-key-rejected appconfigcloudextension.get-flag-key-outside-pattern-or-length-rejected appconfigcloudextension.get-flag-variant-rules-evaluate-context-with-long-keys
Issue-Shape-Id: com.amazonaws.appconfigcloudextension#AppConfig
Issue-Key: appconfigcloudextension.get-configuration-identifier-length-bounds-rejected|_create_function#43|AssertionError|assert time.monotonic() < deadline, "function stayed Pending"
Issue-Key: appconfigcloudextension.get-configuration-identifier-length-limits-rejected|_invoke#62|AssertionError|assert "FunctionError" not in out, f"the function failed: {out.get('FunctionError')!r} {payload[:400]!r}"
Issue-Key: appconfigcloudextension.get-configuration-serves-deployed-hosted-version|run#54|AssertionError|assert "FunctionError" not in out, f"the function failed: {payload[:800]!r}"
Issue-Key: appconfigcloudextension.get-flag-context-limits-rejected|_invoke#55|AssertionError|assert "FunctionError" not in out, f"the function failed: {out.get('FunctionError')!r} {payload[:400]!r}"
Issue-Key: appconfigcloudextension.get-flag-context-size-bounds-rejected|_create_function#40|AssertionError|assert time.monotonic() < deadline, "function stayed Pending"
Issue-Key: appconfigcloudextension.get-flag-for-undefined-key-rejected|run#43|AssertionError|assert "FunctionError" not in result, f"the function failed: {text[:800]!r}"
Issue-Key: appconfigcloudextension.get-flag-key-outside-pattern-or-length-rejected|_invoke#22|AssertionError|assert "FunctionError" not in response, f"the function failed: {payload!r}"
Issue-Key: appconfigcloudextension.get-flag-variant-rules-evaluate-context-with-long-keys|_invoke#22|AssertionError|assert "FunctionError" not in response, f"the function failed: {payload!r}"
Issue-Finder-Service: com.amazonaws.appconfigcloudextension#AppConfig
Issue-Trace-Services: com.amazonaws.appconfigcloudextension#AppConfig
Issue-Commit: c5f69533c7dbc7e4b5b50f43524fe95770c1692a

# appconfigcloudextension: the AppConfig extension's in-sandbox HTTP interface is never served (every GetConfiguration/GetFlag from a function is refused at name resolution), and a function carrying the cloud-extensions layer can stay Pending forever

> _Note: this issue was identified against the code base at commit `c5f69533c7dbc7e4b5b50f43524fe95770c1692a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetConfiguration

## Description
Two net-new root causes in the appconfigcloudextension service, both observed on every one of the suite's 8 appconfigcloudextension checks (0/8 passed). No existing open issue names this service: the four open `cloudextensions` issues (e.g. 20261224T041936Z-cloudextensions-listextensionversions-..., 20261225T161611Z-cloudextensions-extension-catalog-...) are about the cloudextensions CONTROL plane's catalog/profile projections, not the AppConfig extension's data plane, so they do not cover either cause here.

=== Cause 1 of 2: the extension's local HTTP interface is not served inside the Lambda execution environment, so no GetConfiguration/GetFlag call ever reaches the service ===

AWS: AppConfigCloudExtension is a data-plane service that is reached NOT over a regional endpoint but over the local HTTP interface the cloud-extensions Lambda layer publishes inside the function's own execution environment. A function configured with the layer version held in the public SSM parameter /aws/service/aws-cloudextensions/lambda-layer-x86_64 and with AWS_CLOUDEXTENSIONS_PROFILE pointing at a cloudextensions profile that has an `aws:appconfig` profile entry can POST to the extension's loopback interface (the checks use http://localhost:5333/appconfig/) carrying `X-Amz-Target: AppConfig.GetConfiguration` / `AppConfig.GetFlag` and `Content-Type: application/x-amz-json-1.1`, and gets back either a 200 awsJson1_1 payload or one of the service's modeled errors. Smithy (services/service-com-amazonaws-appconfigcloudextension-appconfig): sdkId AppConfigCloudExtension, protocol awsJson1_1, two bound operations — GetConfiguration{application,environment,configuration} -> {content,contentType,revision,versionLabel} and GetFlag{application,environment,configuration,flag,context} -> {enabled,variant,attributes}; modeled errors include ValidationException (httpError 400), ServiceUnavailableException (503, retryable — which the extension documents as "still loading, retry"), AccessDeniedException (403), RequestEntityTooLargeException (413). Reference cited by the checks: https://docs.aws.amazon.com/systems-manager/latest/userguide/cloud-extensions-ext-appconfig-errors.html

Emulator: the call never becomes an HTTP request at all. The function's urllib call to the extension's loopback interface dies in name resolution with `socket.gaierror` and the emulator's own text: "http://localhost:5333/appconfig/ addresses no service this emulator serves: sqs, sns, sts, iam, events, eventbridge, pipes, scheduler, dynamodb, logs, cloudwatchlogs, cloudwatch, apigateway, apigatewaymanagementapi, secretsmanager, kms, ssm, opensearch, es, stepfunctions, sfn, ses, sesv2, s3, xray, rds, cloudformation, ec2, rds-data, appconfigdata, appconfig, config, configservice, codedeploy, codepipeline, cloudfront, rekognition, lambda, glue, bedrock-agent-runtime, bedrock-agent, opensearchserverless, s3vectors, kinesis, cognito-idp, cognito-identity-provider, verifiedpermissions, iot, iot-data, iot-data-plane, transfer, batch, ecr, ecs, fsx, athena". The invocation therefore returns FunctionError 'Unhandled'. Note that `appconfig` and `appconfigdata` DO appear in that served list while the extension's in-sandbox interface appears nowhere: the layer ARN resolves from SSM and CreateFunction accepts it, but attaching it starts no local listener and the sandbox's egress resolver has no route for the extension's loopback port. This is the emulator's own refusal of a loopback address in a sandbox it owns, not a runner network fault.

Why: a client that uses the supported access path for this service — the layer plus a loopback POST, which is the ONLY documented way to call GetConfiguration/GetFlag — gets an unhandled runtime exception instead of configuration content, a flag evaluation, or any modeled refusal. Every behavior the service is supposed to expose is unreachable: serving a deployed hosted configuration version with its content/contentType/revision/versionLabel, flag evaluation against a request context and its variant rules/attributes, and the whole modeled refusal surface. Those refusals are what the blocked checks grade, and once the interface is served they must match AWS exactly, namely 400 / X-Amzn-Errortype: ValidationException / body __type "ValidationException" with reason "FIELD_VALIDATION_FAILED" and: for an out-of-bound identifier, message "1 validation error: <field> length must be from 1 to <max>" plus errors [{fieldConstraint:{field:<field>,constraint:{length:{min:1,max:<max>,tested:<len>}}}}] (fixed text is "1 validation error: ", " length must be from 1 to "; the variable parts are the member name taken from the request — application/environment/configuration — the member's modeled max, 64 for application and environment, 128 for configuration, and the tested length of the submitted value); for an over-size context, message "1 validation error: <field> length must be at most <limit>" with errors [{fieldConstraint:{field:<field>,constraint:{length:{max:<limit>,tested:<limit+1>}}}}] where <field> is "context" at limit 100 entries and "context[<key>]" at limit 1024 characters for a single value, the key taken from the request; and for an unknown flag key, message "flag '<flag>' not found in configuration '<configuration>'" with reason FIELD_VALIDATION_FAILED and errors [{semanticError:{problem:"FLAG_NOT_FOUND",item:"flag",value:<flag>}}], where <flag> and <configuration> come from the request. No recording's identifiers, ids or lengths are themselves part of the requirement.

Fix: the Lambda execution environment's layer/extension support together with the appconfigcloudextension data-plane handler — attaching the cloud-extensions layer version must stand the extension's local awsJson1_1 listener up inside the sandbox (dispatching X-Amz-Target AppConfig.GetConfiguration / AppConfig.GetFlag against the profile named by AWS_CLOUDEXTENSIONS_PROFILE and its aws:appconfig profile entry), and the sandbox egress resolver must route that loopback authority to it instead of refusing it as "no service this emulator serves". Until the listener exists, its 503-while-loading answer and the ValidationException serializer above belong in the same handler.

Traces: appconfigcloudextension.get-configuration-identifier-length-limits-rejected, appconfigcloudextension.get-configuration-serves-deployed-hosted-version, appconfigcloudextension.get-flag-context-limits-rejected, appconfigcloudextension.get-flag-for-undefined-key-rejected, appconfigcloudextension.get-flag-key-outside-pattern-or-length-rejected, appconfigcloudextension.get-flag-variant-rules-evaluate-context-with-long-keys.

=== Cause 2 of 2: a function created with the cloud-extensions layer never leaves State 'Pending' ===

AWS: CreateFunction for a small zip-packaged python3.13 function with one layer version returns State "Pending" and settles to "Active" within seconds; the function_active_v2 waiter is expected to succeed well inside a 180-second window. Recorded behavior only for the exact timing; the state machine Pending -> Active is the modeled Lambda contract.

Emulator: GetFunctionConfiguration keeps reporting State "Pending" for the whole wait window the check allows (up to 180 s), so the check dies on "function stayed Pending" before it can invoke anything. The function is identical to the ones the other six checks create except for the point in the run at which it is created, so bring-up of a layer-carrying function is not reaching Active reliably.

Why: a client that creates a function and waits for it to become Active — which the SDK waiters and every deploy tool do — blocks forever and can never invoke the function, so the function is unusable even though CreateFunction succeeded and returned a well-formed ARN.

Fix: the Lambda function-state transition in CreateFunction's handler/state (the Pending -> Active settle, including the layer-resolution step that gates it).

Traces: appconfigcloudextension.get-configuration-identifier-length-bounds-rejected, appconfigcloudextension.get-flag-context-size-bounds-rejected.

## Evidence
Suite result: appconfigcloudextension 0/8 (0%), 8 failed, 0 skipped.

Cause 1 — expected: a POST to the extension's loopback interface with X-Amz-Target AppConfig.GetConfiguration/AppConfig.GetFlag answers 200 with the awsJson1_1 payload (content/contentType/revision/versionLabel, or enabled/variant/attributes), or 400 ValidationException with reason FIELD_VALIDATION_FAILED and the fieldConstraint/semanticError bodies quoted in the description.
Actual: no HTTP exchange happens. e.g. appconfigcloudextension.get-flag-key-outside-pattern-or-length-rejected ->
  AssertionError: the function failed: {'errorMessage': 'http://localhost:5333/appconfig/ addresses no service this emulator serves: sqs, sns, sts, iam, events, eventbridge, pipes, scheduler, dynamodb, logs, cloudwatchlogs, cloudwatch, apigateway, apigatewaymanagementapi, secretsmanager, kms, ssm, opensearch, es, stepfunctions, sfn, ses, sesv2, s3, xray, rds, cloudformation, ec2, rds-data, appconfigdata, appconfig, config, configservice, codedeploy, codepipeline, cloudfront, rekognition, lambda, glue, bedrock-agent-runtime, bedrock-agent, opensearchserverless, s3vectors, kinesis, cognito-idp, cognito-identity-provider, verifiedpermissions, iot, iot-data, iot-data-plane, transfer, batch, ecr, ecs, fsx, athena', 'errorType': 'gaierror', ... 'stackTrace': ['File "index.py", line 22, in handler\n    with urllib.request.urlopen(request, timeout=20) as response:', ... 'File "client.py", line 366, in getresponse\n    raise socket.gaierror(']}
The same errorMessage/gaierror appears verbatim in get-configuration-identifier-length-limits-rejected, get-configuration-serves-deployed-hosted-version, get-flag-context-limits-rejected, get-flag-for-undefined-key-rejected and get-flag-variant-rules-evaluate-context-with-long-keys. Six independent checks, one refusal.

Cause 2 — expected: GetFunctionConfiguration reports State 'Active' within the wait window (AWS settles in seconds).
Actual: State stays 'Pending' until the window expires:
  check_appconfigcloudextension_get_configuration_identifier_length_bounds_rejected.py, line 173, in _create_function
  assert time.monotonic() < deadline, "function stayed Pending"
  AssertionError: function stayed Pending
and identically in check_appconfigcloudextension_get_flag_context_size_bounds_rejected.py line 167.

## Steps to Reproduce
Cause 1:
1. appconfig: CreateApplication, CreateEnvironment, CreateConfigurationProfile(LocationUri='hosted', Type='AWS.Freeform'), CreateHostedConfigurationVersion, CreateDeploymentStrategy(duration 0, bake 0, growth 100 LINEAR), StartDeployment and wait for State COMPLETE.
2. cloudextensions: CreateProfile(extensionDefaults.interfaceDefaults.http.authentication.none=true) and CreateProfileEntry(extensionIdentifier='aws:appconfig', approve=['appconfigdata'], versionPolicy 1.x.x AUTOMATIC).
3. ssm: GetParameter('/aws/service/aws-cloudextensions/lambda-layer-x86_64') to obtain the layer version ARN.
4. lambda: CreateFunction(Runtime='python3.13', Architectures=['x86_64'], Layers=[<that layer ARN>], Environment.Variables.AWS_CLOUDEXTENSIONS_PROFILE=<profile name>, role allowing cloudextensions:SyncState and appconfig:StartConfigurationSession/GetLatestConfiguration), wait function_active_v2.
5. Invoke the function with a handler that does urllib POST http://localhost:5333/appconfig/ with headers X-Amz-Target: AppConfig.GetConfiguration (params application/environment/configuration) and Content-Type: application/x-amz-json-1.1.
6. Observe: the invocation returns FunctionError 'Unhandled' with errorType 'gaierror' and errorMessage '<url> addresses no service this emulator serves: ...'. Expected: HTTP 200 with the deployed configuration, or a modeled 400 ValidationException for an out-of-bound identifier/context/flag key.

Cause 2:
1. Do steps 1-4 above, but poll GetFunctionConfiguration(FunctionName=...) every 2 s instead of using the waiter.
2. Observe State stays 'Pending' for the full 180 s window and never becomes 'Active'.
