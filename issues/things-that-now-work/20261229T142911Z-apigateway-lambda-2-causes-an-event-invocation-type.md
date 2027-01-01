Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__lambda.request-override-invocation-type-dry-run-invokes-nothing-while-event-runs-async apigateway__lambda.mapping-change-served-by-new-stage-while-existing-stage-keeps-deployment
Issue-Key: apigateway__lambda.request-override-invocation-type-dry-run-invokes-nothing-while-event-runs-async|run#36|AssertionError|assert (status, body) == (200, ""), (
Issue-Key: apigateway__lambda.mapping-change-served-by-new-stage-while-existing-stage-keeps-deployment|_edition#24|JSONDecodeError|return json.loads(text)["edition"]
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 78259c51607ac82766bb27d9df56f1bd61b1566e

# apigateway__lambda: 2 causes — an Event invocation-type override on an AWS_PROXY integration returns the function result instead of an empty 200 body, and a re-mapped stage serves a non-JSON body

> _Note: this issue was identified against the code base at commit `78259c51607ac82766bb27d9df56f1bd61b1566e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Invoke

## Description
Two net-new root causes in the REST-stage → Lambda (AWS_PROXY / AWS) data plane. Both are grounded in failing behavioural checks listed under ### apigateway__lambda.

Cause 1 of 2: an integration request override that sets the invocation type to Event is ignored, so the stage returns the function's result.
AWS: an API Gateway integration whose request parameters set integration.request.header.X-Amz-Invocation-Type to 'Event' invokes the function asynchronously. Smithy (lambda): Invoke.InvocationType is bound to the HTTP header X-Amz-Invocation-Type; an Event invocation answers HTTP 202 with an EMPTY payload and no function result. Through a REST stage the caller therefore sees 200 with an empty body — the handler's return value is never serialised back. A DryRun override invokes nothing at all.
Emulator: the stage answers 200 with the function's JSON result as the body (recorded body shape: the handler's own object, e.g. {"received": {...}, "tagged": "yes"}), i.e. the override is dropped and the integration always performs a RequestResponse invoke.
Why: a client that fires-and-forgets through a stage gets the full handler payload (and the latency of waiting for it) instead of an empty acknowledgement; DryRun probes actually run the function and mutate state.
Fix: the REST integration request-parameter mapping / invocation path of the apigateway integration handler — the mapped X-Amz-Invocation-Type value must select the Lambda invocation type and the empty-body response must be produced for Event/DryRun.
Traces: apigateway__lambda.request-override-invocation-type-dry-run-invokes-nothing-while-event-runs-async.

Cause 2 of 2: after a mapping change is deployed to a new stage, the stage serves a body that is not the integration's JSON response.
AWS: a deployment captured for stage A keeps serving the mapping it was created with, and a new deployment released to stage B serves the changed mapping; both stages answer the AWS_PROXY integration's JSON body with content-type application/json.
Emulator: the response body is empty / not JSON — the check's json.loads of the stage response raises json.decoder.JSONDecodeError: Expecting value: line 1 column 1 (char 0), so the stage returned a zero-length or non-JSON body where a JSON document is required.
Why: a client reading a deployed stage cannot parse the response at all; stage/deployment isolation cannot be observed.
Fix: the deployment/stage resolution and response serialisation in the apigateway stage handler — a stage must serve the body of the deployment it points at.
Traces: apigateway__lambda.mapping-change-served-by-new-stage-while-existing-stage-keeps-deployment.

## Evidence
Cause 1: expected (200, '') for the Event-override call; got 200 with body '{"received": {"marker": "<marker>event", "mode": "Event"}, "tagged": "yes"}' (AssertionError: an Event invocation returns no function result: expected 200 with an empty body).
Cause 2: json.decoder.JSONDecodeError: Expecting value: line 1 column 1 (char 0) while decoding the stage response — the stage served no JSON document.

## Steps to Reproduce
1. Create a Lambda function and a REST API with an AWS/AWS_PROXY integration.
2. Cause 1: set integration.request.header.X-Amz-Invocation-Type to 'Event' (and a twin to 'DryRun'), deploy the stage, and GET the mapped path — observe the function result in the body instead of an empty 200 (and the function running for DryRun).
3. Cause 2: deploy a mapping to stage A, change the mapping and deploy to stage B, then request both stages and attempt to JSON-decode the bodies.
