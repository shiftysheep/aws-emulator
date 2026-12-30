Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lexv2-runtime__logs.text-log-records-each-recognize-text-turn-only-for-an-alias-that-enables-it
Issue-Key: lexv2-runtime__logs.text-log-records-each-recognize-text-turn-only-for-an-alias-that-enables-it|_turn_records#33|AssertionError|raise AssertionError(f"within {cap_s}s the group logged {len(heard & set(probes))} "
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.lexruntimev2#AWSDeepSenseRunTimeServiceApi2_0
Issue-Commit: 12bd91930609551ed0126f4bdf353dbd595e6c3c

# lex-runtime-v2: RecognizeText turns are never written to the text log group of an alias whose conversation logging enables it

> _Note: this issue was identified against the code base at commit `12bd91930609551ed0126f4bdf353dbd595e6c3c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RecognizeText

## Description
Cause 1 of 1: text conversation logs are never delivered.
AWS: a bot alias whose conversationLogSettings enable text log settings writes one log record per RecognizeText turn to the configured CloudWatch Logs group (and an alias that does not enable it writes none), so each turn of a session is observable in that group shortly after the call.
Emulator: the group logged 0 of the session's 2 turns within the 240 s budget — the enabled alias produces no record at all, so the enabled and disabled aliases are indistinguishable.
Why: conversation logging is the documented way to audit and debug bot turns; a client reading the log group for an alias it configured for text logging sees an empty group and cannot distinguish "logging off" from "no traffic".
Fix: the conversation-logging delivery path driven by RecognizeText (text log settings → CloudWatch Logs).
Traces: lexv2-runtime__logs.text-log-records-each-recognize-text-turn-only-for-an-alias-that-enables-it.

## Evidence
AssertionError: "within 240.0s the group logged 0 of the session's 2 turns".

## Steps to Reproduce
1. logs:CreateLogGroup; build a Lex V2 bot with two aliases, one with conversationLogSettings.textLogSettings enabled against that group and one without.
2. Call lexv2-runtime:RecognizeText twice in one session against the logging-enabled alias.
3. Poll the log group (FilterLogEvents) for the turn records — none arrives.
