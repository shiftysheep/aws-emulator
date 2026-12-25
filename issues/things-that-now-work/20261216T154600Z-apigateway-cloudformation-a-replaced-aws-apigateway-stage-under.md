Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__cloudformation.cfn-apigateway-stage-in-place-variables-retained-api-move-then-not-found
Issue-Key: apigateway__cloudformation.cfn-apigateway-stage-in-place-variables-retained-api-move-then-not-found|run#24|AssertionError|assert old_rows == [("DELETE_SKIPPED", "")], (
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.cloudformation#CloudFormation
Issue-Commit: b2a21c15c5343a3c3dd9cd3448abe1da2e31c70e

# apigateway__cloudformation: a replaced AWS::ApiGateway::Stage under UpdateReplacePolicy Retain emits no DELETE_SKIPPED event

> _Note: this issue was identified against the code base at commit `b2a21c15c5343a3c3dd9cd3448abe1da2e31c70e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateStack

## Description
One net-new root cause. Cause count: 1 — it must be closed.

Cause 1 of 1: when a stack update replaces an AWS::ApiGateway::Stage that carries UpdateReplacePolicy: Retain (the stage's RestApiId changes, which forces replacement), CloudFormation records no delete event at all for the old resource.
AWS: a replacement under UpdateReplacePolicy: Retain creates the new resource, then records the old one as skipped rather than deleting it. DescribeStackEvents for that logical id therefore shows, in order, UPDATE_IN_PROGRESS with the 'Requested update requires replacement' reason, UPDATE_COMPLETE carrying the new physical id (for a stage, its StageName), and then exactly one delete-family event: ResourceStatus DELETE_SKIPPED with an EMPTY PhysicalResourceId. The retained stage itself stays in the old REST API and GetStage on that API still returns it. Fixed text here is the event's status token 'DELETE_SKIPPED'; the variable parts are the logical id, the stack name/id and the stage's physical id, all taken from the template and the request. recorded behavior only — CloudFormation's Smithy model types StackEvent.ResourceStatus as the ResourceStatus enum and does not state which status a retained replacement yields.
Emulator: emits the UPDATE_IN_PROGRESS/replacement and UPDATE_COMPLETE events for the stage but no DELETE_* event whatsoever — the delete-family rows for the logical id are []. The ordering assertion (the new stage completing before the old one is skipped) cannot be evaluated because the skip event does not exist.
Why: DELETE_SKIPPED is the only signal that a resource survived a replacement. A client (or a CI gate) that reads the stack's events to confirm UpdateReplacePolicy: Retain took effect sees no evidence the old stage was kept, and cannot distinguish a retained replacement from one where the retain policy was ignored and the old resource silently dropped.
Fix: the stack-update engine's replacement path where the UpdateReplacePolicy of the replaced resource is evaluated — when it is Retain, append a DELETE_SKIPPED event with an empty PhysicalResourceId for that logical id after the new resource's UPDATE_COMPLETE, instead of emitting nothing.
Traces: apigateway__cloudformation.cfn-apigateway-stage-in-place-variables-retained-api-move-then-not-found.

## Evidence
Failing behavioral check apigateway__cloudformation.cfn-apigateway-stage-in-place-variables-retained-api-move-then-not-found (verdict: mismatch), listed under '### apigateway__cloudformation' and marked neither 'ALREADY FILED' nor 'OWNED by'.

Assertion from the replay:
  File "check_apigateway__cloudformation_cfn_apigateway_stage_in_place_variables_retained_api_move_then_not_found.py", line 137, in run
    assert old_rows == [("DELETE_SKIPPED", "")]
  AssertionError: UpdateReplacePolicy Retain must skip deleting the replaced stage, the delete events of Stage were []

Expected (AWS): the Stage logical id's delete-family events are exactly [("DELETE_SKIPPED", "")] — one row, status DELETE_SKIPPED, empty physical id — ordered after the UPDATE_COMPLETE that carries the new stage's physical id.
Actual (emulator): [] — no delete-family event is recorded.

The two preceding assertions in the same step pass: the stage announces its replacement (UPDATE_IN_PROGRESS with the replacement reason) and completes as the stage name, so the replacement itself is modelled; only the skipped-delete event is missing. Stack ids, API ids and generated names in the events are per-run values and are not part of the requirement.

## Steps to Reproduce
1. git_clone(), then run_behavioral_suite().
2. CreateStack with a template holding two REST APIs (ApiA, ApiB) each with a Deployment, and one AWS::ApiGateway::Stage (StageName 'live', RestApiId: !Ref ApiA, Description, Variables) carrying UpdateReplacePolicy: Retain. Wait for CREATE_COMPLETE.
3. UpdateStack with the same template but Description/Variables changed: the stage updates in place.
4. UpdateStack again with the stage's RestApiId changed to !Ref ApiB — a replacement.
5. DescribeStackEvents and filter the events of the Stage logical id. Expect, in order: UPDATE_IN_PROGRESS (reason 'Requested update requires replacement'), UPDATE_COMPLETE with physical id 'live', then DELETE_SKIPPED with an empty PhysicalResourceId. Observed: the first two only; no DELETE_* event is recorded.
6. GetStage(restApiId=<ApiA>, stageName='live') — the retained stage must still exist.
