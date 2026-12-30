Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kinesisanalyticsv2__logs.logging-option-update-naming-an-unknown-option-id-rejected kinesisanalyticsv2__logs.logging-option-update-moves-application-logs-to-the-new-stream
Issue-Key: kinesisanalyticsv2__logs.logging-option-update-naming-an-unknown-option-id-rejected|run#29|AssertionError|assert msg == (f"The CloudWatchLoggingOptionId '{STRANGER_ID}' that you would like to update "
Issue-Key: kinesisanalyticsv2__logs.logging-option-update-moves-application-logs-to-the-new-stream|run#45|AssertionError|raise AssertionError("the running application wrote no event to the updated stream")
Issue-Finder-Service: com.amazonaws.kinesisanalyticsv2#KinesisAnalytics_20180523
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.kinesisanalyticsv2#KinesisAnalytics_20180523
Issue-Commit: 86acb4c4614224367d455d8d2600eeaa0670e431

# kinesisanalyticsv2__logs: 2 net-new causes — UpdateApplication's unknown-CloudWatchLoggingOptionId refusal uses non-AWS wording, and a RUNNING application never writes log events to the stream its logging option names

> _Note: this issue was identified against the code base at commit `86acb4c4614224367d455d8d2600eeaa0670e431`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateApplication

## Description
Two independent net-new root causes in the kinesisanalyticsv2 emulator's CloudWatch-logging surface, both grounded in failing behavioral checks listed under the suite heading `### kinesisanalyticsv2__logs`. Neither is marked ALREADY FILED or OWNED, and no open issue covers them: the open issues 20261222T191105Z-kinesisanalyticsv2-5-net-new-causes-createsnapshot-skips-the.md (snapshots), 20261223T020524Z-kinesisanalyticsv2-kms-exportsnapshot-ignores-destinationencryptionconfiguration-exported-objects-are.md (ExportSnapshot/KMS), 20261223T033723Z-kinesisanalyticsv2-describeapplicationoperation-resourcenotfoundexception-message-omits-the-quoted-application-name.md (DescribeApplicationOperation) and 20261226T150106Z-kinesisanalyticsv2-createsnapshot-refusing-a-name-held-by-a.md (CreateSnapshot) are all about other operations.

Cause 1 of 2: UpdateApplication's refusal of a CloudWatchLoggingOptionUpdates entry naming an unknown CloudWatchLoggingOptionId carries the wrong message text.
Failing check: kinesisanalyticsv2__logs.logging-option-update-naming-an-unknown-option-id-rejected
AWS: Smithy (com-amazonaws-kinesisanalyticsv2-kinesisanalytics-20180523) binds UpdateApplication to InvalidArgumentException, errorKind client, HTTP 400, and declares CloudWatchLoggingOptionUpdates on UpdateApplicationRequest. When an entry's CloudWatchLoggingOptionId is not one of the ids the application currently holds, AWS refuses with HTTP 400, error code InvalidArgumentException and the message "The CloudWatchLoggingOptionId '<id>' that you would like to update doesn't exist, please choose correct CloudWatchLoggingOptionId to update." — the fixed text is everything outside the quoted id, and the ONLY variable part is <id>, taken verbatim from the request's CloudWatchLoggingOptionUpdates[].CloudWatchLoggingOptionId. The message does not mention the application name at all. (Message text is recorded behavior; the status and code are modelled.)
Emulator: the status and error code are right (InvalidArgumentException), but the message reads "CloudWatch logging option '<id>' does not exist for application <application-name>." — entirely different fixed text, and it interpolates an extra variable (the application name) that AWS's message never contains.
Why: clients and operator tooling match on this message to distinguish a stale/unknown logging-option id from the other InvalidArgumentException causes of UpdateApplication (a bad ARN, a malformed update, a conflicting configuration), because the code alone does not discriminate. Against the emulator every such matcher falls through, so a recoverable "re-read the option ids and retry" path is reported as an unclassified argument error; log-pipeline automation that parses the quoted id out of the documented sentence also gets nothing.
Fix: the UpdateApplication handler's CloudWatchLoggingOptionUpdates validation — the branch that raises InvalidArgumentException when an update names an id absent from the application's CloudWatchLoggingOptionDescriptions must emit AWS's sentence with the request's id substituted and no application name.
Traces: kinesisanalyticsv2__logs.logging-option-update-naming-an-unknown-option-id-rejected — AssertionError: the unknown option id's message is "CloudWatch logging option '1.99' does not exist for application sim2real-xsvc-kdaopt-a2443f1fb582." ('1.99' and the application name are that run's values filling the template, not part of the requirement).

Cause 2 of 2: a RUNNING application emits no CloudWatch log events at all to the log stream its CloudWatchLoggingOption names.
Failing check: kinesisanalyticsv2__logs.logging-option-update-moves-application-logs-to-the-new-stream
AWS: recorded behavior only (the Smithy model describes the control-plane shapes, not the log emission). A Flink application created with CloudWatchLoggingOptions=[{LogStreamARN: <stream>}] and a CUSTOM MonitoringConfiguration at LogLevel INFO publishes application log events into the log stream named by its CURRENT logging option once StartApplication brings it to RUNNING; after UpdateApplication re-points that option by its id to a second stream, the events arrive in the second stream and the replaced stream receives none. The check's control-plane assertions all held in the emulator — the option id is well formed, the update bumps the version, DescribeApplication shows the same id on the second stream and version 1 still records the first — so the divergence is purely that no events are ever produced.
Emulator: after the application reaches RUNNING, GetLogEvents on the updated stream returns an empty event list for the whole wait budget; the check fails with "the running application wrote no event to the updated stream". The logging option is stored and read back faithfully but nothing is ever written to CloudWatch Logs for it.
Why: a client that provisions a KDA application and then relies on its CloudWatch log stream to tell whether the job started, which job id it is running, or why it failed, sees a permanently empty stream and cannot distinguish "application healthy and silent" from "job never started". Every log-driven readiness gate, alarm on an error pattern, and log-based debugging workflow is dead against the emulator; the related check kinesisanalyticsv2.running-application-code-update-restarts-the-job-from-the-new-package fails the same way ("no log event named job ... within 30s") but is already OWNED by 20261222T191105Z, so it is not re-filed here.
Fix: the application-lifecycle state machine for kinesisanalyticsv2 — the component that transitions an application to RUNNING must also emit the job lifecycle events into the log stream of the application's current CloudWatchLoggingOptionDescriptions entry (and stop writing to a stream an update replaced), using the logs service's PutLogEvents path.
Traces: kinesisanalyticsv2__logs.logging-option-update-moves-application-logs-to-the-new-stream — AssertionError: the running application wrote no event to the updated stream.

## Evidence
Cause 1 — UpdateApplication, CloudWatchLoggingOptionUpdates=[{CloudWatchLoggingOptionId: <id the app does not hold>, LogStreamARNUpdate: <stream two>}]:
  Expected (AWS): HTTP 400, Code=InvalidArgumentException, Message="The CloudWatchLoggingOptionId '<id>' that you would like to update doesn't exist, please choose correct CloudWatchLoggingOptionId to update."  (fixed text as shown; <id> is the request's CloudWatchLoggingOptionId)
  Actual (emulator): HTTP 400, Code=InvalidArgumentException, Message="CloudWatch logging option '<id>' does not exist for application <application-name>."  (observed instance: "CloudWatch logging option '1.99' does not exist for application sim2real-xsvc-kdaopt-a2443f1fb582.")
  Status and code match; only the message diverges. The post-refusal state assertions (version unchanged, option still on stream one) were not reached.

Cause 2 — CreateApplication(CloudWatchLoggingOptions=[stream one]) -> UpdateApplication(CloudWatchLoggingOptionUpdates -> stream two) -> StartApplication -> poll logs:GetLogEvents(logGroupName=<group>, logStreamName=<stream two>, startFromHead=True):
  Expected (AWS): at least one event in stream two while the application is RUNNING, and zero events in stream one after the stop.
  Actual (emulator): stream two stays empty for the entire budget; AssertionError "the running application wrote no event to the updated stream". Control-plane reads before this point all matched: ApplicationVersionId incremented by 1, DescribeApplication returned [(<option id>, <stream two ARN>)], DescribeApplicationVersion(1) still returned [<stream one ARN>].

## Steps to Reproduce
Cause 1:
1. logs:CreateLogGroup <group>; CreateLogStream "one" and "two" in it; build the two log-stream ARNs from the group ARN.
2. iam:CreateRole trusting kinesisanalytics.amazonaws.com, with logs:DescribeLogStreams/PutLogEvents on those streams.
3. kinesisanalyticsv2:CreateApplication(ApplicationName=<app>, RuntimeEnvironment=FLINK-1_20, ServiceExecutionRole=<role arn>, CloudWatchLoggingOptions=[{LogStreamARN=<one>}]); note the returned CloudWatchLoggingOptionId (form <digits>.<digits>) and ApplicationVersionId.
4. kinesisanalyticsv2:UpdateApplication(ApplicationName=<app>, CurrentApplicationVersionId=<version>, CloudWatchLoggingOptionUpdates=[{CloudWatchLoggingOptionId="1.99" (any well-formed id the app was not given), LogStreamARNUpdate=<two>}]).
5. Inspect Error.Code and Error.Message: the code is InvalidArgumentException as expected, the message is the emulator's own sentence instead of AWS's "The CloudWatchLoggingOptionId '1.99' that you would like to update doesn't exist, please choose correct CloudWatchLoggingOptionId to update."

Cause 2:
1. Create an S3 bucket and put a ZIPFILE PyFlink job (datagen -> blackhole) at code/log-target.zip; create the log group with streams "first-target" and "second-target"; create the service execution role with s3:GetObject plus logs:DescribeLogStreams/PutLogEvents.
2. kinesisanalyticsv2:CreateApplication(RuntimeEnvironment=FLINK-1_20, CloudWatchLoggingOptions=[{LogStreamARN=<first-target>}], ApplicationConfiguration with the S3 code location, kinesis.analytics.flink.run.options python=job.py, CUSTOM ParallelismConfiguration and CUSTOM MonitoringConfiguration LogLevel=INFO/MetricsLevel=APPLICATION).
3. kinesisanalyticsv2:UpdateApplication(CurrentApplicationVersionId=<v1>, CloudWatchLoggingOptionUpdates=[{CloudWatchLoggingOptionId=<the app's own id>, LogStreamARNUpdate=<second-target>}], re-sending the code location).
4. kinesisanalyticsv2:StartApplication(RunConfiguration ApplicationRestoreConfiguration=SKIP_RESTORE_FROM_SNAPSHOT); poll DescribeApplication to RUNNING.
5. Poll logs:GetLogEvents(logGroupName=<group>, logStreamName="second-target", startFromHead=True): it returns an empty events list indefinitely, where AWS delivers the running application's log events there.
