Issue-Source: trace-sweep-divergence
Issue-Trace: lambda-dry-run-code-update-then-publish-with-prior-revision
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lambda-dry-run-code-update-then-publish-with-prior-revision lambda-list-aliases-and-versions-unissued-markers lambda-list-versions-and-aliases-max-items-and-markers lambda-publish-version-paths-after-code-and-configuration-changes lambda-configuration-members-bounds-and-revision-preconditions
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda|UpdateFunctionCode|2xx->2xx|$.State
Issue-Key: lambda|UpdateFunctionCode|2xx->2xx|$.StateReason
Issue-Key: lambda|UpdateFunctionCode|2xx->2xx|$.StateReasonCode
Issue-Key: lambda|UpdateFunctionCode|2xx->2xx|$.FunctionArn
Issue-Key: lambda|UpdateFunctionCode|2xx->2xx|$.LastUpdateStatus
Issue-Key: lambda|UpdateFunctionCode|2xx->2xx|$.Version
Issue-Key: lambda|GetFunctionConfiguration|2xx->2xx|$.LastUpdateStatus
Issue-Key: lambda|GetFunctionConfiguration|2xx->2xx|$.LastUpdateStatusReason
Issue-Key: lambda|GetFunctionConfiguration|2xx->2xx|$.LastUpdateStatusReasonCode
Issue-Key: lambda|GetFunctionConfiguration|2xx->2xx|$.Role
Issue-Key: lambda|UpdateFunctionCode|2xx->4xx|$.Architectures
Issue-Key: lambda|UpdateFunctionCode|2xx->4xx|$.CodeSha256
Issue-Key: lambda|UpdateFunctionCode|2xx->4xx|$.CodeSize
Issue-Key: lambda|UpdateFunctionCode|2xx->4xx|$.Description
Issue-Key: lambda|UpdateFunctionCode|2xx->4xx|$.EphemeralStorage
Issue-Key: lambda|UpdateFunctionCode|2xx->4xx|$.FunctionArn
Issue-Key: lambda|UpdateFunctionCode|2xx->4xx|$.FunctionName
Issue-Key: lambda|UpdateFunctionCode|2xx->4xx|$.Handler
Issue-Key: lambda|UpdateFunctionCode|2xx->4xx|$.LastModified
Issue-Key: lambda|UpdateFunctionCode|2xx->4xx|$.LastUpdateStatus
Issue-Key: lambda|UpdateFunctionCode|2xx->4xx|$.LoggingConfig
Issue-Key: lambda|UpdateFunctionCode|2xx->4xx|$.MemorySize
Issue-Key: lambda|UpdateFunctionCode|2xx->4xx|$.PackageType
Issue-Key: lambda|UpdateFunctionCode|2xx->4xx|$.RevisionId
Issue-Key: lambda|UpdateFunctionCode|2xx->4xx|$.Role
Issue-Key: lambda|UpdateFunctionCode|2xx->4xx|$.Runtime
Issue-Key: lambda|UpdateFunctionCode|2xx->4xx|$.RuntimeVersionConfig
Issue-Key: lambda|UpdateFunctionCode|2xx->4xx|$.SnapStart
Issue-Key: lambda|UpdateFunctionCode|2xx->4xx|$.State
Issue-Key: lambda|UpdateFunctionCode|2xx->4xx|$.StateReason
Issue-Key: lambda|UpdateFunctionCode|2xx->4xx|$.StateReasonCode
Issue-Key: lambda|UpdateFunctionCode|2xx->4xx|$.Timeout
Issue-Key: lambda|UpdateFunctionCode|2xx->4xx|$.TracingConfig
Issue-Key: lambda|UpdateFunctionCode|2xx->4xx|$.Version
Issue-Key: lambda|UpdateFunctionCode|2xx->4xx|status
Issue-Key: lambda|UpdateFunctionCode|4xx->4xx|$.message
Issue-Key: lambda|UpdateFunctionCode|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: lambda|UpdateFunctionCode|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 57329af06e512859cfe5d3c203fb13e95dfae9d5

# lambda: UpdateFunctionCode skips the Pending state and mis-sequences its revision precondition

> _Note: this issue was identified against the code base at commit `57329af06e512859cfe5d3c203fb13e95dfae9d5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateFunctionCode

## Description
6 causes. A code update puts the function back into a transient state and AWS reports that state on the update response and on subsequent reads; the emulator reports the function as already settled, qualifies the response ARN wrongly, and gets the conflict/precondition pair the wrong way round.

Cause 1 of 6: UpdateFunctionCode reports the function as Active instead of Pending/Restoring.
AWS: Smithy: UpdateFunctionCode output FunctionConfiguration carries State (enum), StateReason, StateReasonCode (enum). Recorded behavior: immediately after a code update the response has State 'Pending', StateReason 'The function is being restored.' and StateReasonCode 'Restoring'.
Emulator: State 'Active', with StateReason and StateReasonCode absent.
Why: a client that waits for State to return to Active before invoking has nothing to wait for; it invokes against a function AWS would still consider unavailable, so the whole update-then-wait contract (and the FunctionUpdated waiter) is unobservable.
Fix: the UpdateFunctionCode handler's state machine (function state in the service's state store).
Traces: lambda-dry-run-code-update-then-publish-with-prior-revision#task#5 (cluster of 3: also task#11, task#17).

Cause 2 of 6: UpdateFunctionCode on a qualified function returns the unqualified ARN and an already-settled status.
AWS: the response's FunctionArn carries the version qualifier ('...:function:<name>:<version>'), LastUpdateStatus is absent while the update is in flight, and State is 'Pending' with StateReason 'The function is being created.' / StateReasonCode 'Creating'.
Emulator: FunctionArn without the ':<version>' suffix, LastUpdateStatus 'Successful', State 'Active' and no StateReason/StateReasonCode.
Why: the caller cannot tell which version the response describes, and again sees no transient state.
Fix: the UpdateFunctionCode handler's response serializer (ARN qualification) and its state machine.
Traces: lambda-list-aliases-and-versions-unissued-markers#task#4 (cluster of 3: also lambda-list-versions-and-aliases-max-items-and-markers#task#4,#task#6).

Cause 3 of 6: the same response also reports the wrong Version.
AWS: Version '3' with FunctionArn '...:<name>:3', State 'Pending', StateReason 'The function is being created.', StateReasonCode 'Creating' and no LastUpdateStatus.
Emulator: Version '4', the unqualified ARN, State 'Active', LastUpdateStatus 'Successful'.
Why: the response names a version that is one ahead of the one AWS reports, so a caller that records it then addresses a version that does not hold this code.
Fix: as cause 2, plus the version counter the handler reads (see the publish-numbering issue filed alongside this one).
Traces: lambda-publish-version-paths-after-code-and-configuration-changes#task#12 (cluster of 2: also task#14).

Cause 4 of 6: GetFunctionConfiguration after a refused configuration update reports an in-flight update and the rejected Role.
AWS: after a configuration update that AWS refuses, the function is unchanged: LastUpdateStatus 'Successful', no LastUpdateStatusReason/LastUpdateStatusReasonCode, and Role still the previously accepted role ARN.
Emulator: LastUpdateStatus 'InProgress', LastUpdateStatusReason 'The function is being created.', LastUpdateStatusReasonCode 'Creating', and Role set to the role the update tried to apply.
Why: the refused update was partially committed - a caller reading the configuration sees a role AWS never accepted, and a waiter on LastUpdateStatus never settles.
Fix: the UpdateFunctionConfiguration handler - do not mutate stored configuration on a refused update.
Traces: lambda-configuration-members-bounds-and-revision-preconditions#task#20.

Cause 5 of 6: UpdateFunctionCode is refused 409 on a function AWS updates.
AWS: 200 with the updated FunctionConfiguration (State 'Pending', StateReason 'The function is being restored.', StateReasonCode 'Restoring').
Emulator: 409 ResourceConflictException and no configuration body.
Why: the update never happens; the caller sees a conflict on a function with no concurrent update, which is a retry-forever condition.
Fix: the UpdateFunctionCode handler's in-progress guard - it is latched by the stale in-flight state from cause 4.
Traces: lambda-configuration-members-bounds-and-revision-preconditions#task#21.

Cause 6 of 6: a stale RevisionId precondition is answered 409 instead of 412.
AWS: Smithy: UpdateFunctionCode errors include PreconditionFailedException @412 and ResourceConflictException @409. A RevisionId that does not match is 412 with `message` = 'The Revision Id provided does not match the latest Revision Id. Call the GetFunction/GetAlias API to retrieve the latest Revision Id' (fixed text, no request-derived part).
Emulator: 409 ResourceConflictException with 'The operation cannot be performed at this time. An update is in progress for resource: <function ARN>' (x-amzn-errortype: ResourceConflictException).
Why: 412 tells the caller to re-read the revision and retry with the new one; 409 tells it to wait for an update that is not running, so the client loops instead of refreshing.
Fix: the UpdateFunctionCode handler - evaluate the RevisionId precondition before (and independently of) the in-progress guard.
Traces: lambda-configuration-members-bounds-and-revision-preconditions#task#22.

## Evidence
Cause 1: expected `$.State` 'Pending', `$.StateReason` 'The function is being restored.', `$.StateReasonCode` 'Restoring'; actual State 'Active' and the two reason members absent.
Cause 2: expected `$.FunctionArn` '...:function:<name>:2' and no `$.LastUpdateStatus`; actual the unqualified ARN with LastUpdateStatus 'Successful'.
Cause 3: expected `$.Version` '3'; actual '4'.
Cause 4: expected `$.LastUpdateStatus` 'Successful' and `$.Role` the accepted role ARN; actual 'InProgress' with LastUpdateStatusReason 'The function is being created.' and the refused role ARN.
Cause 5: expected 200 with the FunctionConfiguration; actual 409 with no body members.
Cause 6: expected 412 / 'The Revision Id provided does not match the latest Revision Id. Call the GetFunction/GetAlias API to retrieve the latest Revision Id'; actual 409 ResourceConflictException / 'The operation cannot be performed at this time. An update is in progress for resource: <arn>'.

## Steps to Reproduce
Replay lambda-dry-run-code-update-then-publish-with-prior-revision step task#5; lambda-list-aliases-and-versions-unissued-markers step task#4; lambda-publish-version-paths-after-code-and-configuration-changes step task#12; lambda-configuration-members-bounds-and-revision-preconditions steps task#20, task#21 and task#22.
