Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__lambda.aws-proxy-integration-naming-a-non-invoke-lambda-action-rejected apigateway__lambda.stream-transfer-mode-on-a-custom-lambda-integration-rejected apigateway__lambda.caller-passthrough-integration-without-invoke-grant-rejected-until-granted
Issue-Key: apigateway__lambda.aws-proxy-integration-naming-a-non-invoke-lambda-action-rejected|_refusal#13|AssertionError|raise AssertionError(f"the request was expected to be refused, yet it returned {answer!r}")
Issue-Key: apigateway__lambda.stream-transfer-mode-on-a-custom-lambda-integration-rejected|_refusal#13|AssertionError|raise AssertionError(f"the request was expected to be refused, yet it returned {answer!r}")
Issue-Key: apigateway__lambda.caller-passthrough-integration-without-invoke-grant-rejected-until-granted|_post_until_served#24|Timeout|time.sleep(min(2 * (attempt + 1), 10))
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 81a4d5b237a69fc66bf66bd673b6b367dcabbf57

# apigateway__lambda: 3 causes — AWS_PROXY accepts a non-invoke Lambda URI, responseTransferMode STREAM accepted on type AWS, caller-passthrough grant check never completes

> _Note: this issue was identified against the code base at commit `81a4d5b237a69fc66bf66bd673b6b367dcabbf57`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutIntegration

## Description
Three distinct root causes. A fixer must close all three.

Cause 1 of 3: PutIntegration with type AWS_PROXY accepts a Lambda URI that names an action other than /invocations.
AWS: AWS_PROXY applies only to Lambda's function-invoking action (and Firehose stream invocations). A URI ending in /configuration is refused 400 BadRequestException with the message "Integrations of type 'AWS_PROXY' currently only supports Lambda function and Firehose stream invocations." and nothing is stored, so GetIntegration then answers 404 NotFoundException 'Invalid Integration identifier specified'; the same method accepts the /invocations URI. Both messages are fixed text with no variable part. The model types PutIntegration's refusals as BadRequestException/400 and NotFoundException/404 and its type as the IntegrationType enum.
Emulator: the call answers 201 and stores type AWS_PROXY with uri '.../functions/<function arn>/configuration'.
Why: an integration that cannot work is persisted and deployed; invocations then fail at runtime instead of being rejected at configure time.
Fix: URI validation in the PutIntegration handler for type AWS_PROXY.
Traces: apigateway__lambda.aws-proxy-integration-naming-a-non-invoke-lambda-action-rejected.

Cause 2 of 3: PutIntegration accepts responseTransferMode STREAM on a non-proxy (AWS) Lambda integration.
AWS: STREAM response transfer is only supported for proxy integrations; setting it on type AWS is refused 400 BadRequestException with 'ResponseTransferMode STREAM is not supported for AWS IntegrationType' (fixed text; the integration type is the only substituted token). The model types PutIntegration.responseTransferMode against the ResponseTransferMode enum.
Emulator: the call answers 201 and stores 'responseTransferMode': 'STREAM' on a type AWS integration.
Why: an unsupported transfer mode is accepted and the stage is deployed in a configuration AWS refuses, so response framing differs between the emulator and AWS.
Fix: responseTransferMode validation against the integration type in the PutIntegration handler.
Traces: apigateway__lambda.stream-transfer-mode-on-a-custom-lambda-integration-rejected.

Cause 3 of 3: the caller-credentials passthrough integration flow never completes.
AWS: an integration that passes the caller's credentials through to Lambda is refused until the caller is granted lambda:InvokeFunction, and succeeds once the grant is in place — both answers arrive within the request budget.
Emulator: the check is killed after its 60 s budget (Check timed out after 60.0s); neither the refusal before the grant nor the success after it is answered. Recorded behavior only: no status or error code was produced.
Why: a caller gets no answer at all where AWS gives a clear authorization refusal and then a 200.
Fix: the caller-credentials passthrough path of the Lambda integration in the execute-api data plane.
Traces: apigateway__lambda.caller-passthrough-integration-without-invoke-grant-rejected-until-granted.

## Evidence
Cause 1: AssertionError: the request was expected to be refused, yet it returned HTTPStatusCode 201, 'type': 'AWS_PROXY', 'uri': 'arn:aws:apigateway:us-west-2:lambda:path/2015-03-31/functions/arn:aws:lambda:us-west-2:000000000000:function:<fn>/configuration'; expected ('BadRequestException', "Integrations of type 'AWS_PROXY' currently only supports Lambda function and Firehose stream invocations.") and GetIntegration ('NotFoundException', 'Invalid Integration identifier specified').
Cause 2: AssertionError: the request was expected to be refused, yet it returned HTTPStatusCode 201, 'type': 'AWS', 'responseTransferMode': 'STREAM'; expected ('BadRequestException', 'ResponseTransferMode STREAM is not supported for AWS IntegrationType').
Cause 3: Error: Check timed out after 60.0s.

## Steps to Reproduce
Cause 1: create a function, then PutIntegration(type='AWS_PROXY', integrationHttpMethod='GET', uri='arn:aws:apigateway:<region>:lambda:path/2015-03-31/functions/<fn arn>/configuration') and read GetIntegration afterwards.
Cause 2: PutIntegration(type='AWS', integrationHttpMethod='POST', uri='.../functions/<fn arn>/invocations', responseTransferMode='STREAM').
Cause 3: configure a Lambda integration that passes the caller's credentials through, invoke the deployed stage before granting lambda:InvokeFunction to the caller, then after granting it.
