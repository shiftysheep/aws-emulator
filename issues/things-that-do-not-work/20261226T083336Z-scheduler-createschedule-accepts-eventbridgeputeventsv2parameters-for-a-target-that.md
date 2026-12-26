Issue-Source: trace-sweep-divergence
Issue-Trace: scheduler-create-schedule-put-events-v2-source-length-limit
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: scheduler-create-schedule-put-events-v2-source-length-limit
Issue-Shape-Id: com.amazonaws.scheduler#AWSChronosService
Issue-Key: scheduler|CreateSchedule|4xx->2xx|$.Message
Issue-Key: scheduler|CreateSchedule|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: scheduler|CreateSchedule|4xx->2xx|status
Issue-Key: scheduler|GetSchedule|4xx->2xx|$.Message
Issue-Key: scheduler|GetSchedule|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: scheduler|GetSchedule|4xx->2xx|status
Issue-Key: scheduler|DeleteSchedule|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.scheduler#AWSChronosService
Issue-Trace-Services: com.amazonaws.scheduler#AWSChronosService
Issue-Commit: a9e09e9a3ee40558841d73fdfaa0d444e5d766f4

# scheduler: CreateSchedule accepts EventBridgePutEventsV2Parameters for a target that does not support them, so the refused schedule is created and then readable and deletable

> _Note: this issue was identified against the code base at commit `a9e09e9a3ee40558841d73fdfaa0d444e5d766f4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSchedule

## Description
3 net-new causes, all one chain: CreateSchedule does not validate the templated-target parameter block against the target it is attached to, so a schedule AWS refuses outright is instead created and persists, and every later lookup of that name answers from state instead of reporting it absent.

Cause 1 of 3 — CreateSchedule does not refuse an unsupported templated-parameter block (fixture scheduler-create-schedule-put-events-v2-source-length-limit, step task#4).
AWS: Smithy com.amazonaws.scheduler#Target documents that a schedule carries exactly one templated or universal target, and models each templated parameter block as its own optional member (EcsParameters, EventBridgeParameters, EventBridgePutEventsV2Parameters, EventBridgePutRawEventsParameters, KinesisParameters, SageMakerPipelineParameters, SqsParameters). The block supplied must be the one belonging to the target named by Target.Arn; when it is not, CreateSchedule (POST /schedules/{Name}, success 200) fails the request with its modelled ValidationException (com.amazonaws.scheduler#ValidationException, errorKind client, httpError 400, required member Message). The recorded response is HTTP 400 with the x-amzn-errortype header shaped for that error and body Message = "Parameters EventBridgePutEventsV2Parameters not supported for the target." In that message the fixed text is "Parameters ", " not supported for the target." and the only variable part is the offending member name taken from the request's Target structure (here EventBridgePutEventsV2Parameters) — no account, name or id from the recording belongs in the template.
Emulator: returns HTTP 200 with a CreateSchedule success body. No status, no Message and no x-amzn-errortype header are emitted (replay detail: "status: expected 400, got 200; $.Message: missing; $headers.x-amzn-errortype: missing"), and the schedule is committed to state.
Why: a client that configures a parameter block against the wrong target gets a success and a ScheduleArn, so a misconfiguration AWS rejects at the API boundary is silently accepted. The schedule then counts against the group, is returned by Get/ListSchedules, and the client's error path for ValidationException is never exercised — the misconfiguration surfaces later as a non-delivering schedule instead of as a request failure.
Fix: CreateSchedule's input validation in the scheduler service crate — the Target member cross-check that pairs the supplied templated-parameter block with the target kind implied by Target.Arn, and that raises ValidationException (400, Message as templated above) on mismatch. UpdateSchedule takes the same Target shape and needs the same check.
Traces: scheduler-create-schedule-put-events-v2-source-length-limit#task#4.

Cause 2 of 3 — GetSchedule returns a schedule that was never created (fixture scheduler-create-schedule-put-events-v2-source-length-limit, step task#5).
AWS: GetSchedule (GET /schedules/{Name}, success 200) models ResourceNotFoundException (com.amazonaws.scheduler#ResourceNotFoundException, errorKind client, httpError 404, required member Message). Because the CreateSchedule in cause 1 failed, the name is absent, and the recorded response is HTTP 404 with the shaped x-amzn-errortype header and Message = "Schedule <name> does not exist." Fixed text: "Schedule " and " does not exist."; the variable part is the schedule name from the request path (the recording's sim2real-probe-sched-v2-64ea8dd39b is one run's generated name, not part of the requirement).
Emulator: returns HTTP 200 with the schedule body; Message and x-amzn-errortype are absent (replay detail: "status: expected 404, got 200; $.Message: missing; $headers.x-amzn-errortype: missing").
Why: a client that reads back a name after a refused create is told the resource exists, so it cannot distinguish a created schedule from a rejected one and will skip the retry/repair path AWS's 404 drives.
Fix: follows from cause 1 (nothing should be in state to read), but GetSchedule's handler/state lookup must also keep returning ResourceNotFoundException with that message for an absent name.
Traces: scheduler-create-schedule-put-events-v2-source-length-limit#task#5.

Cause 3 of 3 — DeleteSchedule reports success for a schedule that does not exist (fixture scheduler-create-schedule-put-events-v2-source-length-limit, step teardown#8).
AWS: DeleteSchedule (DELETE /schedules/{Name}, empty success output, 200) models ResourceNotFoundException (httpError 404). It is marked @idempotent but is NOT tolerant of an absent name: deleting a schedule that was never created returns HTTP 404, as the recording shows for this step.
Emulator: returns HTTP 200 (replay detail: "status: expected 404, got 200").
Why: teardown and reconciliation logic that treats 404 as "already gone" versus 200 as "I deleted it" draws the wrong conclusion, and a cleanup pass cannot detect that the resource it meant to remove was never created.
Fix: follows from cause 1; DeleteSchedule's handler must raise ResourceNotFoundException (404) when the named schedule is not present in the group's state rather than returning an unconditional empty 200.
Traces: scheduler-create-schedule-put-events-v2-source-length-limit#teardown#8.

Not covered by any open issue: the open scheduler issues concern target invocation/delivery (scheduler__sqs SendMessage, iam__mq__scheduler, iam__sagemaker__scheduler__sts, scheduler__sns dead-lettering), CloudFormation resource handling for AWS::Scheduler::*, and KMS/EC2 interactions. None of them is about CreateSchedule request-time validation of the Target parameter block, and none carries this fixture's replay key.

## Evidence
Replay of fixture scheduler-create-schedule-put-events-v2-source-length-limit (trace set simparity-wire-aws-v1), 3 mismatched steps, 0 blocked, 0 errored.

Step task#4 — CreateSchedule
  Expected: HTTP 400; x-amzn-errortype shaped for ValidationException; body $.Message = "Parameters EventBridgePutEventsV2Parameters not supported for the target."
  Actual:   HTTP 200; $.Message missing; x-amzn-errortype missing; schedule created.
  divergence_key: service=scheduler|CreateSchedule|status=400->200|keys=$.Message,$headers.x-amzn-errortype,status

Step task#5 — GetSchedule
  Expected: HTTP 404; x-amzn-errortype shaped for ResourceNotFoundException; body $.Message = "Schedule <name> does not exist." (recorded: "Schedule sim2real-probe-sched-v2-64ea8dd39b does not exist.")
  Actual:   HTTP 200; $.Message missing; x-amzn-errortype missing.
  divergence_key: service=scheduler|GetSchedule|status=404->200|keys=$.Message,$headers.x-amzn-errortype,status

Step teardown#8 — DeleteSchedule
  Expected: HTTP 404 (ResourceNotFoundException)
  Actual:   HTTP 200
  divergence_key: service=scheduler|DeleteSchedule|status=404->200|keys=status

Model evidence (services/service-com-amazonaws-scheduler-awschronosservice/smithy-model/com-amazonaws-scheduler-awschronosservice.json):
  com.amazonaws.scheduler#Target — one templated/universal target per schedule; distinct optional members EcsParameters, EventBridgeParameters, EventBridgePutEventsV2Parameters, EventBridgePutRawEventsParameters, KinesisParameters, SageMakerPipelineParameters, SqsParameters.
  CreateSchedule — POST /schedules/{Name}, 200; errors include ValidationException (client, 400).
  GetSchedule — GET /schedules/{Name}, 200; errors include ResourceNotFoundException (client, 404).
  DeleteSchedule — DELETE /schedules/{Name}, 200, @idempotent; errors include ResourceNotFoundException (client, 404).
  ValidationException / ResourceNotFoundException — structure with required member Message (target String).

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay fixture scheduler-create-schedule-put-events-v2-source-length-limit from trace set simparity-wire-aws-v1.
3. Cause 1 (step task#4): POST /schedules/<name> (CreateSchedule) with a required Target whose Arn names a target that does not support EventBridge PutEvents v2, while also supplying Target.EventBridgePutEventsV2Parameters, plus the required ScheduleExpression and FlexibleTimeWindow. Expect HTTP 400, x-amzn-errortype shaped for ValidationException, and $.Message = "Parameters EventBridgePutEventsV2Parameters not supported for the target."; observe HTTP 200 and a ScheduleArn.
4. Cause 2 (step task#5): GET /schedules/<same name> (GetSchedule). Expect HTTP 404 with $.Message = "Schedule <same name> does not exist."; observe HTTP 200 with the schedule body.
5. Cause 3 (step teardown#8): DELETE /schedules/<same name> (DeleteSchedule). Expect HTTP 404 (ResourceNotFoundException); observe HTTP 200.
6. After fixing, re-replay fixture scheduler-create-schedule-put-events-v2-source-length-limit and confirm steps task#4, task#5 and teardown#8 all pass.
