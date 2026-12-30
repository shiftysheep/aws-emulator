Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ivschat__logs.room-without-logging-configuration-is-not-recorded-until-attached
Issue-Key: ivschat__logs.room-without-logging-configuration-is-not-recorded-until-attached|_until_recorded#12|AssertionError|assert len(markers) < 20 and time.monotonic() < deadline, (
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ivschat#AmazonInteractiveVideoServiceChat
Issue-Commit: 12bd91930609551ed0126f4bdf353dbd595e6c3c

# ivschat: a room with a logging configuration attached records no message events to its CloudWatch log group

> _Note: this issue was identified against the code base at commit `12bd91930609551ed0126f4bdf353dbd595e6c3c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SendEvent

## Description
Cause 1 of 1: chat events sent to a room with an attached logging configuration are never recorded.
AWS: a room created without a logging configuration records nothing, and once a CloudWatch Logs logging configuration is attached (CreateLoggingConfiguration + UpdateRoom/CreateRoom with loggingConfigurationIdentifiers), every subsequent message/event in that room is delivered as a log event to the configured log group.
Emulator: after the logging configuration is attached, none of the marker events sent to the room is ever recorded — the log group stays empty for the whole polling window, so the attached state is indistinguishable from the unattached one.
Why: the whole point of an IVS Chat logging configuration — an auditable record of room activity — produces nothing, so a client that reads the log group to verify moderation/audit coverage sees no events for a room AWS would have logged.
Fix: the chat-event delivery path that writes a room's events to its attached logging configuration's CloudWatch Logs destination.
Traces: ivschat__logs.room-without-logging-configuration-is-not-recorded-until-attached.

## Evidence
AssertionError: "none of 2 marker events sent to an attached room was recorded" — the negative half (nothing recorded before attachment) holds, but after attaching the logging configuration the destination log group still returns no matching events within the 240 s budget.

## Steps to Reproduce
1. logs:CreateLogGroup.
2. ivschat:CreateRoom with no logging configuration; send events and confirm nothing is recorded.
3. ivschat:CreateLoggingConfiguration with a cloudWatchLogs destination naming that group, then attach it to the room (UpdateRoom loggingConfigurationIdentifiers).
4. Send marker events to the room and poll the log group — no event ever arrives.
