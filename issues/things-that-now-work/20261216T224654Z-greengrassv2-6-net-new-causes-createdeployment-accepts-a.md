Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: greengrassv2.create-deployment-malformed-configuration-merge-rejected greengrassv2.deployment-configuration-merge-accepts-non-object-json-values greengrassv2.deployment-configuration-merge-kept-as-compact-json-per-revision greengrassv2.create-component-version-repeated-client-token-replays-first-result greengrassv2.list-deployments-thing-parent-target-arn-accepted-lists-nothing greengrassv2.client-device-association-batch-over-one-hundred-entries-rejected greengrassv2.resolve-component-candidates-device-blank-platform-attribute-invalid-request-rejected greengrassv2.resolve-component-candidates-device-candidate-length-bounds-unenforced greengrassv2.resolve-component-candidates-device-never-created-component-not-found-rejected
Issue-Shape-Id: com.amazonaws.greengrassv2#GreengrassV2
Issue-Key: greengrassv2.create-deployment-malformed-configuration-merge-rejected|_refusal#20|AssertionError|raise AssertionError(f"the request was expected to be refused but succeeded: {result!r}")
Issue-Key: greengrassv2.deployment-configuration-merge-accepts-non-object-json-values|run#19|AssertionError|assert update == {"merge": expected[label]}, (
Issue-Key: greengrassv2.deployment-configuration-merge-kept-as-compact-json-per-revision|run#27|AssertionError|assert latest_update == {"merge": _compact(second_merge)}, (
Issue-Key: greengrassv2.create-component-version-repeated-client-token-replays-first-result|run#15|AssertionError|assert _body(replay) == _body(first), (
Issue-Key: greengrassv2|ListDeployments|ValidationException
Issue-Key: greengrassv2.client-device-association-batch-over-one-hundred-entries-rejected|run#12|AssertionError|assert got == want, f"a 101-entry batch answered {got[0]!r} with {got[1][-160:]!r}"
Issue-Key: greengrassv2.resolve-component-candidates-device-blank-platform-attribute-invalid-request-rejected|resolved#10|AssertionError|assert (status, kind) == (200, None), (
Issue-Key: greengrassv2.resolve-component-candidates-device-candidate-length-bounds-unenforced|_resolves#13|AssertionError|assert (status, error_type) == (200, None), (
Issue-Key: greengrassv2.resolve-component-candidates-device-never-created-component-not-found-rejected|run#12|AssertionError|assert (status, code) == (200, None), f"the stored component was refused: {status} {code!r} {body!r}"
Issue-Finder-Service: com.amazonaws.greengrassv2#GreengrassV2
Issue-Trace-Services: com.amazonaws.greengrassv2#GreengrassV2
Issue-Commit: b698fc55bfeb3f2528b88aed065372c874683937

# greengrassv2: 6 net-new causes — CreateDeployment accepts a malformed configurationUpdate merge and stores merges verbatim instead of compact JSON, CreateComponentVersion's clientToken replay re-reads live state, ListDeployments refuses a thing parentTargetArn, the over-100 batch message drops the offending value, and the ResolveComponentCandidates data plane answers 404 UnknownService

> _Note: this issue was identified against the code base at commit `b698fc55bfeb3f2528b88aed065372c874683937`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDeployment

## Description
Six net-new root causes under the report heading `### greengrassv2`. Three further checks under that heading are marked OWNED by 20261127T092749Z and are excluded.

Cause 1 of 6: CreateDeployment accepts a components[*].configurationUpdate.merge that is not parseable JSON, creating the deployment, instead of refusing it with ValidationException.
AWS: Smithy com.amazonaws.greengrassv2#CreateDeployment — POST /greengrass/v2/deployments, success 201, models ValidationException (client error, HTTP 400). ComponentConfigurationUpdate.merge is a JSON document carried as a string, and AWS parses it at create time: a merge that is not well-formed JSON is refused with HTTP 400 ValidationException whose Message is exactly "Error at components/<componentName>" — the fixed text is "Error at components/" and the trailing segment is the offending component's key taken from the request's components map. The refusal leaves no deployment: ListDeployments for the target still shows only the previously accepted one, which keeps isLatestForTarget true; the same document with the missing closing brace added is then accepted.
Emulator: the malformed merge is accepted. Observed, verbatim: `AssertionError: the request was expected to be refused but succeeded: {'ResponseMetadata': {'HTTPStatusCode': 201, ...}, 'deploymentId': '...', 'iotJobId': '...', 'iotJobArn': 'arn:aws:iot:...:job/...'}` — HTTP 201 with a created deployment where AWS gives 400 ValidationException "Error at components/<componentName>". The ids and account/region in that body are per-run values.
Why: a client that ships a broken configuration merge (a truncated template, a bad string interpolation) gets a success and a deployment id. AWS would have stopped it at the API with a message naming the component; here the invalid document is stored and becomes the target's latest revision, so the error only surfaces — if at all — on the device, and a negative test for malformed configuration passes vacuously.
Fix: the greengrassv2 CreateDeployment handler's input validation — parse each components[*].configurationUpdate.merge as JSON before any deployment state is written, and on a parse failure answer the modeled ValidationException (400) with Message "Error at components/<componentName>".
Traces: greengrassv2.create-deployment-malformed-configuration-merge-rejected.

Cause 2 of 6: a well-formed configurationUpdate.merge is stored and read back byte-for-byte as the caller sent it, instead of re-serialized as compact JSON.
AWS: recorded behavior only (the Smithy model types merge as a string and states no normalization). AWS parses the merge document and stores its own compact re-serialization: no insignificant whitespace, no spaces after ':' or ',' — so a merge sent as `{"mode":  "POLL"}` reads back from GetDeployment as `{"mode":"POLL"}`, and a merge sent as ` [ "x" , 2 , { "k" : true } ] ` reads back as `["x",2,{"k":true}]`. Non-object JSON values (arrays, numbers, strings, booleans, null) are accepted as merges, and each deployment revision keeps its OWN merge independently.
Emulator: the request's bytes are echoed verbatim. Observed, verbatim: `AssertionError: the array merge reads back as {'merge': ' [ "x" , 2 , { "k" : true } ] '}, expected merge '["x",2,{"k":true}]'` and `AssertionError: the second revision's configurationUpdate is {'merge': '{"mode":  "POLL"}'}` (expected `{"mode":"POLL"}`). The specific documents are the checks' inputs; the requirement is that any accepted merge reads back as compact JSON with the same parsed value.
Why: a client that diffs the deployment it submitted against the deployment the service reports — the normal way to detect configuration drift between revisions — sees a false difference on AWS and a false identity here. Any consumer that hashes or string-compares the stored merge (IaC drift detection, deployment-revision comparison, device-side caching keyed on the configuration string) behaves differently against the emulator than against AWS.
Fix: the greengrassv2 CreateDeployment handler's configuration handling and the deployment state it writes — parse merge into a JSON value and store the compact serialization of that value, so GetDeployment/ListDeployments return it normalized per revision.
Traces: greengrassv2.deployment-configuration-merge-accepts-non-object-json-values, greengrassv2.deployment-configuration-merge-kept-as-compact-json-per-revision.

Cause 3 of 6: a repeated CreateComponentVersion clientToken does not replay the first response — it answers the component's CURRENT state instead of the stored first result.
AWS: Smithy com.amazonaws.greengrassv2#CreateComponentVersion.clientToken carries @idempotencyToken; the operation returns arn, componentName, componentVersion, creationTimestamp and status (CloudComponentStatus). An idempotent retry with the same clientToken replays the FIRST call's response body verbatim, including status.componentState, which for a freshly published version is REQUESTED — it does not re-read the component, so a version that has since advanced to DEPLOYABLE still replays REQUESTED.
Emulator: the retry recomputes the body from live state. Observed, verbatim: the replay returned `'status': {'componentState': 'DEPLOYABLE', ...}` while the first call returned `'status': {'componentState': 'REQUESTED', ...}`; arn, componentName, componentVersion and creationTimestamp matched. The component name and timestamp are per-run values; the divergence is componentState DEPLOYABLE on the replay where the stored first result said REQUESTED.
Why: idempotency exists so a client that retries after a timeout cannot tell the retry from the original. Here the retry is observably different, so a client that keys on the response (e.g. 'the create returned REQUESTED, so poll DescribeComponent until DEPLOYABLE') takes a different path on a retry than on the original call, and a test that asserts two identical calls return identical bodies fails against the emulator only.
Fix: the greengrassv2 CreateComponentVersion handler's idempotency path — store the serialized first response against the clientToken and return that stored body on a repeat, rather than re-deriving the response from the component record.
Traces: greengrassv2.create-component-version-repeated-client-token-replays-first-result.

Cause 4 of 6: ListDeployments refuses a parentTargetArn that names an IoT THING with a pattern-constraint ValidationException, instead of accepting it and returning an empty list.
AWS: Smithy com.amazonaws.greengrassv2#ListDeployments — GET /greengrass/v2/deployments; parentTargetArn is modeled as ThingGroupARN with pattern ^arn:[^:]*:iot:[^:]*:[0-9]+:thinggroup/.+$, but recorded behavior shows AWS does NOT enforce that pattern on this query parameter: a thing ARN is accepted and the call answers HTTP 200 with an empty deployments list (not even the thing's own deployment, which ListDeployments(targetArn=<thingArn>) does list). The parent filter with a real thing-group ARN still lists exactly that group's subdeployments.
Emulator: the call is refused. Observed, verbatim: `botocore.errorfactory.ValidationException: An error occurred (ValidationException) when calling the ListDeployments operation: 1 validation error detected: Value 'arn:aws:iot:us-west-2:000000000000:thing/<thing>' at 'parentTargetArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:[^:]*:iot:[^:]*:[0-9]+:thinggroup/.+` — HTTP 400 where AWS answers 200 with {"deployments": []}. The ARN in the message is the request's own value.
Why: a client that enumerates "which deployments were inherited from a parent" for every target in its inventory — things and groups alike — gets a hard 400 on every thing instead of the empty answer AWS gives, so the enumeration aborts rather than simply finding nothing. Code written against AWS needs no special case for things; against the emulator it must either pre-filter ARNs by kind or swallow a ValidationException, which would also hide genuine validation errors.
Fix: the greengrassv2 ListDeployments handler's input validation — do not apply the ThingGroupARN pattern as a request-rejecting constraint on the parentTargetArn query parameter; accept the value and return an empty deployments list when it matches no parent group.
Traces: greengrassv2.list-deployments-thing-parent-target-arn-accepted-lists-nothing.

Cause 5 of 6: the ValidationException for a BatchAssociateClientDeviceWithCoreDevice entries list over the maximum omits the offending value from its message.
AWS: Smithy com.amazonaws.greengrassv2#BatchAssociateClientDeviceWithCoreDevice.entries is AssociateClientDeviceWithCoreDeviceEntryList with @length min 1, max 100; the operation models ValidationException (client error, HTTP 400). AWS's constraint message includes the rejected value: "1 validation error detected: Value '[<rendered entries>]' at 'entries' failed to satisfy constraint: Member must have length less than or equal to 100", where the fixed text is "1 validation error detected: Value '", "' at 'entries' failed to satisfy constraint: Member must have length less than or equal to " and the limit 100 from the model, and the rendered value is the request's own entry list with each entry as AssociateClientDeviceWithCoreDeviceEntry(thingName=<name>), comma-separated inside square brackets. A 100-entry batch is accepted with no errorEntries, and the refused 101-entry batch associates nothing.
Emulator: the code and constraint clause are right but the value is dropped. Observed, verbatim: `'ValidationException' with "1 validation error detected: Value at 'entries' failed to satisfy constraint: Member must have length less than or equal to 100"` — note "Value at 'entries'" where AWS writes "Value '[...]' at 'entries'". The thing names inside the rendered list are per-run values; the requirement is that the rendered list of the request's entries appears between "Value '" and "' at 'entries'".
Why: AWS's validation messages are parsed and surfaced by clients and SDK middleware to tell the caller WHICH value was rejected. A message with the value elided tells a caller only that something about 'entries' was wrong, so the standard "echo the offending value back to the user" path produces an empty or malformed diagnostic, and message-equality tests written against AWS fail.
Fix: the greengrassv2 validation-message renderer for list-length constraints (the component shared by this operation's input validation) — render the rejected value into the message as AWS does, using the member's own element rendering.
Traces: greengrassv2.client-device-association-batch-over-one-hundred-entries-rejected.

Cause 6 of 6: the greengrassv2 data plane is not routed at the published IoT data endpoint — a core device's client-certificate ResolveComponentCandidates request answers HTTP 404 UnknownService.
AWS: Smithy com.amazonaws.greengrassv2#ResolveComponentCandidates is the data-plane operation a Greengrass core device calls over mutual TLS at the account's iot:Data endpoint; a well-formed request from an ACTIVE certificate resolves with HTTP 200 and a resolvedComponentVersions body, while the modeled refusals are ValidationException (400) for an incomplete or blank platform attribute and ResourceNotFoundException (404) for a component/requirement that cannot be satisfied. Candidate componentName (1..128) and componentVersion (1..64) at their length bounds are accepted.
Emulator: every such request is answered by the generic router, not the service. Observed, verbatim: `404 'UnknownService' {'__type': 'UnknownService', 'message': 'could not resolve a target service from the request (no SigV4 credential scope, X-Amz-Target, or Host header)'}` — a 404 UnknownService where AWS answers 200 (or 400/404 with the modeled error), so neither the positive resolution nor any of the refusal classes can be reached.
Why: a Greengrass core device resolves the component versions it must download through this call. With the endpoint unroutable, no device can start, and every negative class (blank platform attribute, unsatisfiable or conflicting version requirement, never-created component) is indistinguishable from the router's generic 404 — a client cannot tell "this component does not exist" from "this service is not here".
Fix: the request router's service resolution for certificate-authenticated requests on the published data endpoint, plus the greengrassv2 ResolveComponentCandidates data-plane handler behind it — a POST on the data endpoint with a client certificate and no SigV4/X-Amz-Target must be dispatched to greengrassv2 rather than refused as an unknown service.
Note: the open issue 20261127T092749Z-greengrassv2-data-plane-resolvecomponentcandidates-is-unroutable-a-core.md reports this same 404 and OWNS three sibling checks under this heading; the three checks listed here are marked neither ALREADY FILED nor OWNED, so they are filed here and will close with that issue's fix.
Traces: greengrassv2.resolve-component-candidates-device-blank-platform-attribute-invalid-request-rejected, greengrassv2.resolve-component-candidates-device-candidate-length-bounds-unenforced, greengrassv2.resolve-component-candidates-device-never-created-component-not-found-rejected.

## Evidence
Suite: 79/132 passed (59.8%). Per-service: greengrassv2 74/86 (86%), 12 failed (3 of those OWNED by 20261127T092749Z and excluded here).

Cause 1:
[mismatch] greengrassv2.create-deployment-malformed-configuration-merge-rejected
  AssertionError: the request was expected to be refused but succeeded: {'ResponseMetadata': {'HTTPStatusCode': 201, ...}, 'deploymentId': '69f21ea7-abd8-4b1f-826b-dbeb77ab95e0', 'iotJobId': '56390c80-841b-4c97-99cc-2b42b562a55c', 'iotJobArn': 'arn:aws:iot:us-west-2:000000000000:job/56390c80-841b-4c97-99cc-2b42b562a55c'}
  Expected: CreateDeployment with components={<name>:{componentVersion:'2.1.0', configurationUpdate:{merge:'{"interval": "15", "verbose": true'}}} -> HTTP 400 ValidationException, Message == "Error at components/<name>"; the target still lists only the control deployment, which stays isLatestForTarget true; adding the missing '}' is then accepted and reads back parsing to {"interval":"15","verbose":true}.
  Actual: HTTP 201 with a created deployment. Ids/account/region are per-run.

Cause 2:
[mismatch] greengrassv2.deployment-configuration-merge-accepts-non-object-json-values
  AssertionError: the array merge reads back as {'merge': ' [ "x" , 2 , { "k" : true } ] '}, expected merge '["x",2,{"k":true}]'
[mismatch] greengrassv2.deployment-configuration-merge-kept-as-compact-json-per-revision
  AssertionError: the second revision's configurationUpdate is {'merge': '{"mode":  "POLL"}'}
  Expected in both: GetDeployment returns the merge re-serialized compactly ('["x",2,{"k":true}]', '{"mode":"POLL"}') per revision.
  Actual: the request's bytes, whitespace included, are echoed back.

Cause 3:
[mismatch] greengrassv2.create-component-version-repeated-client-token-replays-first-result
  AssertionError: the same clientToken returned {... 'status': {'componentState': 'DEPLOYABLE', ...}}, the first call returned {... 'status': {'componentState': 'REQUESTED', ...}}
  Expected: the retry replays the first body byte-for-byte, componentState 'REQUESTED' included.
  Actual: componentState re-read as 'DEPLOYABLE'. Names/timestamps are per-run; only componentState differs.

Cause 4:
[error] greengrassv2.list-deployments-thing-parent-target-arn-accepted-lists-nothing
  botocore.errorfactory.ValidationException: An error occurred (ValidationException) when calling the ListDeployments operation: 1 validation error detected: Value 'arn:aws:iot:us-west-2:000000000000:thing/sim2real-ggv2-dev-d19a023db099' at 'parentTargetArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:[^:]*:iot:[^:]*:[0-9]+:thinggroup/.+
  Expected: HTTP 200 with deployments == [] for a thing ARN as parentTargetArn, while the parent group's ARN lists exactly its subdeployment and ListDeployments(targetArn=<thingArn>) lists the thing's own deployment.
  Actual: HTTP 400 ValidationException.

Cause 5:
[mismatch] greengrassv2.client-device-association-batch-over-one-hundred-entries-rejected
  AssertionError: a 101-entry batch answered 'ValidationException' with "1 validation error detected: Value at 'entries' failed to satisfy constraint: Member must have length less than or equal to 100"
  Expected: the same code with Message "1 validation error detected: Value '[AssociateClientDeviceWithCoreDeviceEntry(thingName=<n1>), ...]' at 'entries' failed to satisfy constraint: Member must have length less than or equal to 100"; the 100-entry batch is accepted with errorEntries == [] and the refused batch associates nothing.
  Actual: the rendered value is missing between "Value " and " at 'entries'".

Cause 6:
[mismatch] greengrassv2.resolve-component-candidates-device-blank-platform-attribute-invalid-request-rejected
  AssertionError: resolving '<component>' on {'os': 'linux', 'architecture': 'amd64'} was refused: 404 'UnknownService' {'__type': 'UnknownService', 'message': 'could not resolve a target service from the request (no SigV4 credential scope, X-Amz-Target, or Host header)'}
[mismatch] greengrassv2.resolve-component-candidates-device-candidate-length-bounds-unenforced
  AssertionError: 64-character device version of 32-character name was refused: 404 'UnknownService' {...same body...}
[mismatch] greengrassv2.resolve-component-candidates-device-never-created-component-not-found-rejected
  AssertionError: the stored component was refused: 404 'UnknownService' {...same body...}
  Expected: HTTP 200 with resolvedComponentVersions for a satisfiable request from an ACTIVE certificate; HTTP 400 ValidationException for a blank platform attribute; HTTP 404 ResourceNotFoundException for a component that was never created.
  Actual: HTTP 404 UnknownService from the router for every one of them.

## Steps to Reproduce
Cause 1:
1. iot CreateThing(<thing>); greengrassv2 CreateComponentVersion with an inline recipe at 2.1.0 and wait for DEPLOYABLE.
2. CreateDeployment(targetArn=<thingArn>, components={<name>:{componentVersion:'2.1.0', configurationUpdate:{merge:'{"interval": "30"}'}}}) — accepted (control).
3. CreateDeployment with merge='{"interval": "15", "verbose": true' (closing brace omitted): observe HTTP 201 instead of HTTP 400 ValidationException "Error at components/<name>".
4. Re-replay greengrassv2.create-deployment-malformed-configuration-merge-rejected.

Cause 2:
1. CreateDeployment with configurationUpdate.merge=' [ "x" , 2 , { "k" : true } ] ' and, in a second revision, '{"mode":  "POLL"}'.
2. GetDeployment each revision and read components[<name>].configurationUpdate.merge: observe the request's bytes verbatim instead of '["x",2,{"k":true}]' / '{"mode":"POLL"}'.
3. Re-replay greengrassv2.deployment-configuration-merge-accepts-non-object-json-values and greengrassv2.deployment-configuration-merge-kept-as-compact-json-per-revision.

Cause 3:
1. greengrassv2 CreateComponentVersion(inlineRecipe=<recipe>, clientToken=<t>) and record the whole response.
2. Wait for DescribeComponent status.componentState == DEPLOYABLE.
3. Call CreateComponentVersion again with the SAME inlineRecipe and clientToken=<t>: observe status.componentState 'DEPLOYABLE' instead of the stored 'REQUESTED'.
4. Re-replay greengrassv2.create-component-version-repeated-client-token-replays-first-result.

Cause 4:
1. iot CreateThing(<thing>) and greengrassv2 CreateDeployment(targetArn=<thingArn>).
2. greengrassv2 ListDeployments(parentTargetArn=<thingArn>): observe HTTP 400 ValidationException instead of HTTP 200 with deployments == [].
3. Re-replay greengrassv2.list-deployments-thing-parent-target-arn-accepted-lists-nothing.

Cause 5:
1. greengrassv2 BatchAssociateClientDeviceWithCoreDevice(coreDeviceThingName=<core>, entries=[100 entries]) — accepted, errorEntries == [].
2. Call it with 101 entries: read Error.Message and observe "Value at 'entries'" with no rendered value, instead of "Value '[AssociateClientDeviceWithCoreDeviceEntry(thingName=...), ...]' at 'entries'".
3. Re-replay greengrassv2.client-device-association-batch-over-one-hundred-entries-rejected.

Cause 6:
1. iot DescribeEndpoint(endpointType='iot:Data-ATS'); create a thing, a certificate (ACTIVE) and a policy granting greengrass:ResolveComponentCandidates.
2. POST the ResolveComponentCandidates body to that address over mutual TLS with the device certificate.
3. Observe HTTP 404 {"__type":"UnknownService","message":"could not resolve a target service from the request (no SigV4 credential scope, X-Amz-Target, or Host header)"} instead of a 200 resolution (or the modeled 400/404).
4. Re-replay greengrassv2.resolve-component-candidates-device-blank-platform-attribute-invalid-request-rejected, greengrassv2.resolve-component-candidates-device-candidate-length-bounds-unenforced, greengrassv2.resolve-component-candidates-device-never-created-component-not-found-rejected.
