Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__lambda__logs.access-log-error-context-fields-on-gateway-refusals
Issue-Key: apigateway__lambda__logs.access-log-error-context-fields-on-gateway-refusals|run#28|AssertionError|assert answers == want_answers, f"the stage answered {answers!r}"
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 51845c6b37e41634e036837b5520a19a726506a9

# apigateway__lambda__logs: the default MISSING_AUTHENTICATION_TOKEN gateway-response body is served with a trailing newline AWS does not send

> _Note: this issue was identified against the code base at commit `51845c6b37e41634e036837b5520a19a726506a9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutGatewayResponse

## Description
Cause 1 of 1: the built-in MISSING_AUTHENTICATION_TOKEN refusal body carries a trailing newline.
AWS: a request to a path the deployed REST stage has no resource for is refused by the built-in MISSING_AUTHENTICATION_TOKEN gateway response (Smithy: apigateway GatewayResponseType enum includes MISSING_AUTHENTICATION_TOKEN). The answer is HTTP 403, header x-amzn-ErrorType: MissingAuthenticationTokenException, and the body exactly `{"message":"Missing Authentication Token"}` — the entire document is fixed text for this response type, with no trailing whitespace and no terminating newline, and $context.responseLength in the access log is that body's byte count.
Emulator: the status and the error type are right, but the body is served with an appended 0x0A: `'{"message":"Missing Authentication Token"}\n'`. Every other refusal this check probes on the same stage matched exactly — THROTTLED answered (429, TooManyRequestsException, `{"message":"Too Many Requests"}`), the authorizer failure answered (500, AuthorizerConfigurationException, `{"message":null}`) and the malformed proxy reply answered (502, InternalServerErrorException, `{"message": "Internal server error"}`), so the newline is specific to the MISSING_AUTHENTICATION_TOKEN body on this path.
Why: a client that byte-compares the refusal document, hashes it, or checks Content-Length against the documented body sees 42 bytes where AWS sends 41. Because the access-log $context.responseLength is derived from the served body, the logged length is also one byte larger than AWS records for the same refusal, so a log-based size assertion diverges too.
Why this is not covered by an existing issue: 20261220T141403Z-apigateway-lambda-every-default-gateway-response-body-on.md and 20261220T141403Z-apigateway-lambda-secretsmanager-the-403-authorizer-deny-and.md describe the same defect class on the Lambda-integration and authorizer gateway responses; neither carries this check's replay key or the MISSING_AUTHENTICATION_TOKEN type, and the suite did not mark this check as owned.
Fix: the data-plane gateway-response serializer for uncustomized built-in response types in the REST invoke path — emit the default body verbatim, with no line terminator appended.
Traces: apigateway__lambda__logs.access-log-error-context-fields-on-gateway-refusals.

## Evidence
apigateway__lambda__logs.access-log-error-context-fields-on-gateway-refusals, line 289:
  assert answers == want_answers
  AssertionError: the stage answered {'open': (200, None, '{"served": true}'), 'missing': (403, 'MissingAuthenticationTokenException', '{"message":"Missing Authentication Token"}\n'), 'throttled': (429, 'TooManyRequestsException', '{"message":"Too Many Requests"}'), 'authorizer': (500, 'AuthorizerConfigurationException', '{"message":null}'), 'malformed': (502, 'InternalServerErrorException', '{"message": "Internal server error"}')}

Expected for 'missing' (AWS): (403, 'MissingAuthenticationTokenException', '{"message":"Missing Authentication Token"}')
Actual   for 'missing':      (403, 'MissingAuthenticationTokenException', '{"message":"Missing Authentication Token"}\n')
The four other labels matched exactly; the sole divergence is the trailing LF.

## Steps to Reproduce
1. CreateRestApi; add MOCK and AWS_PROXY resources, PutGatewayResponse-free (all built-ins left at their defaults), CreateDeployment to stage "logged".
2. UpdateStage to set accessLogSettings/destinationArn to a log group and a JSON access-log format including $context.error.responseType, $context.error.message and $context.responseLength.
3. GET https://<stage-base>/nope — a path with no matching resource.
4. Read the response body byte-for-byte: the emulator returns `{"message":"Missing Authentication Token"}\n`; AWS returns the same document with no trailing newline. The access log line's responseLength follows the served body, so it reports 42 instead of 41.
