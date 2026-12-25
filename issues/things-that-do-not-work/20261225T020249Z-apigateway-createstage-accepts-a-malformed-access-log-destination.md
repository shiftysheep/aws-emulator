Issue-Source: trace-sweep-divergence
Issue-Trace: apigatewayv2-stage-authorizer-route-and-domain-invalid-settings-refused-and-create-nothing
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: apigatewayv2-stage-authorizer-route-and-domain-invalid-settings-refused-and-create-nothing
Issue-Shape-Id: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Key: apigateway|CreateStage|4xx->2xx|$.message
Issue-Key: apigateway|CreateStage|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: apigateway|CreateStage|4xx->2xx|status
Issue-Key: apigateway|GetStages|2xx->2xx|$.items[*]
Issue-Related: 20261216T192029Z-apigateway-stage-authorizer-route-and-domain-create-validation.md
Issue-Finder-Service: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Commit: 637aece67635d8a5f3e87faaeab7d4e216225936

# apigateway CreateStage accepts a malformed access-log destination, so GetStages lists the refused stage

> _Note: this issue was identified against the code base at commit `637aece67635d8a5f3e87faaeab7d4e216225936`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStage

## Description
ApiGatewayV2 CreateStage performs no validation of accessLogSettings.destinationArn, so a stage AWS refuses is created (201) and is then enumerated by GetStages. Two causes.

NOTE ON OVERLAP: the open issue 20261216T192029Z-apigateway-stage-authorizer-route-and-domain-create-validation.md describes a related family of missing create-time checks, but its replay keys for these two steps record a different emulator behavior (CreateStage 4xx->4xx, i.e. a 409 ConflictException, and a GetStages key set without the extra $.items[1]); the replay reports both of the steps below as unowned, so they are filed here. They should be fixed together with that issue.

Cause 1 of 2: CreateStage does not validate the access-log destination.
AWS: Smithy (com.amazonaws.apigatewayv2#ApiGatewayV2) models CreateStage POST /v2/apis/{ApiId}/stages with success code 201 and errors BadRequestException (400), ConflictException (409), NotFoundException (404), TooManyRequestsException (429); AccessLogSettings is an input member. The model does not state the destination character rule, so for the rule itself this is recorded behavior only: AWS rejects a destinationArn containing characters outside the permitted set with HTTP 400, error type BadRequestException (header x-amzn-errortype), and the message "Access log destination must only contain characters a-z, A-Z, 0-9, '_', '-', '/', '.': '<destinationArn>'". In that message the text "Access log destination must only contain characters a-z, A-Z, 0-9, '_', '-', '/', '.': " is fixed, and the quoted value is the offending destination taken verbatim from the request's accessLogSettings.destinationArn. Nothing is created.
Emulator: answers 201 with a stage body, with no $.message and no x-amzn-errortype header, and persists the stage.
Why: a client that mistypes or mis-forms its Kinesis Firehose / CloudWatch Logs destination ARN is told the stage was created. Deployments then run with access logging that can never be delivered, and the client never receives the request-level error that tells it which character is illegal.
Fix: CreateStage's input validation (the accessLogSettings check), which must run before the stage is inserted into state and before the stage-name conflict check.
Traces: apigatewayv2-stage-authorizer-route-and-domain-invalid-settings-refused-and-create-nothing#task#5.

Cause 2 of 2: GetStages enumerates the stage the refused CreateStage produced.
AWS: Smithy models GetStages GET /v2/apis/{ApiId}/stages -> 200 with $.items a list of Stage. At this point in the fixture the only stage that exists is the accepted one, whose stageName is the accepted stage's name and whose routeSettings carry the entry for route key 'GET /items' with throttlingBurstLimit and throttlingRateLimit. The stage from the refused create is absent, because AWS created nothing.
Emulator: $.items[0] is the stage from the refused create (its stageName is the refused stage's name and it has no routeSettings entry for the configured route key), and the accepted stage is pushed down to $.items[1] as an extra element.
Why: a client listing stages after a rejected create sees a stage AWS would never have, and index-based or first-match reads of the list resolve to the wrong stage; cleanup and drift detection both act on a resource that does not exist upstream.
Fix: no separate fix — this is the read-side consequence of cause 1; it resolves once CreateStage refuses the malformed destination and stores nothing.
Traces: apigatewayv2-stage-authorizer-route-and-domain-invalid-settings-refused-and-create-nothing#task#13.

## Evidence
Cause 1 (fixture apigatewayv2-stage-authorizer-route-and-domain-invalid-settings-refused-and-create-nothing, step task#5, CreateStage): expected status 400 with $.message "Access log destination must only contain characters a-z, A-Z, 0-9, '_', '-', '/', '.': '<destinationArn>'" (the recorded run's value was 'deliverystream/amazon-apigateway-sim2real-probe-agw2-bad-009baf4a', which fills the variable part of the template) and a non-empty $headers.x-amzn-errortype; got status 201, $.message missing (None) and x-amzn-errortype missing (None).

Cause 2 (same fixture, step task#13, GetStages): expected status 200; got 200 but $.items[0].stageName value_mismatch (expected the accepted stage name, got the refused one), $.items[0].routeSettings['GET /items'] missing (expected {'throttlingBurstLimit': 10, 'throttlingRateLimit': 5.0}, got None), and $.items[1] extra (the accepted stage object, which AWS returns as $.items[0]).

## Steps to Reproduce
1. Replay fixture apigatewayv2-stage-authorizer-route-and-domain-invalid-settings-refused-and-create-nothing against the emulator.
2. At step task#5, CreateStage is called with an accessLogSettings.destinationArn containing characters outside [a-zA-Z0-9_\-/.]. AWS answers 400 BadRequestException with the access-log-destination message; the emulator answers 201 and stores the stage.
3. At step task#13, GetStages for the same ApiId is expected to return only the accepted stage as $.items[0]; the emulator returns the stage created at step 2 first and the accepted stage as an extra $.items[1].
