Issue-Source: trace-sweep-divergence
Issue-Trace: cloudcontrol-log-group-read-and-patch
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudcontrol-log-group-read-and-patch update-resource-patch-document-length-bounds
Issue-Shape-Id: com.amazonaws.cloudcontrol#CloudApiService
Issue-Key: cloudcontrolapi|GetResource|2xx->2xx|$.ResourceDescription.Properties
Issue-Key: cloudcontrolapi|UpdateResource|4xx->2xx|$.__type
Issue-Key: cloudcontrolapi|UpdateResource|4xx->2xx|$.message
Issue-Key: cloudcontrolapi|UpdateResource|4xx->2xx|status
Issue-Key: cloudcontrolapi|UpdateResource|2xx->4xx|$.ProgressEvent
Issue-Key: cloudcontrolapi|UpdateResource|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.cloudcontrol#CloudApiService
Issue-Trace-Services: com.amazonaws.cloudcontrol#CloudApiService
Issue-Commit: 87ab17be47fe6ed23a58abdbb731c1e56cf5f554

# cloudcontrolapi: 3 net-new causes — UpdateResource ignores the PatchDocument length limit and then refuses a valid update, and the AWS::Logs::LogGroup read-back model carries an extra LogGroupArn

> _Note: this issue was identified against the code base at commit `87ab17be47fe6ed23a58abdbb731c1e56cf5f554`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateResource

## Description
Three distinct Cloud Control API defects, all on the resource read/patch path for AWS::Logs::LogGroup. A fixer must close ALL THREE before submitting.

Cause 1 of 3: GetResource's read-back resource model for AWS::Logs::LogGroup contains a property the resource type does not expose.
  AWS: recorded behavior only (the Cloud Control resource model is the resource type's schema, not the underlying service API's response shape). For a log group created through Cloud Control, GetResource.ResourceDescription.Properties is a JSON document whose keys are exactly the AWS::Logs::LogGroup schema properties the handler reads back — LogGroupName, Arn, LogGroupClass, RetentionInDays, DataProtectionPolicy, FieldIndexPolicies, DeletionProtectionEnabled, BearerTokenAuthenticationEnabled — with values taken from the request and from the resource's state (the recording's names/ARNs/account are per-run values, not requirements). There is no LogGroupArn member in that model. Smithy: GetResource output ResourceDescription (Properties is the serialized resource model); key order inside the JSON document is not significant.
  Emulator: the read-back document additionally carries "LogGroupArn": "arn:aws:logs:<region>:<account>:log-group:<name>" (the CloudWatch Logs DescribeLogGroups field, without the trailing ":*"), alongside the correct Arn. Everything else matches; the only semantic difference is that extra key.
  Why: a client that diffs the read-back model against its desired state, or that round-trips GetResource output into UpdateResource/CreateResource, sees a property the type schema does not define — drift detection reports a phantom property and schema-validating clients reject the document.
  Fix: the AWS::Logs::LogGroup resource-type handler's read-back/model projection in the Cloud Control resource layer — project only the schema's properties instead of forwarding the Logs API record verbatim.
  Traces: cloudcontrol-log-group-read-and-patch#task#3 (also task#6, task#8) and update-resource-patch-document-length-bounds#task#7.

Cause 2 of 3: UpdateResource does not enforce the PatchDocument length constraint.
  AWS: Smithy: UpdateResource.PatchDocument is required, @length(min: 1, max: 262144), @pattern ^[\s\S]*$, @sensitive. A PatchDocument longer than 262144 characters is refused before the handler runs with HTTP 400 and __type "com.amazon.coral.validate#ValidationException", message "1 validation error detected: Value at 'patchDocument' failed to satisfy constraint: Member must have length less than or equal to 262144" — fixed text apart from the member name 'patchDocument' and the limit 262144, both taken from the model (the value itself is elided from the message because the member is sensitive).
  Emulator: the oversized request is accepted and answered HTTP 200 with a ProgressEvent; no __type and no message are emitted at all.
  Why: a client that relies on the service to bound request size gets a mutation applied (and an in-flight request token) where AWS refuses the call, so an oversized patch silently takes effect and the client never sees the ValidationException it codes for.
  Fix: UpdateResource's input validation (the constraint checks that already run for TypeName/Identifier/ClientToken must also cover PatchDocument's @length).
  Traces: update-resource-patch-document-length-bounds#task#3.

Cause 3 of 3: a subsequent valid UpdateResource on the same identifier is refused with 409 instead of being accepted.
  AWS: Smithy: UpdateResource returns 200 with a ProgressEvent whose OperationStatus is IN_PROGRESS, Operation UPDATE, Identifier echoing the request's identifier, TypeName the request's type name, plus a generated RequestToken and EventTime and the ResourceModel being written. ResourceConflictException (409) is reserved for a resource that genuinely has another operation in flight against it; a well-formed update of a settled resource is accepted.
  Emulator: the call is refused with HTTP 409 and no ProgressEvent in the body.
  Why: a client cannot update a resource at all after an earlier request on it — every retry is refused as a conflict, so the resource is effectively frozen. Hypothesis: the request admitted by Cause 2 is parked as a never-settling in-flight operation on that identifier and the conflict check never clears it; even so, the 409 on a well-formed update is its own defect in the conflict/in-flight bookkeeping.
  Fix: UpdateResource's in-flight-request state (the per-identifier operation bookkeeping that feeds the ResourceConflictException check) — settle or discard requests that were never started and only report a conflict for an operation actually in progress.
  Traces: update-resource-patch-document-length-bounds#task#5.

Related open issues that do NOT cover these: 20261218T084705Z-cloudcontrol-nine-net-new-causes-read-back-models.md (read-back models dropping defaults/unset properties — the inverse direction, and not this extra LogGroupArn key) and 20261217T020047Z-cloudcontrol-nine-net-new-causes-caller-identity-and.md (patch refusals on authorization grounds, not PatchDocument @length).

## Evidence
Replay of simparity-wire-aws-v1 against the emulator (53 fixtures, 261 steps, 24 mismatched).

Cause 1 — GetResource, fixture cloudcontrol-log-group-read-and-patch step task#3, status 200 expected and 200 got; $.ResourceDescription.Properties value_mismatch:
  expected {"FieldIndexPolicies":[],"RetentionInDays":7,"BearerTokenAuthenticationEnabled":false,"LogGroupClass":"STANDARD","LogGroupName":"<name>","Arn":"arn:aws:logs:<region>:<account>:log-group:<name>:*","DeletionProtectionEnabled":false,"DataProtectionPolicy":{}}
  actual   {"LogGroupName":"<name>","Arn":"arn:aws:logs:<region>:<account>:log-group:<name>:*","LogGroupArn":"arn:aws:logs:<region>:<account>:log-group:<name>","LogGroupClass":"STANDARD","RetentionInDays":7,"DataProtectionPolicy":{},"FieldIndexPolicies":[],"DeletionProtectionEnabled":false,"BearerTokenAuthenticationEnabled":false}
  The extra member is LogGroupArn. Cluster of 4 steps: cloudcontrol-log-group-read-and-patch#task#3, #task#6, #task#8, update-resource-patch-document-length-bounds#task#7.

Cause 2 — UpdateResource, fixture update-resource-patch-document-length-bounds step task#3:
  expected status 400, $.__type 'com.amazon.coral.validate#ValidationException', $.message "1 validation error detected: Value at 'patchDocument' failed to satisfy constraint: Member must have length less than or equal to 262144"
  actual   status 200, $.__type missing, $.message missing.
  Smithy: UpdateResource.PatchDocument @required @length(min 1, max 262144) @sensitive.

Cause 3 — UpdateResource, fixture update-resource-patch-document-length-bounds step task#5:
  expected status 200 with $.ProgressEvent {Operation: UPDATE, OperationStatus: IN_PROGRESS, Identifier: <identifier>, TypeName: AWS::Logs::LogGroup, RequestToken/EventTime shaped-not-asserted, ResourceModel: the patched log-group model}
  actual   status 409, $.ProgressEvent missing.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay the wire corpus simparity-wire-aws-v1 (replay_wire_corpus).
3. Cause 1: replay fixture cloudcontrol-log-group-read-and-patch and inspect step task#3 — create an AWS::Logs::LogGroup via CreateResource, then GetResource it and compare ResourceDescription.Properties key-for-key against the AWS::Logs::LogGroup schema properties; the emulator adds LogGroupArn.
4. Cause 2: replay fixture update-resource-patch-document-length-bounds step task#3 — call UpdateResource with a PatchDocument longer than 262144 characters; expect HTTP 400 ValidationException, observe HTTP 200 with a ProgressEvent.
5. Cause 3: in the same fixture, step task#5 — call UpdateResource with a valid PatchDocument on the same identifier; expect HTTP 200 with an IN_PROGRESS UPDATE ProgressEvent, observe HTTP 409 with no ProgressEvent.
