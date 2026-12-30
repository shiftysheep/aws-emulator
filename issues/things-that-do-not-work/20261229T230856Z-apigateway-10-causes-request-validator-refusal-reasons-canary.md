Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway.body-validator-member-count-bounds-refuse-one-outside-rejected apigateway.body-validator-not-keyword-refuses-a-body-matching-the-excluded-schema-rejected apigateway.body-validator-pattern-properties-refuse-a-member-no-pattern-admits-rejected apigateway.body-validator-property-dependency-refuses-a-card-without-its-cvv-rejected apigateway.create-deployment-canary-percent-above-hundred-rejected apigateway.create-deployment-canary-percent-below-zero-rejected apigateway.create-deployment-hyphenated-stage-variable-name-rejected apigateway.create-deployment-stage-variable-value-past-512-characters-rejected-leaves-a-stageless-deployment apigateway.create-deployment-with-101-stage-variables-rejected-leaves-a-stageless-deployment apigateway.delete-deployment-held-only-by-a-canary-rejected apigateway.redeploy-with-hyphenated-variable-name-rejected-while-live-stage-keeps-its-snapshot apigateway.plain-redeploy-to-canary-stage-rejected-until-canary-settings-given apigateway.stage-keeps-enforcing-a-deleted-request-validator-until-redeployed apigateway.token-authorizer-identity-source-update-enforced-only-after-redeploy apigateway.put-method-members-read-back-by-get-method-and-get-resource apigateway.second-braced-path-part-under-one-parent-rejected apigateway.update-integration-unknown-passthrough-behavior-rejected-lowercase-accepted
Issue-Shape-Id: com.amazonaws.apigateway#BackplaneControlService
Issue-Key: apigateway.body-validator-member-count-bounds-refuse-one-outside-rejected|run#26|AssertionError|assert json.loads(text) == {"reason": f"[{_FEW_REASON}]"}, (
Issue-Key: apigateway.body-validator-not-keyword-refuses-a-body-matching-the-excluded-schema-rejected|run#21|AssertionError|assert json.loads(text) == {"reason": f"[{_REASON}]"}, (
Issue-Key: apigateway.body-validator-pattern-properties-refuse-a-member-no-pattern-admits-rejected|run#21|AssertionError|assert json.loads(text) == {"reason": f"[{_REASON}]"}, (
Issue-Key: apigateway.body-validator-property-dependency-refuses-a-card-without-its-cvv-rejected|run#23|AssertionError|assert json.loads(text) == {"reason": f"[{_REASON}]"}, (
Issue-Key: apigateway.create-deployment-canary-percent-above-hundred-rejected|run#19|AssertionError|assert got == want, f"percentTraffic 100.5 answered {got!r}, expected {want!r}"
Issue-Key: apigateway.create-deployment-canary-percent-below-zero-rejected|run#20|AssertionError|assert (code, message) == (
Issue-Key: apigateway.create-deployment-hyphenated-stage-variable-name-rejected|run#24|AssertionError|assert control in kept and len(stray) == 1, (
Issue-Key: apigateway.create-deployment-stage-variable-value-past-512-characters-rejected-leaves-a-stageless-deployment|run#29|AssertionError|assert before <= after and len(orphan) == 1, (
Issue-Key: apigateway.create-deployment-with-101-stage-variables-rejected-leaves-a-stageless-deployment|run#30|AssertionError|assert before <= after and len(orphan) == 1, (
Issue-Key: apigateway.delete-deployment-held-only-by-a-canary-rejected|run#23|AssertionError|assert got == want, f"deleting the canary's deployment answered {got!r}, expected {want!r}"
Issue-Key: apigateway.redeploy-with-hyphenated-variable-name-rejected-while-live-stage-keeps-its-snapshot|run#26|AssertionError|assert (live["deploymentId"], live.get("variables")) == (second, {"tint_name": "coral"}), (
Issue-Key: apigateway.plain-redeploy-to-canary-stage-rejected-until-canary-settings-given|_refusal#20|AssertionError|raise AssertionError(f"the call was expected to be refused but answered {result!r}")
Issue-Key: apigateway.stage-keeps-enforcing-a-deleted-request-validator-until-redeployed|run#31|AssertionError|assert (status, json.loads(text)) == (400, BODY_REFUSAL), (
Issue-Key: apigateway.token-authorizer-identity-source-update-enforced-only-after-redeploy|run#39|AssertionError|assert held == [(_REFUSED, _OPENED)] * 3, (
Issue-Key: apigateway.put-method-members-read-back-by-get-method-and-get-resource|run#12|AssertionError|assert re.fullmatch(r"[a-z0-9]{6}", validator_id), (
Issue-Key: apigateway.second-braced-path-part-under-one-parent-rejected|_refusal#9|AssertionError|raise AssertionError(f"the call was expected to be refused but answered {answer!r}")
Issue-Key: api-gateway|UpdateIntegration|BadRequestException
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService
Issue-Commit: c0f12349bbe60972e6f11edc1335933b8a460486

# apigateway: 10 causes — request-validator refusal reasons, canary/deployment refusal wording and atomicity, a redeploy that does not move the stage, deployment snapshots served live, the request-validator id form, a second braced path part, and lowercase passthroughBehavior

> _Note: this issue was identified against the code base at commit `c0f12349bbe60972e6f11edc1335933b8a460486`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDeployment

## Description
Ten net-new root causes in the apigateway control plane and its deployment/stage semantics. Each is independent; all must be closed before this issue is submitted.

Cause 1 of 10: $context.error.validationErrorString is emulator-authored prose, not the reason AWS's JSON-schema validator words.
AWS: when body validation fails, API Gateway's 400 refusal exposes the validator's reason through $context.error.validationErrorString, and that reason is the JSON-schema validator's own sentence for the failing keyword. The recorded reasons are, per keyword: minProperties -> 'object has too few properties (found <n> but schema requires at least <min>)'; 'not' -> 'instance matched a schema which it should not have'; patternProperties/additionalProperties -> 'object instance has properties which are not allowed by the schema: ["<member>"]'; dependencies -> 'property "<owner>" of object has missing property dependencies (schema requires ["<dep>"]; missing: ["<dep>"])'. The sentence text is fixed per keyword; <n>, <min>, <member>, <owner> and <dep> come from the request body and the model's schema. The execution log line is 'Request body does not match model schema for content type application/json: ' + that reason.
Emulator: the refusal fires with the right status, but the reason is a different sentence each time — 'minimum 2 properties required, but got 1 properties', 'not failed', "additionalProperties 'team' not allowed", "properties 'cvv' required, if 'card' property exists".
Why: the refusal body and the execution log are the only way a caller learns WHICH schema keyword rejected the body; a client that parses or displays the reason reports something AWS never says, and a test asserting the documented wording fails against the emulator.
Fix: the JSON-schema body validator's error-reason rendering (the component that fills $context.error.validationErrorString) in the request-validation path of the data plane.
Traces: apigateway.body-validator-member-count-bounds-refuse-one-outside-rejected, apigateway.body-validator-not-keyword-refuses-a-body-matching-the-excluded-schema-rejected, apigateway.body-validator-pattern-properties-refuse-a-member-no-pattern-admits-rejected, apigateway.body-validator-property-dependency-refuses-a-card-without-its-cvv-rejected.

Cause 2 of 10: CreateDeployment's out-of-range canarySettings.percentTraffic refusal carries the wrong message.
AWS: Smithy models CreateDeployment.canarySettings as DeploymentCanarySettings and the refusal as BadRequestException (httpError 400). A percentTraffic outside 0.0-100.0 is refused 400 BadRequestException with message 'Invalid deployment content specified.CanaryPercentageTraffic should be between 0.0 and 100.0 but was <value>' — fixed text 'Invalid deployment content specified.CanaryPercentageTraffic should be between 0.0 and 100.0 but was ', with <value> the percentTraffic from the request (note AWS's own missing space after the first period).
Emulator: both the above-100 and the below-0 cases answer BadRequestException 'Invalid traffic settings for stage canary. Must be between 0 and 100' — emulator prose that also names the stage instead of the value.
Why: a client matching the refusal text to distinguish a bad canary percentage from other deployment-content refusals cannot, and the message does not echo the offending value.
Fix: the canarySettings validation message in the CreateDeployment handler.
Traces: apigateway.create-deployment-canary-percent-above-hundred-rejected, apigateway.create-deployment-canary-percent-below-zero-rejected.

Cause 3 of 10: a CreateDeployment refused for a bad stage variable leaves NO deployment, where AWS leaves a stageless one.
AWS: CreateDeployment creates the deployment first and only then applies the stage/stage-variable part of the request; when the stage part is refused (a hyphenated variable name, a value longer than 512 characters, or a 101st variable) the 400 BadRequestException is returned but the deployment that was already created remains and GetDeployments lists it with no stage pointing at it.
Emulator: after each such refusal GetDeployments still lists only the pre-existing control deployment — no deployment was added.
Why: a client that reconciles or garbage-collects deployments after a failed deploy sees a different estate than AWS leaves: AWS's orphan deployment counts against the per-API deployment quota and must be cleaned up, and tooling that asserts the orphan exists concludes the refusal did not happen.
Fix: the ordering/atomicity of the CreateDeployment handler — mint and persist the deployment before validating the stage and its variables.
Traces: apigateway.create-deployment-hyphenated-stage-variable-name-rejected, apigateway.create-deployment-stage-variable-value-past-512-characters-rejected-leaves-a-stageless-deployment, apigateway.create-deployment-with-101-stage-variables-rejected-leaves-a-stageless-deployment.

Cause 4 of 10: DeleteDeployment's refusal for a deployment held only by a stage's CANARY uses the plain-stage message.
AWS: deleting a deployment that no stage points at directly but that a stage's canarySettings.deploymentId holds is refused 400 BadRequestException with 'Active stages with canary settings pointing to this deployment must be moved or deleted' — the 'with canary settings' clause is what distinguishes it from the plain-stage refusal.
Emulator: the refusal is 'Active stages pointing to this deployment must be moved or deleted'.
Why: a caller cannot tell from the refusal whether it must move a stage or remove a canary, so an automated remediation targets the wrong thing.
Fix: the in-use check in the DeleteDeployment handler — a canary hold must produce its own message.
Traces: apigateway.delete-deployment-held-only-by-a-canary-rejected.

Cause 5 of 10: CreateDeployment naming an EXISTING stage does not move the stage to the new deployment or apply the request's variables.
AWS: CreateDeployment with stageName naming a live stage redeploys it: the stage's deploymentId becomes the new deployment's id and the request's variables replace the stage's variables, and the stage immediately serves the new snapshot.
Emulator: after an accepted CreateDeployment(restApiId, stageName='live', variables={'tint_name': 'coral'}) that returned a new id, GetStage still reads the FIRST deployment id and the previous variables {'tint_name': 'teal'}.
Why: a redeploy appears to succeed but nothing changes — the stage keeps serving the old snapshot and the old variables forever, so every deploy-then-verify workflow silently no-ops.
Fix: the stage-update path of the CreateDeployment handler (move deploymentId and replace variables when stageName names an existing stage).
Traces: apigateway.redeploy-with-hyphenated-variable-name-rejected-while-live-stage-keeps-its-snapshot.

Cause 6 of 10: CreateDeployment to a stage that has canarySettings is accepted without canarySettings, where AWS refuses it.
AWS: a stage carrying canarySettings cannot be redeployed by a plain CreateDeployment that names no canarySettings; the call is refused with BadRequestException until canary settings are given (or the canary removed).
Emulator: the call is accepted — HTTP 201 with a fresh deployment id and createdDate.
Why: a client can silently blow away or bypass a canary's traffic split by issuing an ordinary redeploy, which AWS prevents; the safety the refusal provides is absent.
Fix: the canary precondition check in the CreateDeployment handler.
Traces: apigateway.plain-redeploy-to-canary-stage-rejected-until-canary-settings-given.

Cause 7 of 10: a deployed stage serves the LIVE API configuration instead of its deployment snapshot, so validator deletions and authorizer edits take effect without a redeploy.
AWS: a stage serves the immutable snapshot its deployment captured. Deleting a request validator that the deployed method references leaves the stage still enforcing it (an invalid body is still refused 400 with the deployed gateway response) until a new deployment is made; changing a TOKEN authorizer's identitySource likewise leaves the stage enforcing the OLD header until the API is redeployed, so before the redeploy the old header opens the route and the new one is refused 401 UnauthorizedException.
Emulator: with the validator deleted and no redeploy, the invalid body was served 200 '{"queued": true}' instead of the deployed 400 {'message': 'Invalid request body'}. With the authorizer's identitySource changed and no redeploy, the NEW header already opened the route (200) and the OLD header was refused 401 — the reverse of the deployed snapshot, on all three repeats.
Why: the deployment boundary does not exist: every control-plane edit is live on every stage at once, so a caller cannot stage a change, cannot roll back by pointing a stage at an older deployment, and a canary or multi-stage estate cannot hold two configurations at once.
Fix: the deployment snapshot in the data-plane request path — resolve methods, validators and authorizers from the stage's deployment snapshot, not from current API state.
Traces: apigateway.stage-keeps-enforcing-a-deleted-request-validator-until-redeployed, apigateway.token-authorizer-identity-source-update-enforced-only-after-redeploy.

Cause 8 of 10: CreateRequestValidator returns a 10-character id where AWS mints a 6-character one.
AWS: Smithy types RequestValidator.id as String with no pattern, so this is recorded behavior: API Gateway mints request-validator ids in the same 6-character lowercase-alphanumeric form it uses for resource and deployment ids ([a-z0-9]{6}); only a REST API id is 10 characters.
Emulator: CreateRequestValidator answered the id '8s3wsbq8yz' — 10 characters.
Why: a client or test that recognises an API Gateway id by its width (6 for a child object, 10 for an API) mis-classifies the value, and any fixture keyed on the id form breaks.
Fix: the id generator used by the CreateRequestValidator handler.
Traces: apigateway.put-method-members-read-back-by-get-method-and-get-resource.

Cause 9 of 10: CreateResource accepts a SECOND, differently-named braced path part under one parent.
AWS: a resource may have only one path-parameter child; creating '{title}' under a parent that already has a different braced child (e.g. '{id}') is refused with BadRequestException.
Emulator: the call is accepted — HTTP 201 with the new resource ('id', 'parentId', 'pathPart': '{title}', 'path': '/shelf/{title}').
Why: the API is left in a state AWS cannot represent: two sibling path parameters under one parent make routing ambiguous, and a template or import that AWS would reject is accepted and then serves unpredictably.
Fix: the sibling path-part validation in the CreateResource handler.
Traces: apigateway.second-braced-path-part-under-one-parent-rejected.

Cause 10 of 10: UpdateIntegration refuses a KNOWN passthroughBehavior spelled in lower case.
AWS: Smithy types Integration.passthroughBehavior as a plain String (not an enum), and API Gateway accepts a known value in any case, storing and reporting it in the enum's own spelling: patching passthroughBehavior to 'when_no_match' is accepted and GetIntegration then reads 'WHEN_NO_MATCH', which the stage serves. Only an unknown value is refused, with 'Invalid PassthroughBehavior specified. Valid options are WHEN_NO_MATCH,NEVER,WHEN_NO_TEMPLATES'.
Emulator: the lowercase 'when_no_match' patch is refused with exactly that unknown-value message (400 BadRequestException), so a legal update cannot be made.
Why: a client or IaC provider that sends the lower-case spelling (or any non-canonical case) cannot change the passthrough behaviour at all; the integration stays on its old value and the stage keeps answering 415.
Fix: the passthroughBehavior parsing/normalisation in the UpdateIntegration handler (case-insensitive match, stored canonically).
Traces: apigateway.update-integration-unknown-passthrough-behavior-rejected-lowercase-accepted.

## Evidence
All failures are from the behavioral suite's apigateway service, run against the emulator in this checkout.

Cause 1 — AssertionError: one member was refused with '{"reason": "[minimum 2 properties required, but got 1 properties]"}', expected the reason [object has too few properties (found 1 but schema requires at least 2)]; a body carrying legacyId was refused with '{"reason": "[not failed]"}', expected [instance matched a schema which it should not have]; a member outside every pattern was refused with '{"reason": "[additionalProperties 'team' not allowed]"}', expected [object instance has properties which are not allowed by the schema: ["team"]]; card without cvv was refused with '{"reason": "[properties 'cvv' required, if 'card' property exists]"}', expected [property "card" of object has missing property dependencies (schema requires ["cvv"]; missing: ["cvv"])].
Cause 2 — AssertionError: percentTraffic 100.5 answered ('BadRequestException', 'Invalid traffic settings for stage canary. Must be between 0 and 100'), expected ('BadRequestException', 'Invalid deployment content specified.CanaryPercentageTraffic should be between 0.0 and 100.0 but was 100.5'); percentTraffic -0.5 answered 'BadRequestException' 'Invalid traffic settings for stage canary. Must be between 0 and 100'.
Cause 3 — AssertionError: after the refusal GetDeployments lists ['<control-id>']; expected the control and one more; AssertionError: after the refused CreateDeployment GetDeployments kept 1 of 1 deployments and added 0, expected one added (both the 512-character-value and the 101-variable checks).
Cause 4 — AssertionError: deleting the canary's deployment answered ('BadRequestException', 'Active stages pointing to this deployment must be moved or deleted'), expected ('BadRequestException', 'Active stages with canary settings pointing to this deployment must be moved or deleted').
Cause 5 — AssertionError: after the accepted redeploy stage 'live' reads '<first-deployment-id>' with {'tint_name': 'teal'} (expected the second deployment id and {'tint_name': 'coral'}).
Cause 6 — AssertionError: the call was expected to be refused but answered {'ResponseMetadata': {'HTTPStatusCode': 201, ...}, 'id': '<new-id>', 'createdDate': ...}.
Cause 7 — AssertionError: with the validator deleted but no redeploy, the invalid parcel got 200 '{"queued": true}', expected the deployed 400 {'message': 'Invalid request body'}; AssertionError: before the redeploy (X-Pass-B only, X-Pass-A only) answered [((200, None, {'vault': 'open'}), (401, 'UnauthorizedException', {'message': 'Unauthorized'})), ... x3] — expected the refusal on the new header and the open on the old one.
Cause 8 — AssertionError: CreateRequestValidator returned the id '8s3wsbq8yz' (expected [a-z0-9]{6}).
Cause 9 — AssertionError: the call was expected to be refused but answered {'ResponseMetadata': {'HTTPStatusCode': 201, ...}, 'id': '<id>', 'parentId': '<parent>', 'pathPart': '{title}', 'path': '/shelf/{title}'}.
Cause 10 — botocore.errorfactory.BadRequestException: An error occurred (BadRequestException) when calling the UpdateIntegration operation: Invalid PassthroughBehavior specified. Valid options are WHEN_NO_MATCH,NEVER,WHEN_NO_TEMPLATES — raised for the legal lower-case value 'when_no_match'.

## Steps to Reproduce
1. Clone the repo and run the behavioral suite (run_behavioral_suite).
2. Re-replay the checks listed in trace_ids; all are under the '### apigateway' heading.
3. Minimal repros per cause:
   - Cause 1: create a model with minProperties/maxProperties, 'not', patternProperties or dependencies; attach a body request validator; set a gateway-response template '{"reason": "$context.error.validationErrorString"}'; deploy; POST a body that violates each keyword and read the reason.
   - Cause 2: CreateDeployment(restApiId, stageName='canary', canarySettings={'percentTraffic': 100.5}) and again with -0.5; read code and message.
   - Cause 3: with one existing deployment, CreateDeployment(stageName=..., variables={'a-b': 'x'}) / a value longer than 512 characters / 101 variables; after the 400, call GetDeployments.
   - Cause 4: create a stage whose canarySettings point at deployment D and whose own deploymentId is another; DeleteDeployment(D) and read the message.
   - Cause 5: CreateDeployment(stageName='live', variables={'tint_name':'teal'}), then CreateDeployment(stageName='live', variables={'tint_name':'coral'}); call GetStage.
   - Cause 6: create a stage with canarySettings, then CreateDeployment(restApiId, stageName=<that stage>) with no canarySettings.
   - Cause 7: deploy a method with a body request validator, DeleteRequestValidator, then POST an invalid body without redeploying; and deploy a TOKEN authorizer on identitySource method.request.header.X-Pass-A, UpdateAuthorizer to X-Pass-B, then call with each header before redeploying.
   - Cause 8: CreateRequestValidator and inspect the returned id's form.
   - Cause 9: CreateResource pathPart '{id}' under a parent, then CreateResource pathPart '{title}' under the same parent.
   - Cause 10: PutIntegration(passthroughBehavior='NEVER'), then UpdateIntegration with patchOperations replacing /passthroughBehavior with 'when_no_match'.
