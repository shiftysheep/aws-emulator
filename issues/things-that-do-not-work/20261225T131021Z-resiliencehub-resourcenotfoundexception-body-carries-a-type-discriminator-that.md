Issue-Source: trace-sweep-divergence
Issue-Trace: resiliencehub-grouping-recommendation-task-refusals
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: resiliencehub-grouping-recommendation-task-refusals
Issue-Shape-Id: com.amazonaws.resiliencehub#AwsResilienceHub
Issue-Key: resiliencehub|StartResourceGroupingRecommendationTask|4xx->4xx|$.__type
Issue-Key: resiliencehub|DescribeApp|4xx->4xx|$.__type
Issue-Finder-Service: com.amazonaws.resiliencehub#AwsResilienceHub
Issue-Trace-Services: com.amazonaws.resiliencehub#AwsResilienceHub
Issue-Commit: 9b7c7f525f72747c43a9bf2e2a9e58892383a468

# resiliencehub ResourceNotFoundException body carries a __type discriminator that diverges from AWS

> _Note: this issue was identified against the code base at commit `9b7c7f525f72747c43a9bf2e2a9e58892383a468`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartResourceGroupingRecommendationTask

## Description
Two causes, one root fault: every 404 ResourceNotFoundException this service serves carries a JSON body member `__type` whose value does not agree with the recorded AWS response for the same refusal. The status (404), the error class and the `message` all match on both steps — `$.__type` is the ONLY diverging key in both clusters — so the fault is in the shared restJson1 error-serialization path this service's error channel runs through, not in either handler's decision to refuse.

Cause 1 of 2: StartResourceGroupingRecommendationTask for an appArn this service holds no application under (fixture resiliencehub-grouping-recommendation-task-refusals, step task#2).
  AWS: Smithy: StartResourceGroupingRecommendationTask models ResourceNotFoundException (errorKind client, httpError 404) with members message/resourceId/resourceType; the service's only protocol is restJson1 (service_info: protocols [restJson1]), in which the error SHAPE is carried by the `x-amzn-errortype` response header, not by a body member — the model declares no `__type` member on ResourceNotFoundException. Recorded behavior only for the body itself: the recorded AWS 404 body for this refusal does not carry the value the emulator puts in `__type` (the harness has no asserted value for that key). Required parts: HTTP 404; error code ResourceNotFoundException; message fixed text "App not found for appArn <appArn>" with the appArn taken from the request.
  Emulator: answers 404 with `$.__type` = "ResourceNotFoundException" (replay detail: `$.__type: value_mismatch (expected '<shaped-not-asserted>', got 'ResourceNotFoundException')`).
  Why: a client (or a proxy/recorder) that reads the body discriminator sees a field AWS does not state in that form; error bodies that carry an extra/differently-spelled discriminator break byte-level body comparison, strict body schema validation, and any consumer that trusts the body shape over the `x-amzn-errortype` header.
  Fix: the restJson1 error serializer behind this service's error channel (crate::scaffolded / the shared smithy-server-runtime error rendering), not the operation handler — the handler already picks the right error class and wording.
  Traces: resiliencehub-grouping-recommendation-task-refusals#task#2.

Cause 2 of 2: DescribeApp for an appArn this service holds no application under, during the fixture's teardown (fixture resiliencehub-grouping-recommendation-task-refusals, step teardown#10).
  AWS: Smithy: DescribeApp models ResourceNotFoundException (client, httpError 404), restJson1, same shape with no `__type` member. Required parts: HTTP 404; error code ResourceNotFoundException; message fixed text "App not found for appArn <appArn>" with the appArn taken from the request.
  Emulator: answers 404 with `$.__type` = "ResourceNotFoundException" (replay detail: `$.__type: value_mismatch (expected '<shaped-not-asserted>', got 'ResourceNotFoundException')`).
  Why: same as cause 1 — the refusal is correct but its serialized body is not the body AWS returns, so this reproduces on EVERY 404 of this service and not just on these two operations.
  Fix: same shared error serializer; both causes close together, but each must be re-replayed because they are separate recorded steps on separate operations.
  Traces: resiliencehub-grouping-recommendation-task-refusals#teardown#10.

Neither cause is owned by an existing issue: the only open resiliencehub-family issues (20261113T163326Z-resiliencehubv2-tagresource-..., 20261221T110232Z-resiliencehubv2-gettesttemplate-...) are against resiliencehubv2 operations and carry no replay key for these steps.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up, /__admin/health 200, 99 steps, 87 passed, 12 mismatched).

Cause 1 — divergence_key service=resiliencehub|StartResourceGroupingRecommendationTask|status=404->404|keys=$.__type
  fixture resiliencehub-grouping-recommendation-task-refusals, step task#2
  expected_status 404, actual_status 404
  detail: $.__type: value_mismatch (expected '<shaped-not-asserted>', got 'ResourceNotFoundException')

Cause 2 — divergence_key service=resiliencehub|DescribeApp|status=404->404|keys=$.__type
  fixture resiliencehub-grouping-recommendation-task-refusals, step teardown#10
  expected_status 404, actual_status 404
  detail: $.__type: value_mismatch (expected '<shaped-not-asserted>', got 'ResourceNotFoundException')

In both clusters `$.__type` is the only reported key, so the 404 status, the error class and the `message` (services/service-com-amazonaws-resiliencehub-awsresiliencehub/src/state.rs:1916, `app_not_found_message` = "App not found for appArn {app_arn}") agree with the recording; only the body discriminator diverges.
Handlers that raise it: src/ops/start_resource_grouping_recommendation_task.rs:233 (`app_not_found`) and the equivalent in the DescribeApp handler.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture resiliencehub-grouping-recommendation-task-refusals.
2. Step task#2: POST /start-resource-grouping-recommendation-task with an `appArn` for an application that was never created (or was deleted). Observe 404 and a response body containing "__type": "ResourceNotFoundException" alongside the expected "message": "App not found for appArn <appArn>".
3. Step teardown#10: POST /describe-app with the same non-existent `appArn`. Observe the same extra/diverging `__type` member in the 404 body.
4. Compare each body against the recorded AWS response: the status, error code and message agree; only `$.__type` differs.
