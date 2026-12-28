Issue-Source: trace-sweep-divergence
Issue-Trace: lambda-durable-config-added-to-an-existing-function-refused
Issue-Step: teardown#12
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lambda-durable-config-added-to-an-existing-function-refused lambda-function-scaling-config-published-version lambda-get-layer-version-name-length-edge
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda|DeleteFunction|2xx->2xx|status
Issue-Key: lambda|GetFunctionScalingConfig|2xx->2xx|$.RequestedFunctionScalingConfig
Issue-Key: lambda|GetFunctionScalingConfig|2xx->2xx|$
Issue-Key: lambda|GetLayerVersion|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: c5b481ad243a7cab61fbb153bed187ef2deac43b

# lambda: 4 net-new wire causes - DeleteFunction answers 202, GetFunctionScalingConfig echoes RequestedFunctionScalingConfig, layerName refusal reworded

> _Note: this issue was identified against the code base at commit `c5b481ad243a7cab61fbb153bed187ef2deac43b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteFunction

## Description
Four net-new causes from the wire replay of trace set simparity-wire-aws-v1, all under the `lambda` service token and none marked ALREADY FILED or OWNED by the replay report. A fixer must close ALL FOUR before submitting.

Cause 1 of 4: DeleteFunction answers 202 Accepted instead of 204 No Content.
AWS:      Smithy: lambda DeleteFunction, DELETE /2015-03-31/functions/{FunctionName}, output DeleteFunctionResponse carries only the httpResponseCode member StatusCode (the model's literal `code` is the defaulted 200, so the wire status comes from that member). Recorded behavior: the delete of the function returns HTTP 204 with an empty body, for a plain Zip function as well as one a client tried to give a durable configuration to.
Emulator: HTTP 202 for the same DELETE. The status line is the whole divergence - no body keys differ.
Why:      a client that branches on the success status (204 == deleted, 202 == accepted-but-still-deleting, which is what an async lifecycle looks like) concludes the function is still being torn down and either polls GetFunction for a disappearance that already happened or reports the delete as incomplete. SDK waiters and CloudFormation-style resource deleters keyed on the exact no-content status mis-sequence their teardown.
Note:     in this fixture the function reaches teardown carrying a durable configuration ONLY because an earlier step of the same fixture (UpdateFunctionConfiguration adding a durable config, task#9) was wrongly accepted - that acceptance is owned by the open issue 20261218T104925Z-lambda-durable-and-tenancy-function-guards-are-not.md. The status itself is still a defect: AWS answers 204 on DeleteFunction, and the emulator must not downgrade it to 202 for any function state.
Fix:      the DeleteFunction handler's success path (the StatusCode / httpResponseCode it sets), in the lambda control-plane function handlers - it must set 204 for every successful delete rather than 202 for the asynchronous-teardown path.
Traces:   lambda-durable-config-added-to-an-existing-function-refused#teardown#12.

Cause 2 of 4: GetFunctionScalingConfig reports a RequestedFunctionScalingConfig for a version that AWS reports none for.
AWS:      Smithy: lambda GetFunctionScalingConfig, GET /2025-11-30/functions/{FunctionName}/function-scaling-config?Qualifier=, success 200; GetFunctionScalingConfigResponse members are FunctionArn, AppliedFunctionScalingConfig and RequestedFunctionScalingConfig, all optional. Recorded behavior: for the published version at this point of the fixture AWS answers 200 with AppliedFunctionScalingConfig populated and RequestedFunctionScalingConfig ABSENT (null) - the member reports an outstanding request only, not a copy of what is in force.
Emulator: 200 whose RequestedFunctionScalingConfig is present and equal to {"MinExecutionEnvironments": 3}, the applied value, where the recording has no member at all.
Why:      RequestedFunctionScalingConfig is how a client learns whether a scaling change is still outstanding. Against the emulator it is never empty, so a client that waits for it to clear (drift display, or a PutFunctionScalingConfig settle loop) sees a pending request forever and never reports the version as settled.
Fix:      the GetFunctionScalingConfig handler/serializer and the scaling-config state it reads - RequestedFunctionScalingConfig must be emitted only while a requested configuration has not yet been applied, not mirrored from the applied configuration.
Related:  the open issue 20261223T092349Z-lambda-getfunctionscalingconfig-omits-requestedfunctionscalingconfig-so-a-version-with.md asserts the OPPOSITE from a behavioral probe (that AWS returns a service-managed default in RequestedFunctionScalingConfig when nothing was requested). It does not cover this failure and the replay report does not mark this cluster owned by it; the recorded wire fixture for this version shows the member absent, so the two must be reconciled rather than one being assumed.
Traces:   lambda-function-scaling-config-published-version#task#15.

Cause 3 of 4: an applied scaling request is never cleared from RequestedFunctionScalingConfig.
AWS:      same operation and shape as cause 2. Recorded behavior: after PutFunctionScalingConfig on the published version, AWS converges to a 200 whose AppliedFunctionScalingConfig holds the requested minimum/maximum and whose RequestedFunctionScalingConfig is ABSENT - the request is consumed once it is in force.
Emulator: the response converges to AppliedFunctionScalingConfig equal to the requested values but keeps RequestedFunctionScalingConfig set to those same values; the fixture polled 19 times over the 180 s cap and the member was still present every time.
Why:      every settle loop written against AWS ("poll until RequestedFunctionScalingConfig is gone") never terminates against the emulator, so a deploy that waits for a scaling change to apply hangs even though the change already applied.
Fix:      the PutFunctionScalingConfig -> applied transition in the function-scaling-config state - it must drop the requested configuration when it is promoted to applied, instead of leaving both populated.
Traces:   lambda-function-scaling-config-published-version#task#18.

Cause 4 of 4: the over-length layerName refusal on GetLayerVersion is worded by the emulator rather than as AWS words it.
AWS:      Smithy: lambda GetLayerVersion, GET /2018-10-31/layers/{LayerName}/versions/{VersionNumber}; LayerName targets LayerNameOrArn with @length min 1 max 2048 and pattern ^(arn:(aws[a-zA-Z-]*)?:lambda:<region>:<account>:layer:[a-zA-Z0-9-_]{1,140}|[a-zA-Z0-9-_]{1,140})$ - a bare name longer than 140 characters is inside the 2048 label bound but outside the pattern. Recorded behavior: AWS answers HTTP 400 with a message whose FIXED text is "<n> validation error detected: Value '<layerName>' at 'layerName' failed to satisfy constraint: " followed by the constraint clause the model's layerName restriction yields; the VARIABLE parts are the rejected label echoed from the request path and the member name 'layerName'.
Emulator: also HTTP 400, but $.message carries different text for the same request - the status matches and only the message diverges, for both the first and the second over-length probe in the fixture. (The replay report truncates both compared strings inside the echoed 2000+ character label, so the diverging constraint clause is not quotable from the report; re-replaying the fixture step shows the recorded sentence in full.)
Why:      a client (or an operator reading a log) that matches on AWS's validation sentence to tell a malformed layer name from a missing one gets emulator-authored prose, so the refusal is not recognisable and over-length names are misclassified.
Fix:      the GetLayerVersion input validation for the layerName path label - the refusal must be rendered with AWS's validation-error sentence and the constraint clause AWS derives from the layerName restriction, with the rejected label echoed from the request, instead of the emulator's own constraint wording.
Traces:   lambda-get-layer-version-name-length-edge#task#3, lambda-get-layer-version-name-length-edge#task#4.

## Evidence
Replay of trace set simparity-wire-aws-v1 (342 fixtures, 3501 steps, 3458 passed, 43 mismatched, score 98.8%, emulator_up=true, bootstrap_signal=false). The four clusters below are the only mismatches with an empty `stub_path` AND an empty `owned_by`.

Cause 1 - fixture lambda-durable-config-added-to-an-existing-function-refused, step teardown#12, operation DeleteFunction:
  divergence_key service=lambda|DeleteFunction|status=204->202|keys=status
  Expected: HTTP 204. Actual: HTTP 202. detail: "status: expected 204, got 202".

Cause 2 - fixture lambda-function-scaling-config-published-version, step task#15, operation GetFunctionScalingConfig:
  divergence_key service=lambda|GetFunctionScalingConfig|status=200->200|keys=$.RequestedFunctionScalingConfig
  detail: "$.RequestedFunctionScalingConfig: type_mismatch (expected None, got {'MinExecutionEnvironments': 3})".

Cause 3 - fixture lambda-function-scaling-config-published-version, step task#18, operation GetFunctionScalingConfig:
  divergence_key service=lambda|GetFunctionScalingConfig|status=200->200|keys=$,$.RequestedFunctionScalingConfig
  detail: "$: poll capped at 180s (expected {'AppliedFunctionScalingConfig': {'MaxExecutionEnvironments': 2, 'MinExecutionEnvironments': 1}, 'FunctionArn': <arn>, 'RequestedFunctionScalingConfig': None}, got {'FunctionArn': <arn>, 'AppliedFunctionScalingConfig': {'MinExecutionEnvironments': 1, 'MaxExecutionEnvironments': 2}, 'RequestedFunctionScalingConfig': {'MinExecutionEnvironments': 1, 'MaxExecutionEnvironments': 2}})" and "$.RequestedFunctionScalingConfig: poll: still present after 19 attempt(s)". The function ARN and version in the recorded response are per-run values and are not part of the requirement; the leftover member is.

Cause 4 - fixture lambda-get-layer-version-name-length-edge, steps task#3 and task#4, operation GetLayerVersion:
  divergence_key service=lambda|GetLayerVersion|status=400->400|keys=$.message
  detail: "$.message: value_mismatch (expected \"1 validation error detected: Value 'zzzz...<label of over 140 'z' characters>...\" ...)" - both sides answer 400 and only $.message differs; the report's detail string is cut off inside the echoed label, so the diverging constraint clause is reproduced by re-replaying the step rather than quoted here.

## Steps to Reproduce
1. Clone the repo, boot the emulator built from it, and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Cause 1: create a Zip function, then DELETE /2015-03-31/functions/<name> (fixture lambda-durable-config-added-to-an-existing-function-refused, step teardown#12). Observe HTTP 202; AWS answers 204 with an empty body.
3. Cause 2: create a Managed Instances function, publish a version, and GET /2025-11-30/functions/<name>/function-scaling-config?Qualifier=<version> (fixture lambda-function-scaling-config-published-version, step task#15). Observe RequestedFunctionScalingConfig present and equal to the applied configuration; the recording has no such member.
4. Cause 3: PutFunctionScalingConfig on that published version, then poll GetFunctionScalingConfig until the request is applied (same fixture, step task#18). Observe AppliedFunctionScalingConfig converge to the requested values while RequestedFunctionScalingConfig stays populated through the 180 s / 19-attempt poll; AWS drops it once applied.
5. Cause 4: GET /2018-10-31/layers/<label of more than 140 but fewer than 2048 characters matching [a-zA-Z0-9-_]>/versions/1 (fixture lambda-get-layer-version-name-length-edge, steps task#3 and task#4). Both answer 400; compare $.message with the recorded validation sentence "<n> validation error detected: Value '<label>' at 'layerName' failed to satisfy constraint: ...".
