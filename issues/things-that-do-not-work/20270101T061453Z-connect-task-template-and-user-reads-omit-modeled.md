Issue-Source: trace-sweep-divergence
Issue-Trace: connect-task-template-lifecycle
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: connect-task-template-lifecycle connect-user-sign-out-all-sessions
Issue-Shape-Id: com.amazonaws.connect#AmazonConnectService
Issue-Key: connect|GetTaskTemplate|2xx->2xx|$.LastModifiedRegion
Issue-Key: connect|GetTaskTemplate|2xx->2xx|$.SnapshotVersion
Issue-Key: connect|GetTaskTemplate|2xx->2xx|$.Tags
Issue-Key: connect|GetTaskTemplate|4xx->2xx|$.message
Issue-Key: connect|GetTaskTemplate|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: connect|GetTaskTemplate|4xx->2xx|status
Issue-Key: connect|DescribeUser|2xx->2xx|$.User.AfterContactWorkConfigs
Issue-Key: connect|DescribeUser|2xx->2xx|$.User.AutoAcceptConfigs
Issue-Key: connect|DescribeUser|2xx->2xx|$.User.DirectoryUserId
Issue-Key: connect|DescribeUser|2xx->2xx|$.User.PersistentConnectionConfigs
Issue-Key: connect|DescribeUser|2xx->2xx|$.User.PhoneConfig.DeskPhoneNumber
Issue-Key: connect|DescribeUser|2xx->2xx|$.User.PhoneConfig.PersistentConnection
Issue-Key: connect|DescribeUser|2xx->2xx|$.User.PhoneNumberConfigs
Issue-Key: connect|DescribeUser|2xx->2xx|$.User.Tags
Issue-Key: connect|DescribeUser|2xx->2xx|$.User.VoiceEnhancementConfigs
Issue-Key: connect|DescribeUser|4xx->2xx|$.Message
Issue-Key: connect|DescribeUser|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: connect|DescribeUser|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.connect#AmazonConnectService
Issue-Trace-Services: com.amazonaws.connect#AmazonConnectService
Issue-Commit: c8296fb3c5a333fcafe1babb3d621cc3b6b9d44d

# connect task-template and user reads omit modeled members and never refuse a deleted resource

> _Note: this issue was identified against the code base at commit `c8296fb3c5a333fcafe1babb3d621cc3b6b9d44d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetTaskTemplate

## Description
Four causes in the connect crate's read path for task templates and users: two success responses drop members the recorded endpoint returns, and two reads of a resource that has just been deleted are answered 200 with the stale resource instead of 404 ResourceNotFoundException. A fixer must close all FOUR before submitting.

Cause 1 of 4 - GetTaskTemplate's 200 response omits Tags, LastModifiedRegion and SnapshotVersion.
AWS: Smithy (services/service-com-amazonaws-connect-amazonconnectservice): GetTaskTemplate -> GET /instance/{InstanceId}/task/template/{TaskTemplateId}, optional httpQuery member snapshotVersion; GetTaskTemplateResponse declares InstanceId, Id (required), Arn (required), Name (required), Description, ContactFlowId, SelfAssignFlowId, ContactHooks, Constraints, Defaults, Fields, Status, LastModifiedTime, CreatedTime and Tags (TagMap, @length 1..50). AWS returns Tags on every task-template read - an untagged template reads back as an empty map {}, not as an absent member - and additionally returns the replication members LastModifiedRegion (the Region the template was last written in) and SnapshotVersion (the template's current snapshot generation, '1' for a template never re-snapshotted). Those last two are recorded behavior only: the checked-in model does not declare them on GetTaskTemplateResponse, and the recording shows the live endpoint emitting them. The values are state-derived (the instance's Region; the template's snapshot counter), never the literals of one run.
Emulator: answers 200 with the template but with all three members absent. Replay reports $.LastModifiedRegion missing (expected 'us-west-2', got None), $.SnapshotVersion missing (expected '1', got None), $.Tags missing (expected {}, got None).
Why: a client that reads tags off a template to decide ownership/cost allocation sees `None` and concludes the template carries no tag map at all rather than an empty one - SDKs that type Tags as a map then NPE or silently skip the tag pass. Code that replicates templates across Regions has no LastModifiedRegion to compare and no SnapshotVersion to pin, so it cannot tell a locally written template from a replicated one or detect that the snapshot moved.
Fix: the connect crate's GetTaskTemplate handler and its task-template serializer - populate Tags from the stored template (emitting {} when empty) and emit the LastModifiedRegion / SnapshotVersion members the recorded endpoint returns.
Traces: connect-task-template-lifecycle#task#4.

Cause 2 of 4 - GetTaskTemplate on a deleted template answers 200 with the template instead of 404.
AWS: same operation; modeled client errors InvalidParameterException(@httpError 400), InvalidRequestException(400), ResourceNotFoundException(@httpError 404), ThrottlingException(429). Once DeleteTaskTemplate has removed a template, a subsequent GetTaskTemplate for that TaskTemplateId is refused with HTTP 404 ResourceNotFoundException whose body member is the lowercase `message` 'Failed to get task template: could not find template with given TaskTemplateId <TaskTemplateId>'. Fixed text: 'Failed to get task template: could not find template with given TaskTemplateId '; the single variable part is the TaskTemplateId taken verbatim from the request path. The recording also asserts the x-amzn-errortype header (shaped, value not asserted) - i.e. a typed error must be serialized, which a 200 cannot carry.
Emulator: answers HTTP 200 with a body and no error members at all. Replay reports status: expected 404, got 200; $.message missing; $headers.x-amzn-errortype missing. The delete therefore either does not remove the template from state or the read does not consult the deletion.
Why: deletion is unobservable. A client that deletes a template and polls until the read 404s loops forever; provisioning code that treats a successful read as 'already exists' skips re-creating a template that is gone, and teardown assertions in test suites pass against state that was never cleaned.
Fix: the connect crate's GetTaskTemplate handler and the task-template state store - have the delete path actually remove (or tombstone) the template and have the read refuse an unresolvable TaskTemplateId with 404 ResourceNotFoundException carrying the templated message above.
Traces: connect-task-template-lifecycle#task#8.

Cause 3 of 4 - DescribeUser's 200 response omits the per-channel configuration lists, DirectoryUserId, Tags and two PhoneConfig members.
AWS: Smithy (same model): DescribeUser -> GET /users/{InstanceId}/{UserId}, output member User (shape User). The User structure declares Id, Arn, Username, IdentityInfo, PhoneConfig, DirectoryUserId, SecurityProfileIds, RoutingProfileId, HierarchyGroupId, Tags (TagMap @length 1..50), AutoAcceptConfigs, AfterContactWorkConfigs, PhoneNumberConfigs, PersistentConnectionConfigs, VoiceEnhancementConfigs, LastModifiedTime and LastModifiedRegion. AWS materializes the per-channel configuration lists for every user, one entry per channel the instance supports (CHAT, EMAIL, TASK, VOICE), defaulted from the user's PhoneConfig - so AfterContactWorkConfigs, AutoAcceptConfigs, PhoneNumberConfigs, PersistentConnectionConfigs and VoiceEnhancementConfigs are present and non-empty on a user created with only a PhoneConfig; Tags reads back as {} when the user is untagged; PhoneConfig echoes DeskPhoneNumber ('' for a soft-phone user) and PersistentConnection; and DirectoryUserId is present (its value is directory-assigned, so the recording asserts only its shape).
Emulator: answers 200 with a User carrying only the members the create request set. Replay reports nine missing members on one step: $.User.AfterContactWorkConfigs, $.User.AutoAcceptConfigs, $.User.DirectoryUserId, $.User.PersistentConnectionConfigs, $.User.PhoneConfig.DeskPhoneNumber, $.User.PhoneConfig.PersistentConnection, $.User.PhoneNumberConfigs, $.User.Tags and $.User.VoiceEnhancementConfigs - all 'got None'. So the handler echoes stored input instead of projecting the full user record with its per-channel defaults.
Why: agent-configuration tooling reads these lists to decide ACW timeouts, auto-accept and persistent-connection behavior per channel; with the lists absent it cannot distinguish 'not configured' from 'channel not present' and will re-issue UpdateUser* calls on every reconciliation pass, or crash dereferencing a list it is modeled to receive. Tags absent (rather than {}) breaks the same tag consumers as Cause 1.
Fix: the connect crate's DescribeUser handler and the User projection in connect state - derive and emit the per-channel config lists from the user's PhoneConfig/channel set, default Tags to an empty map, echo PhoneConfig.DeskPhoneNumber / PersistentConnection, and assign a DirectoryUserId at user creation.
Traces: connect-user-sign-out-all-sessions#task#7.

Cause 4 of 4 - DescribeUser on a deleted user answers 200 with the user instead of 404.
AWS: same operation, modeled errors InternalServiceException(500), InvalidParameterException(400), InvalidRequestException(400), ResourceNotFoundException(@httpError 404), ThrottlingException(429). After DeleteUser, a DescribeUser for that UserId is refused HTTP 404 ResourceNotFoundException with body member `Message` (capital M, unlike GetTaskTemplate's lowercase `message`) 'User not found: <UserId>'. Fixed text 'User not found: '; the variable part is the UserId from the request path. The recording asserts x-amzn-errortype is present (value not asserted).
Emulator: answers HTTP 200. Replay reports status: expected 404, got 200; $.Message missing; $headers.x-amzn-errortype missing - the same 'deleted resource still readable' defect as Cause 2, in the user store.
Why: identical to Cause 2 - a caller cannot confirm the user was removed, so sign-out/offboarding workflows that poll for the 404 never terminate and re-provisioning logic believes the agent still exists.
Fix: the connect crate's DescribeUser handler and the user state store - remove the user on delete and refuse an unresolvable UserId with 404 ResourceNotFoundException carrying 'User not found: <UserId>' in the capital-M `Message` member.
Traces: connect-user-sign-out-all-sessions#task#12.

Related but NOT covering these: open issue 20261229T022323Z-connect-getmetricdatav2-and-stopcontactmediaprocessing-refusals-carry-wrong-status.md covers GetMetricDataV2 and StopContactMediaProcessing refusals only and carries neither of these fixtures; open issue 20261226T013313Z-connect-a-contact-started-into-a-queue-routing.md is about contact queueing, not these reads.

## Evidence
Replay of trace set simparity-wire-aws-v1, service=connect, emulator_up=true. Four net-new divergence clusters, 4 recorded steps:

1) divergence key service=connect|GetTaskTemplate|status=200->200|keys=$.LastModifiedRegion,$.SnapshotVersion,$.Tags - connect-task-template-lifecycle#task#4, expected 200, actual 200:
     $.LastModifiedRegion: missing (expected 'us-west-2', got None)
     $.SnapshotVersion:    missing (expected '1', got None)
     $.Tags:               missing (expected {}, got None)
   Value anatomy: LastModifiedRegion is the Region the template was last written in (state-derived, 'us-west-2' is this recording's value); SnapshotVersion is the template's snapshot generation; Tags is the template's tag map, {} when untagged.

2) divergence key service=connect|GetTaskTemplate|status=404->200|keys=$.message,$headers.x-amzn-errortype,status - connect-task-template-lifecycle#task#8, expected 404, actual 200:
     status: expected 404, got 200
     $.message: missing (expected 'Failed to get task template: could not find template with given TaskTemplateId 46b03586-52f8-450c-aa04-26b2682cf035', got None)
     $headers.x-amzn-errortype: missing (expected '<shaped-not-asserted>', got None)
   Message anatomy: fixed text 'Failed to get task template: could not find template with given TaskTemplateId '; variable part is the TaskTemplateId from the request path (the UUID above is this run's value only).

3) divergence key service=connect|DescribeUser|status=200->200|keys=$.User.AfterContactWorkConfigs,$.User.AutoAcceptConfigs,$.User.DirectoryUserId,$.User.PersistentConnectionConfigs,$.User.PhoneConfig.DeskPhoneNumber,$.User.PhoneConfig.PersistentConnection,$.User.PhoneNumberConfigs,$.User.Tags,$.User.VoiceEnhancementConfigs - connect-user-sign-out-all-sessions#task#7, expected 200, actual 200. All nine members 'got None'; the recording shows one AfterContactWorkConfigs/AutoAcceptConfigs entry per channel (CHAT, EMAIL, TASK, VOICE), PhoneNumberConfigs/PersistentConnectionConfigs/VoiceEnhancementConfigs for VOICE, Tags {}, PhoneConfig.DeskPhoneNumber '' and PhoneConfig.PersistentConnection true; DirectoryUserId asserted by shape only.

4) divergence key service=connect|DescribeUser|status=404->200|keys=$.Message,$headers.x-amzn-errortype,status - connect-user-sign-out-all-sessions#task#12, expected 404, actual 200:
     status: expected 404, got 200
     $.Message: missing (expected 'User not found: 5232c7c6-4e3a-454d-9d9c-b5fd8ac003d6', got None)
     $headers.x-amzn-errortype: missing (expected '<shaped-not-asserted>', got None)
   Message anatomy: fixed text 'User not found: '; variable part is the UserId from the request path.

No cluster in this bundle carries a stub_path or an owned_by.

## Steps to Reproduce
Cause 1 (connect-task-template-lifecycle#task#4):
1. Boot the emulator; bring up connect.
2. PUT /instance/{InstanceId}/task/template (CreateTaskTemplate) with a valid Name and Fields, no Tags.
3. GET /instance/{InstanceId}/task/template/{TaskTemplateId} (GetTaskTemplate).
4. Expect 200 carrying Tags: {}, LastModifiedRegion (the instance's Region) and SnapshotVersion ('1').
5. Observe 200 with all three members absent.

Cause 2 (connect-task-template-lifecycle#task#8):
1. Create a task template as above, then DELETE it (DeleteTaskTemplate).
2. GET the same TaskTemplateId.
3. Expect 404 ResourceNotFoundException with message 'Failed to get task template: could not find template with given TaskTemplateId <that id>' and an x-amzn-errortype header.
4. Observe 200 with the template body and no error members.

Cause 3 (connect-user-sign-out-all-sessions#task#7):
1. CreateUser with a soft-phone PhoneConfig and no Tags.
2. GET /users/{InstanceId}/{UserId} (DescribeUser).
3. Expect User to carry AfterContactWorkConfigs, AutoAcceptConfigs, PhoneNumberConfigs, PersistentConnectionConfigs, VoiceEnhancementConfigs, DirectoryUserId, Tags {} and PhoneConfig.DeskPhoneNumber/PersistentConnection.
4. Observe all nine members absent.

Cause 4 (connect-user-sign-out-all-sessions#task#12):
1. Create a user, then DeleteUser it.
2. DescribeUser the same UserId.
3. Expect 404 ResourceNotFoundException with Message 'User not found: <UserId>'.
4. Observe 200 with the user body.
