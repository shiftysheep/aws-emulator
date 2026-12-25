Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: eventbridgev2__iam__scheduler.schedule-v2-bus-source-over-256-characters-rejected
Issue-Key: eventbridgev2__iam__scheduler|CreateSchedule|ValidationException
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.eventbridgev2#AWSEventsV2 com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.scheduler#AWSChronosService
Issue-Commit: 30a595a5a2954a686f48fc86814f4a8801cb5db4

# scheduler CreateSchedule refuses every target carrying Target.EventBridgePutEventsV2Parameters, so a schedule publishing to an EventBridge v2 event bus can never be created

> _Note: this issue was identified against the code base at commit `30a595a5a2954a686f48fc86814f4a8801cb5db4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSchedule

## Description
Cause 1 of 1: EventBridge Scheduler's CreateSchedule rejects the modeled templated target block `Target.EventBridgePutEventsV2Parameters` for EVERY target ARN, including the EventBridge v2 event bus whose PutEvents it templates. Failing check: eventbridgev2__iam__scheduler.schedule-v2-bus-source-over-256-characters-rejected.

AWS: Smithy (services/service-com-amazonaws-scheduler-awschronosservice/smithy-model/com-amazonaws-scheduler-awschronosservice.json) declares `com.amazonaws.scheduler#Target$EventBridgePutEventsV2Parameters` -> `EventBridgePutEventsV2Parameters`, documented as "The templated target type for the EventBridge event bus v2 PutEvents API operation", with required members `DetailType` (@length 1..128) and `Source` (@length 1..256, pattern ^(?=[/\.\-_A-Za-z0-9]+)((?!aws\.).*)|(\$(\.[\w_-]+(\[(\d+|\*)\])*)*)$). CreateSchedule models `ValidationException` (HTTP 400) only for input that fails a constraint. Recorded behavior: a CreateSchedule whose `Target.Arn` is the ARN of an EventBridge v2 event bus (created by eventbridgev2 CreateEventBus) and whose `Target.EventBridgePutEventsV2Parameters` carries a DetailType and a 256-character Source is ACCEPTED, and GetSchedule echoes that block back verbatim together with the bus ARN as `Target.Arn`. Only a Source one character over the bound is refused, with ValidationException and the message template `1 validation error detected: Value '<source>' at 'target.eventBridgePutEventsV2Parameters.source' failed to satisfy constraint: Member must have length less than or equal to 256` — every word of that sentence is fixed text except `<source>` (the Source string from the request) and the bound 256 (the member's modeled @length max); and the refused name is then unknown to the service, GetSchedule answering ResourceNotFoundException `Schedule <name> does not exist.` whose only variable part is the schedule name from the request.

Emulator: the very first, in-bounds create is refused — HTTP 400 ValidationException with the message `Parameters EventBridgePutEventsV2Parameters not supported for the target.` The refusal is unconditional: services/service-com-amazonaws-scheduler-awschronosservice/src/state/target_parameters.rs maps this block to `NO_TARGET_PERFORMS_IT` (`None`), and `target_parameters_violation` refuses any block whose mapped vendor differs from the target ARN's vendor, so no ARN can ever satisfy it. Its sibling `EventBridgePutRawEventsParameters` is mapped to the EventBridge namespace and is admitted on the same bus.

Why: a client that configures the documented templated v2-PutEvents target gets a hard 400 and cannot create the schedule at all — the whole "schedule publishes to an EventBridge v2 bus" path is unreachable, and schedules written by CloudFormation/CDK templates that use this target fail to deploy. Because the accepted create never lands, the downstream contract of the same check (the 256-character Source stored verbatim, the one-over refusal wording, and the not-found wording for the refused name) is also unverifiable; those are consequences of this one cause, not separate findings.

Fix: the scheduler target validation that CreateSchedule (and UpdateSchedule, which shares it) applies before persisting — the templated-block/target-ARN pairing table must admit `EventBridgePutEventsV2Parameters` on an EventBridge event-bus target, as it already does for `EventBridgePutRawEventsParameters`, and the `Source` bound must then be reported with AWS's "N validation error(s) detected: Value '<value>' at '<member path>' failed to satisfy constraint: ..." template rather than a block-not-supported sentence.

Traces: eventbridgev2__iam__scheduler.schedule-v2-bus-source-over-256-characters-rejected. Code sites: services/service-com-amazonaws-scheduler-awschronosservice/src/state/target_parameters.rs lines 101-107 (the block mapped to NO_TARGET_PERFORMS_IT), line 142 (NO_TARGET_PERFORMS_IT), lines 154-160 (target_parameters_violation), lines 76-78 (the message), and the call site services/service-com-amazonaws-scheduler-awschronosservice/src/ops/create_schedule.rs line 292.

## Evidence
Expected (recorded AWS): CreateSchedule{Name, GroupName, ScheduleExpression 'rate(14 days)', State DISABLED, FlexibleTimeWindow{Mode OFF}, Target{Arn=<v2 event bus ARN>, RoleArn=<scheduler role>, EventBridgePutEventsV2Parameters{DetailType='Parcel Sorted', Source=<256 chars>}}} -> HTTP 200 with ScheduleArn; GetSchedule returns Target.EventBridgePutEventsV2Parameters == {DetailType:'Parcel Sorted', Source:<the same 256 chars>} and Target.Arn == the bus ARN. A 257-character Source -> HTTP 400 ValidationException, message "1 validation error detected: Value '<source>' at 'target.eventBridgePutEventsV2Parameters.source' failed to satisfy constraint: Member must have length less than or equal to 256"; GetSchedule on that name -> ResourceNotFoundException "Schedule <name> does not exist."

Actual (emulator): the in-bounds create is refused — botocore.errorfactory.ValidationException: An error occurred (ValidationException) when calling the CreateSchedule operation: Parameters EventBridgePutEventsV2Parameters not supported for the target. No schedule is created, so GetSchedule and the over-limit leg are never reached.

## Steps to Reproduce
1. eventbridgev2: CreateEventBus(Name=<bus>) and wait until DescribeEventBus reports State=ACTIVE; keep its EventBusArn.
2. iam: CreateRole trusting scheduler.amazonaws.com and PutRolePolicy allowing events:PutEvents on that bus ARN.
3. scheduler: CreateScheduleGroup(Name=<group>).
4. scheduler: CreateSchedule(Name=<name>, GroupName=<group>, ScheduleExpression='rate(14 days)', State='DISABLED', FlexibleTimeWindow={'Mode':'OFF'}, Target={'Arn': <EventBusArn>, 'RoleArn': <role ARN>, 'EventBridgePutEventsV2Parameters': {'DetailType': 'Parcel Sorted', 'Source': 'com.example.sorting-hub.' + 'r'*232}}).
   Observed: HTTP 400 ValidationException "Parameters EventBridgePutEventsV2Parameters not supported for the target." Expected: HTTP 200 and a schedule whose GetSchedule echoes the block verbatim.
5. Repeat step 4 with a Source one character longer (257) and expect ValidationException "1 validation error detected: Value '<source>' at 'target.eventBridgePutEventsV2Parameters.source' failed to satisfy constraint: Member must have length less than or equal to 256", then GetSchedule on that name expecting ResourceNotFoundException "Schedule <name> does not exist."
