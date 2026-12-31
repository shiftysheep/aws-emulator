Issue-Source: trace-sweep-divergence
Issue-Trace: scheduler-create-schedule-ecs-task-tag-key-empty-and-overlong-refused
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: scheduler-create-schedule-ecs-task-tag-key-empty-and-overlong-refused
Issue-Shape-Id: com.amazonaws.scheduler#AWSChronosService
Issue-Key: scheduler|CreateSchedule|4xx->2xx|$.Message
Issue-Key: scheduler|CreateSchedule|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: scheduler|CreateSchedule|4xx->2xx|status
Issue-Key: scheduler|GetSchedule|4xx->2xx|$.Message
Issue-Key: scheduler|GetSchedule|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: scheduler|GetSchedule|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.scheduler#AWSChronosService
Issue-Trace-Services: com.amazonaws.scheduler#AWSChronosService
Issue-Commit: ac87767695ab85b478d91f98ec9274a1529f816f

# scheduler: CreateSchedule accepts an empty EcsParameters tag key instead of refusing it, so the schedule is created and GetSchedule answers 200

> _Note: this issue was identified against the code base at commit `ac87767695ab85b478d91f98ec9274a1529f816f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSchedule

## Description
Two causes, one root fault: EventBridge Scheduler's CreateSchedule does not validate the tag keys carried in Target.EcsParameters.Tags, so a schedule AWS refuses is admitted, persisted and then readable.

Cause 1 of 2: CreateSchedule does not reject an EcsParameters tag entry whose key is the empty string.
AWS: Smithy model com.amazonaws.scheduler — CreateSchedule input Target (required) -> EcsParameters.Tags targets `Tags` (list, @length min 0 max 50) whose member is `TagMap` (map) with key `TagKey` @length min 1 max 128 and value `TagValue` @length min 1 max 256; CreateSchedule models ValidationException (errorKind client, httpError 400, required member `Message`). A tag key of "" violates the TagKey minimum length, so AWS refuses the request before creating anything. The recorded response is HTTP 400 with the error shaped as ValidationException (x-amzn-errortype header present) and `Message` = "ECS tag key must not be null or empty." — that whole sentence is FIXED text for this error class (it names no request value, no id and no limit), so it must be reproduced verbatim; the only request-derived part of this cause is which tag entry triggers it.
Emulator: returns HTTP 200 with a normal CreateScheduleOutput. There is no `Message` member and no x-amzn-errortype header at all (replay detail: "status: expected 400, got 200; $.Message: missing (expected 'ECS tag key must not be null or empty.', got None); $headers.x-amzn-errortype: missing"). The schedule is created.
Why: a client that relies on AWS refusing a malformed ECS tag set gets a success it must never get. The schedule now exists with a tag key that no ECS RunTask call will accept, so the fault surfaces much later as a failed invocation rather than as a synchronous 400 the caller can correct; code that asserts on ValidationException for bad tag input sees none, and any cleanup/rollback keyed to the failure never runs.
Fix: CreateSchedule's input validation for Target.EcsParameters.Tags — enforce the TagKey @length min 1 (and the max 128 bound) per map entry across every entry of the Tags list, and emit ValidationException (400) with the fixed message above before the schedule is written to state.
Traces: scheduler-create-schedule-ecs-task-tag-key-empty-and-overlong-refused#task#5 (CreateSchedule, verdict mismatch, expected 400 got 200).

Cause 2 of 2: GetSchedule answers 200 for a schedule name whose creation AWS refused, instead of ResourceNotFoundException.
AWS: Smithy model com.amazonaws.scheduler — GetSchedule models ResourceNotFoundException (errorKind client, httpError 404). Because the CreateSchedule of cause 1 is refused, the name was never created, so the follow-up GetSchedule for that name is a 404. The recorded response is HTTP 404 with the error shaped as ResourceNotFoundException (x-amzn-errortype header present) and `Message` = "Schedule <name> does not exist." — "Schedule " and " does not exist." are the FIXED text, and <name> is a value taken from the request (the GetSchedule Name path label; the recording happens to show the generated probe name, which is not part of the requirement).
Emulator: returns HTTP 200 with a populated GetScheduleOutput for that name, with no `Message` and no x-amzn-errortype header (replay detail: "status: expected 404, got 200; $.Message: missing (expected 'Schedule sim2real-probe-schtk-no-44d2817b does not exist.', got None); $headers.x-amzn-errortype: missing").
Why: the emulator's state diverges from AWS's for the rest of the session — a resource AWS says does not exist is readable, listable and deletable here. A client probing existence after a refused create reads the schedule as live and skips the create/retry branch it would take against AWS.
Fix: this is downstream of cause 1 — the schedule must never enter state — but the GetSchedule handler's not-found path must also be confirmed to raise ResourceNotFoundException (404) with the message template above for any unknown name/group pair rather than returning a synthesized 200.
Traces: scheduler-create-schedule-ecs-task-tag-key-empty-and-overlong-refused#task#7 (GetSchedule, verdict mismatch, expected 404 got 200).

No open issue covers this: the existing scheduler issues concern target delivery (SQS/SNS/Batch/MQ/SageMaker invocation), CloudFormation resource mapping and KMS denial wording, none of them CreateSchedule's EcsParameters tag validation.

## Evidence
Fixture scheduler-create-schedule-ecs-task-tag-key-empty-and-overlong-refused, replayed against the emulator (70 fixtures, 750 steps, 2 mismatches — both here).

Step task#5 — CreateSchedule with Target.EcsParameters.Tags containing an entry whose key is the empty string:
  expected: HTTP 400, x-amzn-errortype present (ValidationException), $.Message = "ECS tag key must not be null or empty."
  actual:   HTTP 200, no x-amzn-errortype header, $.Message missing (CreateScheduleOutput returned, schedule created)
  divergence_key: service=scheduler|CreateSchedule|status=400->200|keys=$.Message,$headers.x-amzn-errortype,status

Step task#7 — GetSchedule for that same (never-to-exist) schedule name:
  expected: HTTP 404, x-amzn-errortype present (ResourceNotFoundException), $.Message = "Schedule <name> does not exist."
  actual:   HTTP 200, no x-amzn-errortype header, $.Message missing (full GetScheduleOutput returned)
  divergence_key: service=scheduler|GetSchedule|status=404->200|keys=$.Message,$headers.x-amzn-errortype,status

Model basis: TagMap key TagKey @length min 1 max 128; CreateSchedule errors include ValidationException (400); GetSchedule errors include ResourceNotFoundException (404).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus), or drive the two calls directly against the scheduler endpoint.
2. POST /schedules/<name> (CreateSchedule) with a required FlexibleTimeWindow and a Target whose Arn is an ECS cluster, RoleArn is set, and EcsParameters = {TaskDefinitionArn: <arn>, Tags: [{"": "some-value"}]} — i.e. one tag map entry with an empty-string key.
   Expected: HTTP 400, x-amzn-errortype naming ValidationException, body {"Message": "ECS tag key must not be null or empty."}.
   Observed: HTTP 200 with a CreateScheduleOutput containing a ScheduleArn.
3. GET /schedules/<name>?groupName=<group> (GetSchedule) for that same name.
   Expected: HTTP 404, x-amzn-errortype naming ResourceNotFoundException, body {"Message": "Schedule <name> does not exist."}.
   Observed: HTTP 200 with a fully populated GetScheduleOutput, proving the refused schedule was persisted.
4. Re-replay fixture scheduler-create-schedule-ecs-task-tag-key-empty-and-overlong-refused steps task#5 and task#7 to confirm both causes are closed.
