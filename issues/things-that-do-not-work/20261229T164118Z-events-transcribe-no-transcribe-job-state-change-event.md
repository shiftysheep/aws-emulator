Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: events__transcribe.transcription-job-completed-event-reaches-the-rule-queue-naming-the-job
Issue-Key: events__transcribe.transcription-job-completed-event-reaches-the-rule-queue-naming-the-job|phase#2|AssertionError|raise AssertionError(f"{tag} {exc}") from exc
Issue-Finder-Service: com.amazonaws.transcribe#Transcribe
Issue-Trace-Services: com.amazonaws.eventbridge#AWSEvents com.amazonaws.transcribe#Transcribe
Issue-Commit: 843c57376d7c5641864bac5ddb5a86eb3e6e104a

# events__transcribe: no 'Transcribe Job State Change' event is ever published to the EventBridge default bus, so a default-bus rule targeting a queue receives nothing when a transcription job finishes

> _Note: this issue was identified against the code base at commit `843c57376d7c5641864bac5ddb5a86eb3e6e104a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartTranscriptionJob

## Description
Cause 1 of 1: a transcription job reaching a terminal state publishes no event to the EventBridge default event bus.
AWS: recorded behavior only — neither the transcribe nor the events Smithy model describes bus publication (it is a service-to-bus emission, not an API shape). The recording shows that when a transcription job reaches a terminal state, Amazon Transcribe publishes exactly ONE event to the account's default event bus with source 'aws.transcribe' and detail-type 'Transcribe Job State Change', whose detail is exactly {"TranscriptionJobName": <the job's name>, "TranscriptionJobStatus": <"COMPLETED" or "FAILED">} — the two member names are fixed, their values come from the job that finished. A default-bus rule whose EventPattern matches that source, detail-type and a detail.TranscriptionJobName prefix, with an SQS queue target whose policy allows events.amazonaws.com sqs:SendMessage from the rule ARN, receives that event as a message body within the normal delivery window.
Emulator: the wiring phase succeeds (PutRule returns the expected rule ARN, PutTargets reports FailedEntryCount 0, the queue policy is set), and three successive jobs are started and each polled to a terminal state — yet the queue stays completely empty. The failure reports the queue "held 0 message(s) of []" after 3 trigger(s), i.e. not a pattern-matching or detail-shape divergence: nothing at all is published or delivered. Both ends are candidates and the fix must establish which: Transcribe never emits the event to the default bus, and/or the default bus never delivers a matched event to an SQS target. Hypothesis: the transcribe job lifecycle has no bus-emission hook at all, since the queue receives zero messages of any source/detail-type.
Why: every event-driven transcription pipeline breaks. Clients do not poll GetTranscriptionJob in production; they wire a default-bus rule on 'Transcribe Job State Change' and react to COMPLETED/FAILED. Against this emulator such a consumer waits forever, and any test of the rule/target wiring passes (PutRule/PutTargets succeed) while the data path silently delivers nothing — the worst kind of false green.
Fix: the transcription-job lifecycle in the transcribe service's job-state transition path must publish a default-bus event on every terminal transition (source 'aws.transcribe', detail-type 'Transcribe Job State Change', detail holding exactly TranscriptionJobName and TranscriptionJobStatus), and the events service's default-bus rule-matching/target-delivery path must then deliver it to the SQS target. Note the many open issues of this same shape for other producers (e.g. events__swf StartWorkflowExecution, ec2__events AMI State Change, config__events__sqs): none of them covers the transcribe producer, so this is net-new.
Traces: events__transcribe.transcription-job-completed-event-reaches-the-rule-queue-naming-the-job.

## Evidence
Check events__transcribe.transcription-job-completed-event-reaches-the-rule-queue-naming-the-job

Phase 1/3 (wire) PASSED: a new SQS queue is created, its policy set to allow Principal {"Service": "events.amazonaws.com"} sqs:SendMessage on the queue ARN with Condition ArnEquals aws:SourceArn = the rule ARN; PutRule returned the expected arn:<partition>:events:<region>:<account>:rule/<rule>; PutTargets returned FailedEntryCount 0.
EventPattern used: {"source": ["aws.transcribe"], "detail-type": ["Transcribe Job State Change"], "detail": {"TranscriptionJobName": [{"prefix": "<bucket-prefix>"}]}}

Phase 2/3 (trigger) FAILED:
  AssertionError: [phase 2/3 trigger] no 'Transcribe Job State Change' event for this run reached the queue after 3 trigger(s); it held 0 message(s) of [], the last with detail []

Expected per trigger: StartTranscriptionJob on a 2 s silent 16 kHz mono WAV runs to COMPLETED, and one message reaches the queue whose body is an event with source 'aws.transcribe', detail-type 'Transcribe Job State Change' and detail exactly {"TranscriptionJobName": "<the started job>", "TranscriptionJobStatus": "COMPLETED"}.
Actual: zero messages of any source/detail-type over three jobs, each polled to a terminal state before the next trigger; the drain loop saw an empty queue throughout.

## Steps to Reproduce
1. Create an SQS queue and set its policy to allow Principal {"Service":"events.amazonaws.com"} Action sqs:SendMessage on the queue ARN, Condition ArnEquals aws:SourceArn = arn:<partition>:events:<region>:<account>:rule/<rule>.
2. events PutRule(Name=<rule>, EventPattern={"source":["aws.transcribe"],"detail-type":["Transcribe Job State Change"],"detail":{"TranscriptionJobName":[{"prefix":"<prefix>"}]}}) on the default bus, then PutTargets(Rule=<rule>, Targets=[{"Id":"queue","Arn":<queue arn>}]) — both succeed.
3. Put a 2 s silent 16 kHz mono 16-bit WAV object in an S3 bucket and StartTranscriptionJob(TranscriptionJobName='<prefix>-0', LanguageCode='en-US', MediaFormat='wav', Media={'MediaFileUri':'s3://<bucket>/silence.wav'}).
4. Poll GetTranscriptionJob until the job is COMPLETED (or FAILED).
5. ReceiveMessage on the queue (MaxNumberOfMessages=10, long poll) for up to 120 s. Observe: no messages at all. Repeat steps 3-5 twice more with '<prefix>-1' and '<prefix>-2' — the queue stays empty.
