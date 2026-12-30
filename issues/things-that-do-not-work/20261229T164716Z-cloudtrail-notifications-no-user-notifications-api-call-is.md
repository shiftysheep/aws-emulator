Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__notifications.refused-notifications-calls-are-audited-with-their-error-code
Issue-Key: cloudtrail__notifications.refused-notifications-calls-are-audited-with-their-error-code|run#24|AssertionError|assert set(seen) == set(wanted), (
Issue-Finder-Service: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.notifications#Notifications
Issue-Commit: 12bd91930609551ed0126f4bdf353dbd595e6c3c

# cloudtrail__notifications: no User Notifications API call is recorded in CloudTrail event history — neither accepted reads nor refusals carrying an errorCode

> _Note: this issue was identified against the code base at commit `12bd91930609551ed0126f4bdf353dbd595e6c3c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssociateChannel

## Description
Cause 1 of 1: User Notifications calls produce no CloudTrail record.

AWS: User Notifications is served from us-east-1 and its calls are recorded by CloudTrail in that Region under eventSource `notifications.amazonaws.com`, returned by LookupEvents (EventSource=notifications.amazonaws.com) within the event-history delivery delay, whatever the outcome. An accepted `ListNotificationConfigurations` is recorded with `readOnly: true` and no `errorCode`; a refused `AssociateChannel` and a refused `ListChannels` on an unknown configuration carry `errorCode: ResourceNotFoundException` (readOnly false and true respectively); a refused `CreateNotificationConfiguration` whose name is off-pattern carries `errorCode: ValidationException` with `readOnly: false`. Each record's `awsRegion` is the Region serving the call and `recipientAccountId` is the caller's account; the variable parts of the records (configuration ARN, channel ARN, the submitted name) come from the request.

Emulator: event history holds nothing for this service. The refusals themselves are served correctly — AssociateChannel and ListChannels answer `ResourceNotFoundException` / `notification configuration with arn <arn> not found`, and CreateNotificationConfiguration answers `ValidationException` with the constraint sentence — but LookupEvents on EventSource=notifications.amazonaws.com returned zero of the four expected records for the whole delivery budget (`CloudTrail recorded [] of ['associate', 'control', 'create', 'list']`).

Why: an account cannot audit User Notifications at all: no configuration create, channel association or refused attempt is observable, so compliance rules, security detections and audit fan-out keyed on notifications.amazonaws.com never fire and a denied or malformed attempt leaves no trace.

Fix: the CloudTrail recording path for the User Notifications crate's operations — emitting an AwsApiCall record (eventSource notifications.amazonaws.com, eventName, readOnly, awsRegion, recipientAccountId, requestParameters, and errorCode on a refusal) for each served call, and its ingestion into event history.

Traces: cloudtrail__notifications.refused-notifications-calls-are-audited-with-their-error-code.

## Evidence
Verdict mismatch, detail: `AssertionError: CloudTrail recorded [] of ['associate', 'control', 'create', 'list'] within the delivery budget` (check_cloudtrail__notifications_refused_notifications_calls_are_audited_with_their_error_code.py:139), raised after all four notifications calls were served as expected.

Expected (us-east-1 event history, EventSource=notifications.amazonaws.com): a ListNotificationConfigurations record (readOnly true, errorCode null), an AssociateChannel record (readOnly false, errorCode ResourceNotFoundException), a ListChannels record (readOnly true, errorCode ResourceNotFoundException) and a CreateNotificationConfiguration record (readOnly false, errorCode ValidationException), each with awsRegion us-east-1 and recipientAccountId the caller's account.
Actual: LookupEvents returned no records for that event source at all.

## Steps to Reproduce
1. In us-east-1, call notifications.list_notification_configurations(channelArn=<an ARN never created>) — accepted, empty.
2. Call notifications.associate_channel(arn=<channel ARN>, notificationConfigurationArn=<configuration ARN never created>) and notifications.list_channels(notificationConfigurationArn=<the same>) — both refused ResourceNotFoundException.
3. Call notifications.create_notification_configuration(name="<a name containing spaces>", description=...) — refused ValidationException.
4. Poll cloudtrail.lookup_events(LookupAttributes=[{AttributeKey: EventSource, AttributeValue: notifications.amazonaws.com}], StartTime=<30 s before step 1>) in us-east-1.
5. AWS returns one record per call with the errorCode of each refusal; the emulator returns none.
