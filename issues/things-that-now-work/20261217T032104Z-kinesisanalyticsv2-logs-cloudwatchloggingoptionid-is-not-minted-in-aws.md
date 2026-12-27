Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kinesisanalyticsv2__logs.logging-option-update-moves-application-logs-to-the-new-stream kinesisanalyticsv2__logs.logging-option-update-naming-an-unknown-option-id-rejected
Issue-Key: kinesisanalyticsv2__logs.logging-option-update-moves-application-logs-to-the-new-stream|run#34|AssertionError|assert isinstance(option_id, str) and re.fullmatch(r"\d+\.\d+", option_id), (
Issue-Key: kinesisanalyticsv2__logs.logging-option-update-naming-an-unknown-option-id-rejected|run#24|AssertionError|assert isinstance(own_id, str) and re.fullmatch(r"\d+\.\d+", own_id), (
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.kinesisanalyticsv2#KinesisAnalytics_20180523
Issue-Commit: f4ab4d6cbe62f713104fdd698632d9378d48e43d

# kinesisanalyticsv2__logs: CloudWatchLoggingOptionId is not minted in AWS's <version>.<index> form, so logging options cannot be addressed for update

> _Note: this issue was identified against the code base at commit `f4ab4d6cbe62f713104fdd698632d9378d48e43d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AddApplicationCloudWatchLoggingOption / DescribeApplication / UpdateApplication

## Description
Cause 1 of 1: the id the service mints for an application's CloudWatch logging option has the wrong shape.
AWS: recorded behavior only for the form (the member is modelled as a plain string, `CloudWatchLoggingOptionDescription.CloudWatchLoggingOptionId`) — Kinesis Data Analytics mints the id as `<number>.<number>` (the application-version component and the option's index, e.g. the first option of version 1 reading `1.1`); clients read it from AddApplicationCloudWatchLoggingOption/DescribeApplication and pass it back in UpdateApplication to change or remove that option.
Emulator: the id it returns does not match `<number>.<number>` at all, so both checks stop at `the logging option's CloudWatchLoggingOptionId is not of the form <number>.<number>`.
Why: a client that round-trips the id (updating the logging option's destination, or deleting it) cannot construct a request the service will recognise, and a client that parses the id to learn which application version an option belongs to reads nonsense. The downstream behaviour both checks cover — moving an application's logs to a new stream, and refusing an update that names an unknown option id — is unreachable.
Fix: the kinesisanalyticsv2 handler/state that mints and stores CloudWatchLoggingOptionId (and the UpdateApplication path that looks an option up by it).
Traces: kinesisanalyticsv2__logs.logging-option-update-moves-application-logs-to-the-new-stream, kinesisanalyticsv2__logs.logging-option-update-naming-an-unknown-option-id-rejected

## Evidence
kinesisanalyticsv2__logs.logging-option-update-moves-application-logs-to-the-new-stream:
  AssertionError: the logging option's CloudWatchLoggingOptionId is not of the form <number>.<number>

kinesisanalyticsv2__logs.logging-option-update-naming-an-unknown-option-id-rejected:
  AssertionError: the logging option's CloudWatchLoggingOptionId is not of the form <number>.<number>

Expected: CloudWatchLoggingOptionId matching <number>.<number> (application version . option index).
Actual: an id of some other form.

## Steps to Reproduce
1. CreateApplication, then AddApplicationCloudWatchLoggingOption with a log stream ARN.
2. Read CloudWatchLoggingOptionDescriptions[].CloudWatchLoggingOptionId from the response or DescribeApplication — it does not match the <number>.<number> form AWS mints, so it cannot be passed back to UpdateApplication.
