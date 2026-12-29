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
Issue-Commit: f657db8329a624108754998c7208f741cc4f4193

# resiliencehub 404 ResourceNotFoundException bodies still serialize __type as the bare shape name

> _Note: this issue was identified against the code base at commit `f657db8329a624108754998c7208f741cc4f4193`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartResourceGroupingRecommendationTask

## Description
Two causes, one root fault: every 404 ResourceNotFoundException this service serves carries a JSON body discriminator `__type` whose value does not agree with the discriminator the recorded AWS response for the same refusal carries. In both clusters `$.__type` is the ONLY diverging key — the 404 status, the error class and the `message` all match the recording — so the fault lives in the shared restJson1 error-serialization path this service's error channel renders through, not in either handler's decision to refuse. This is NOT owned by any open issue: the only open resiliencehub-family issues are 20261228T022732Z-resiliencehub-resolveappversionresources-mints-a-resolutionid-whose-shape-diverges (a 200 `$.resolutionId` cluster) and 20261113T163326Z-resiliencehubv2-tagresource-empty-response-omits-the-content-length (a different service), neither of which carries a replay key for these 404 steps. Earlier issues on this same body discriminator (e.g. 20261225T131021Z-resiliencehub-resourcenotfoundexception-body-carries-a-type-discriminator-that, 20261207T222451Z-resiliencehub-404-refusal-bodies-carry-a-type-discriminator) are RESOLVED and therefore cover nothing: the replay still reports both clusters diverging on `$.__type`, so the discriminator is still not the one AWS serializes.

Cause 1 of 2: StartResourceGroupingRecommendationTask for an `appArn` this service holds no application under (fixture resiliencehub-grouping-recommendation-task-refusals, step task#2).
  AWS: Smithy: StartResourceGroupingRecommendationTask (restJson1, POST /start-resource-grouping-recommendation-task, success 200) models ResourceNotFoundException (errorKind client, httpError 404) with members message (String500, @length 1..500), resourceId and resourceType; the shape declares NO `__type` member, so whatever the body discriminator is, it is a protocol artifact of restJson1 error serialization and not a modeled field. Recorded behavior only for the discriminator's form: the recorded AWS 404 body DOES carry a `__type`, and the harness classifies its value as a shaped, non-asserted value that the emulator's value does not match — i.e. AWS does not spell it as the bare exception name. Hypothesis: restJson1 serializes the discriminator in its namespaced shape-id form (`com.amazonaws.resiliencehub#ResourceNotFoundException`), which is why a bare `ResourceNotFoundException` falls outside the recorded shape class. The rest of the refusal is a requirement and is unchanged: HTTP 404, error code ResourceNotFoundException, and message whose fixed text is "App not found for appArn " followed by the `appArn` taken from the request (the ARN itself is a per-request value, not part of the template).
  Emulator: answers 404 with `$.__type` = "ResourceNotFoundException" (replay detail: `$.__type: value_mismatch (expected '<shaped-not-asserted>', got 'ResourceNotFoundException')`).
  Why: a client, proxy or recorder that reads the body discriminator rather than the `x-amzn-errortype` header sees a discriminator in a form AWS does not emit; strict body-schema validation and byte-level body comparison against a recorded AWS error fail, and any consumer that keys error dispatch off the namespaced discriminator does not recognise the exception at all.
  Fix: the shared restJson1 error serializer behind this service's error channel — the `__type` value is taken from `OperationError::shape_name` (see the comment in services/service-com-amazonaws-resiliencehub-awsresiliencehub/src/scaffolded.rs:65-69: "The wire `__type` / `<Code>` comes from `OperationError::shape_name`"), not from the operation handler, which already picks the right error class and wording.
  Traces: resiliencehub-grouping-recommendation-task-refusals#task#2.

Cause 2 of 2: DescribeApp for an `appArn` this service holds no application under, during the fixture's teardown (fixture resiliencehub-grouping-recommendation-task-refusals, step teardown#10).
  AWS: Smithy: DescribeApp (restJson1, POST /describe-app, success 200) models the same ResourceNotFoundException (client, httpError 404), again with no `__type` member. Recorded behavior only: the recorded AWS 404 body's `__type` is a shaped value the emulator's bare exception name does not match. Required parts: HTTP 404, error code ResourceNotFoundException, message fixed text "App not found for appArn " plus the request's `appArn`.
  Emulator: answers 404 with `$.__type` = "ResourceNotFoundException" (replay detail: `$.__type: value_mismatch (expected '<shaped-not-asserted>', got 'ResourceNotFoundException')`).
  Why: same consequence as cause 1, on a read operation — and because both operations share one serializer, this reproduces on EVERY 404 this service serves, not only on these two steps.
  Fix: the same shared restJson1 error serializer; the two causes close together, but each is a separate recorded step on a separate operation and must be re-replayed individually.
  Traces: resiliencehub-grouping-recommendation-task-refusals#teardown#10.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up — /__admin/health answered 200 and the data listener accepts; 9 fixtures replayed, 99 steps, 87 passed, 12 mismatched, 0 errored, 0 blocked, score 87.9%).

Cause 1 — divergence_key: service=resiliencehub|StartResourceGroupingRecommendationTask|status=404->404|keys=$.__type
  representative: fixture resiliencehub-grouping-recommendation-task-refusals, step task#2
  affected (1): resiliencehub-grouping-recommendation-task-refusals#task#2
  expected_status 404, actual_status 404; verdict mismatch
  detail: $.__type: value_mismatch (expected '<shaped-not-asserted>', got 'ResourceNotFoundException')

Cause 2 — divergence_key: service=resiliencehub|DescribeApp|status=404->404|keys=$.__type
  representative: fixture resiliencehub-grouping-recommendation-task-refusals, step teardown#10
  affected (1): resiliencehub-grouping-recommendation-task-refusals#teardown#10
  expected_status 404, actual_status 404; verdict mismatch
  detail: $.__type: value_mismatch (expected '<shaped-not-asserted>', got 'ResourceNotFoundException')

In both clusters `$.__type` is the only reported key, so the 404 status, the error code and the `message` agree with the recording; only the body discriminator diverges. Neither cluster carries a stub_path and neither carries an owned_by, so neither is already filed.

Emulator source backing the diagnosis:
  services/service-com-amazonaws-resiliencehub-awsresiliencehub/src/ops/start_resource_grouping_recommendation_task.rs:187-189 and 233-242 — the handler raises ResourceNotFoundException with message `crate::state::app_not_found_message(app_arn)`, resourceId = the requested appArn and resourceType = "App"; the handler itself writes no discriminator.
  services/service-com-amazonaws-resiliencehub-awsresiliencehub/src/scaffolded.rs:65-69 — documents that the wire `__type` is rendered from `OperationError::shape_name` by the shared runtime, which is where the bare exception name comes from.
  Smithy model: ResourceNotFoundException = com.amazonaws.resiliencehub#ResourceNotFoundException (client, 404), members message/resourceId/resourceType only.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture resiliencehub-grouping-recommendation-task-refusals.
2. Step task#2: POST /start-resource-grouping-recommendation-task with an `appArn` for an application this service holds none of (never created, or already deleted). Observe HTTP 404 with a body containing "__type": "ResourceNotFoundException" alongside the expected "message": "App not found for appArn <appArn>".
3. Step teardown#10: POST /describe-app with the same non-existent `appArn`. Observe HTTP 404 with the same bare "__type": "ResourceNotFoundException".
4. Compare each body against the recorded AWS response: the status, the error code and the message agree; only `$.__type` differs, because AWS's discriminator is not the bare exception name.
5. Both steps must be re-replayed after a fix: they are separate recorded steps on separate operations that happen to share the error serializer.
