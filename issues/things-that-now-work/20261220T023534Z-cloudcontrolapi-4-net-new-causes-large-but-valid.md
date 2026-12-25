Issue-Source: trace-sweep-divergence
Issue-Trace: cloudcontrol-create-desired-state-over-modelled-length-accepted
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudcontrol-create-desired-state-over-modelled-length-accepted cloudcontrol-list-resources-resource-model-length-bounds
Issue-Shape-Id: com.amazonaws.cloudcontrol#CloudApiService
Issue-Key: cloudcontrolapi|CreateResource|2xx->4xx|$.ProgressEvent
Issue-Key: cloudcontrolapi|CreateResource|2xx->4xx|status
Issue-Key: cloudcontrolapi|GetResource|2xx->4xx|$.ResourceDescription
Issue-Key: cloudcontrolapi|GetResource|2xx->4xx|$.TypeName
Issue-Key: cloudcontrolapi|GetResource|2xx->4xx|status
Issue-Key: cloudcontrolapi|GetResourceRequestStatus|2xx->2xx|$.ProgressEvent.OperationStatus
Issue-Key: cloudcontrolapi|ListResources|2xx->4xx|$.ResourceDescriptions
Issue-Key: cloudcontrolapi|ListResources|2xx->4xx|$.TypeName
Issue-Key: cloudcontrolapi|ListResources|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.cloudcontrol#CloudApiService
Issue-Trace-Services: com.amazonaws.cloudcontrol#CloudApiService
Issue-Commit: 747c8eeab8fd2ce1445eb1642e5c84472a9ce8c9

# cloudcontrolapi: 4 net-new causes — large-but-valid DesiredState and ResourceModel payloads are refused with 400

> _Note: this issue was identified against the code base at commit `747c8eeab8fd2ce1445eb1642e5c84472a9ce8c9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateResource

## Description
Four distinct Cloud Control API defects clustered on one shared fault: a request body member that is LARGE but still inside the modelled @length bound is refused instead of being served, and the refusal then poisons every later step that depends on the resource. A fixer must close ALL FOUR before submitting.

Cause 1 of 4: CreateResource refuses a DesiredState that is within the modelled maximum length.
  AWS: Smithy: CreateResource.DesiredState targets Properties, @required, @length(min: 1, max: 262144), @pattern ^[\s\S]*$, @sensitive; TypeName @required @length(10,196). A DesiredState whose length is at or below 262144 characters is NOT a constraint violation: the call is accepted with HTTP 200 and a ProgressEvent whose Operation is CREATE, OperationStatus is IN_PROGRESS, TypeName echoes the request's type name, Identifier is the primary identifier derived from the desired state (for AWS::Logs::LogGroup, the LogGroupName property), and RequestToken/EventTime are generated per request. (The recording's log-group name and token are per-run values, not requirements.)
  Emulator: the same request is refused with HTTP 400 and no ProgressEvent member in the body at all. Hypothesis: the handler enforces a smaller ceiling than the modelled 262144 on DesiredState (the pre-2021 65536 limit is the obvious candidate), so a payload between that ceiling and 262144 is rejected as over-length.
  Why: a client submitting a legitimately large desired state (a log group with a sizeable DataProtectionPolicy, a big inline policy or template document) has the create rejected outright, where AWS creates the resource. Nothing is provisioned and the client sees a validation refusal for a request AWS accepts.
  Fix: CreateResource's input validation in the Cloud Control API handler — bound DesiredState by the model's @length max (262144), not by a narrower internal limit.
  Traces: cloudcontrol-create-desired-state-over-modelled-length-accepted#task#1.

Cause 2 of 4: GetResource for the resource that create was supposed to make answers 400 instead of returning the resource, and 400 is not the modelled status for an absent resource either.
  AWS: Smithy: GetResource input TypeName @required @length(10,196) and Identifier @required @length(1,1024) @pattern ^.+$; output carries TypeName and ResourceDescription {Identifier, Properties}. For an existing resource the call is HTTP 200 with ResourceDescription.Properties holding the serialized resource model and TypeName echoing the request. For an identifier that does not exist the modelled error is ResourceNotFoundException with HTTP 404 — never 400.
  Emulator: HTTP 400 with neither ResourceDescription nor TypeName in the body.
  Why: a client reading back a resource it just created gets a client-validation style refusal with a status that maps to no modelled condition — it can neither read the resource nor distinguish "absent" (404) from "bad request" (400), so retry and error-handling logic built on the modelled errors takes the wrong branch. Hypothesis: the resource was never created because Cause 1 refused the create; even so, the status for an unknown identifier must be 404 ResourceNotFoundException, so this step must be re-replayed after Cause 1 is fixed and the remaining 400 chased in GetResource's not-found path.
  Fix: GetResource's handler/validation path — return the resource for an existing identifier and ResourceNotFoundException (404) for an absent one.
  Traces: cloudcontrol-create-desired-state-over-modelled-length-accepted#task#3.

Cause 3 of 4: the delete request issued in teardown settles as FAILED.
  AWS: Smithy: GetResourceRequestStatus takes RequestToken @required @length(1,128) @pattern ^[-A-Za-z0-9+/=]+$ and returns a ProgressEvent. A DeleteResource request against a resource that exists progresses IN_PROGRESS -> SUCCESS; OperationStatus FAILED is reported only for a request that genuinely failed, and then the ProgressEvent carries ErrorCode and StatusMessage explaining the failure.
  Emulator: polling the delete's request token reaches OperationStatus 'FAILED' after 3 attempts.
  Why: a client that drives Cloud Control asynchronously (submit, then poll the request token to completion) is told its delete failed, so cleanup/rollback logic fires for a resource lifecycle AWS completes successfully. Hypothesis: the delete targets the resource Cause 1 never created, so the handler fails it; this step must be re-replayed after Cause 1 is fixed.
  Fix: the Cloud Control request-status/progress state machine for DeleteResource — settle a delete of an existing resource as SUCCESS, and when a request does fail, report ErrorCode/StatusMessage with it.
  Traces: cloudcontrol-create-desired-state-over-modelled-length-accepted#teardown#6.

Cause 4 of 4: ListResources refuses a request whose ResourceModel is within the modelled maximum length.
  AWS: Smithy: ListResources.ResourceModel targets Properties, @length(min: 1, max: 262144), @pattern ^[\s\S]*$, @sensitive; TypeName @required. A ResourceModel at or below 262144 characters is accepted and the call answers HTTP 200 with TypeName echoing the request and ResourceDescriptions listing the matching resources — for AWS::Logs::LogStream, one entry per log stream whose Identifier is the composite '<logGroupName>|<logStreamName>' and whose Properties document carries LogGroupName and LogStreamName.
  Emulator: the request is refused with HTTP 400 and neither ResourceDescriptions nor TypeName in the body.
  Why: a client listing a contained resource type must pass the parent in ResourceModel; if a large-but-legal ResourceModel is rejected, the listing cannot be performed at all and the client sees a validation error AWS does not raise.
  Fix: ListResources' input validation — bound ResourceModel by the model's @length max (262144) rather than a narrower internal limit.
  Traces: cloudcontrol-list-resources-resource-model-length-bounds#task#5.

Related open issues that do NOT cover these: 20261216T194152Z-cloudcontrolapi-smithy-constraint-violation-messages-are-rendered-in.md (ordering/truncation of constraint-violation MESSAGES for values that genuinely violate a bound — here the values do not violate the modelled bound and must not be refused at all) and 20261219T092614Z-cloudcontrolapi-3-net-new-causes-updateresource-ignores-the.md (UpdateResource's PatchDocument limit and the LogGroup read-back model — a different operation and the opposite direction, a limit NOT enforced).

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout: 53 fixtures, 261 steps, 229 passed, 30 mismatched, score 87.7%.

Cause 1 — CreateResource, fixture cloudcontrol-create-desired-state-over-modelled-length-accepted step task#1: expected status 200, got 400. $.ProgressEvent missing — expected {'EventTime': '<shaped-not-asserted>', 'Identifier': '<log-group-name>', 'Operation': 'CREATE', 'OperationStatus': 'IN_PROGRESS', 'RequestToken': '<shaped-not-asserted>', 'TypeName': 'AWS::Logs::LogGroup'}, got None. Smithy: CreateResource.DesiredState @required @length(1, 262144) @sensitive.

Cause 2 — GetResource, same fixture step task#3: expected status 200, got 400. $.ResourceDescription missing (expected {'Identifier': '<log-group-name>', 'Properties': the serialized AWS::Logs::LogGroup model}), $.TypeName missing (expected 'AWS::Logs::LogGroup'). Smithy: GetResource errors include ResourceNotFoundException @httpError 404 — there is no modelled 400 for an absent identifier.

Cause 3 — GetResourceRequestStatus, same fixture step teardown#6: status 200 expected and got; $.ProgressEvent.OperationStatus poll: 'FAILED' is in fail_on after 3 attempt(s) (expected None, got 'FAILED').

Cause 4 — ListResources, fixture cloudcontrol-list-resources-resource-model-length-bounds step task#5: expected status 200, got 400. $.ResourceDescriptions missing (expected [{'Identifier': '<logGroupName>|<logStreamName>', 'Properties': '{"LogStreamName":"<logStreamName>","LogGroupName":"<logGroupName>"}'}]), $.TypeName missing (expected 'AWS::Logs::LogStream'). Smithy: ListResources.ResourceModel @length(1, 262144).

In every one of the four the emulator returned no error code or message that the fixture asserted, so the divergence is carried by the status and the missing output members.

## Steps to Reproduce
1. Clone the repository and boot the emulator built from it.
2. Replay the wire corpus simparity-wire-aws-v1 (replay_wire_corpus).
3. Cause 1: replay fixture cloudcontrol-create-desired-state-over-modelled-length-accepted, step task#1 — CreateResource for AWS::Logs::LogGroup with a DesiredState longer than the handler's internal ceiling but no longer than the modelled 262144 characters; expect HTTP 200 with a CREATE/IN_PROGRESS ProgressEvent, observe HTTP 400 with no ProgressEvent.
4. Cause 2: same fixture, step task#3 — GetResource that type/identifier; expect HTTP 200 with ResourceDescription and TypeName, observe HTTP 400 (and note that an absent identifier must be 404 ResourceNotFoundException).
5. Cause 3: same fixture, step teardown#6 — DeleteResource the identifier, then poll GetResourceRequestStatus with the returned RequestToken; expect progression to SUCCESS, observe OperationStatus FAILED within 3 polls.
6. Cause 4: replay fixture cloudcontrol-list-resources-resource-model-length-bounds, step task#5 — ListResources for AWS::Logs::LogStream with a ResourceModel at the upper end of, but within, the modelled 262144-character bound; expect HTTP 200 with TypeName and ResourceDescriptions, observe HTTP 400 with neither.
