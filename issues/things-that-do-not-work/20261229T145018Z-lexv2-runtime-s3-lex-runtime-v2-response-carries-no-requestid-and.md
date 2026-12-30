Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lexv2-runtime__s3.audio-log-stores-a-spoken-turn-in-s3-and-nothing-for-a-typed-one
Issue-Key: lexv2-runtime__s3.audio-log-stores-a-spoken-turn-in-s3-and-nothing-for-a-typed-one|run#34|KeyError|request_id = turn["ResponseMetadata"]["RequestId"]
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.lexruntimev2#AWSDeepSenseRunTimeServiceApi2_0 com.amazonaws.s3#AmazonS3
Issue-Commit: e6cf1d14cf56983e8e7fe83a4d5502d0ee8296e2

# lex-runtime-v2 response carries no RequestId, and the spoken-turn audio log is never stored in S3

> _Note: this issue was identified against the code base at commit `e6cf1d14cf56983e8e7fe83a4d5502d0ee8296e2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RecognizeUtterance

## Description
Cause 1 of 1: the lexv2-runtime response metadata has no RequestId, so the audio-logging behaviour behind it cannot even be reached.
AWS: every Lex V2 runtime response carries the x-amzn-RequestId header, which botocore surfaces as ResponseMetadata['RequestId']; a conversation-log configuration with audio logging then stores the spoken turn's audio object under the configured S3 prefix and stores nothing for a typed turn. Smithy: the lexv2-runtime operations are restJson1 with the standard AWS request-id header; the audio-log layout is recorded behavior only.
Emulator: the check fails with KeyError: 'RequestId' — the member is absent from ResponseMetadata, i.e. the response omits the request-id header entirely, and no audio object is observed.
Why: a client that correlates a turn to its logged audio by request id (the documented join key) crashes on a missing member; SDK retry/tracing instrumentation that reads RequestId also breaks. This is the member being absent, not a differing per-run value.
Fix: the lexv2-runtime response serializer (emit the x-amzn-RequestId header on every operation) and the conversation-log audio writer.
Traces: lexv2-runtime__s3.audio-log-stores-a-spoken-turn-in-s3-and-nothing-for-a-typed-one.

## Evidence
KeyError: 'RequestId' — raised reading ResponseMetadata['RequestId'] off the lexv2-runtime response; AWS always returns x-amzn-RequestId.

## Steps to Reproduce
1. Create a Lex V2 bot with a conversation-log configuration enabling audio logging to an S3 prefix.
2. Call lexv2-runtime with a spoken (audio) turn and read ResponseMetadata['RequestId'] from the response.
3. The member is absent; no audio object appears under the configured prefix.
