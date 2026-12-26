Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__iam.integration-role-denial-reaches-the-caller-as-403-only-once-a-method-response-maps-it apigateway__iam.s3-integration-response-header-mapped-to-an-undeclared-method-header-rejected apigateway__iam.s3-path-override-takes-bucket-and-encoded-nested-key-from-the-client-path
Issue-Key: apigateway__iam.integration-role-denial-reaches-the-caller-as-403-only-once-a-method-response-maps-it|_settle#21|AssertionError|raise AssertionError(f"timed out after {budget_s:.0f}s waiting for {what}; last={last!r}")
Issue-Key: apigateway__iam.s3-integration-response-header-mapped-to-an-undeclared-method-header-rejected|_refusal#25|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {got!r}")
Issue-Key: apigateway__iam.s3-path-override-takes-bucket-and-encoded-nested-key-from-the-client-path|run#23|AssertionError|assert (status, body) == (200, want), (
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 81a4d5b237a69fc66bf66bd673b6b367dcabbf57

# apigateway__iam: 3 causes — backend denial surfaces as a permanent 500, undeclared response-header mapping accepted, percent-encoded S3 path override not decoded

> _Note: this issue was identified against the code base at commit `81a4d5b237a69fc66bf66bd673b6b367dcabbf57`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutIntegrationResponse

## Description
Three distinct root causes. A fixer must close all three.

Cause 1 of 3: an integration role's denial never reaches the caller through the method response.
AWS: when the integration credentials role is not allowed the backend action, S3 answers AccessDenied and API Gateway passes that answer through the default (200) integration-response mapping, so the caller sees the backend's refusal — a 403 once a method response maps it — rather than a gateway error.
Emulator: the stage answers 500 {"message": "Internal server error"} and keeps doing so for the whole 30 s the check waits; the backend's denial never arrives through the mapping.
Why: the caller cannot tell an authorization failure from a gateway fault, and the documented 'map the backend's status' pattern does not work.
Fix: the integration-response selection/pass-through path for a non-2xx backend answer in the execute-api data plane.
Traces: apigateway__iam.integration-role-denial-reaches-the-caller-as-403-only-once-a-method-response-maps-it.

Cause 2 of 3: PutIntegrationResponse accepts a mapping to a method response header the method response does not declare.
AWS: responseParameters may only name method response headers the method response declares. Mapping to an undeclared one is refused 400 BadRequestException with 'Invalid mapping expression specified: Validation Result: warnings : [], errors : [Invalid mapping expression parameter specified: method.response.header.<Header>]' and nothing is stored, so GetIntegrationResponse then answers 404 NotFoundException 'Invalid Response status code specified'. The fixed text is the whole sentence; the variable part is the mapping expression from the request. Once UpdateMethodResponse declares the header, the same PutIntegrationResponse is accepted. The model types PutIntegrationResponse's refusals as BadRequestException/400 and NotFoundException/404.
Emulator: the call answers 201 and stores responseParameters {'method.response.header.X-Object-Etag': 'integration.response.header.ETag'} for an undeclared header.
Why: a mapping that AWS rejects is persisted and silently does nothing at runtime, so the header never appears and the misconfiguration is invisible.
Fix: responseParameters validation in the PutIntegrationResponse/UpdateIntegrationResponse handler against the method response's declared headers.
Traces: apigateway__iam.s3-integration-response-header-mapped-to-an-undeclared-method-header-rejected.

Cause 3 of 3: an AWS S3 path-override integration does not decode the percent-encoded path segment.
AWS: a path parameter mapped into an s3:path/... integration URI is URL-decoded before the backend request is built, so a client path segment 'reports%2F2024%2Fq1.txt' addresses the nested key reports/2024/q1.txt and the stage returns that object's bytes with 200.
Emulator: the encoded segment is passed to S3 literally, S3 answers NoSuchKey ('The specified key does not exist.' naming <Key>reports%2F2024%2Fq1.txt</Key>) and the stage returns that S3 error XML with status 200.
Why: nested object keys are unreachable through a path-override integration, and the failure is dressed as a 200 success carrying an error document.
Fix: path-parameter decoding in the integration-request URI builder for AWS service integrations.
Traces: apigateway__iam.s3-path-override-takes-bucket-and-encoded-nested-key-from-the-client-path.

## Evidence
Cause 1: AssertionError: timed out after 30s waiting for the backend's denial to arrive through the default 200 mapping; last=(500, '{"message": "Internal server error"}').
Cause 2: AssertionError: the call was expected to be refused but returned HTTPStatusCode 201, 'statusCode': '200', 'responseParameters': {'method.response.header.X-Object-Etag': 'integration.response.header.ETag'}; expected ('BadRequestException', 'Invalid mapping expression specified: Validation Result: warnings : [], errors : [Invalid mapping expression parameter specified: method.response.header.X-Object-Etag]').
Cause 3: AssertionError: GET of key segment 'reports%2F2024%2Fq1.txt' in the first bucket returned 200 b'<Error><Code>NoSuchKey</Code><Message>The specified key does not exist.</Message><Key>reports%2F2024%2Fq1.txt</Key>...', expected b'nested object in the first bucket'.

## Steps to Reproduce
Cause 1: build an AWS-type S3 GET integration whose credentials role lacks s3:GetObject, give the method a 200 method response, deploy and GET through the stage.
Cause 2: PutMethod + PutMethodResponse(statusCode='200') without declaring the header, then PutIntegrationResponse(statusCode='200', responseParameters={'method.response.header.X-Object-Etag': 'integration.response.header.ETag'}).
Cause 3: build an AWS-type S3 integration with uri arn:aws:apigateway:<region>:s3:path/{bucket}/{object} mapping integration.request.path.object from method.request.path.item, store a nested object, and GET the stage with the path segment percent-encoded.
