Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: mediaconvert.job-canceled-event-delivered-via-eventbridge
Issue-Shape-Id: com.amazonaws.mediaconvert#MediaConvert
Issue-Key: mediaconvert.job-canceled-event-delivered-via-eventbridge|_drain_job_statuses#38|Timeout|resp = sqs.receive_message(QueueUrl=queue_url, MaxNumberOfMessages=10, WaitTimeSeconds=10)
Issue-Finder-Service: com.amazonaws.mediaconvert#MediaConvert
Issue-Trace-Services: com.amazonaws.mediaconvert#MediaConvert
Issue-Commit: 2964a2cf4a9b1736164ddd27c5672dbb2128a12c

# mediaconvert: job state transitions publish no "MediaConvert Job State Change" event to EventBridge, so a rule/target wired to a job's ERROR event never fires

> _Note: this issue was identified against the code base at commit `2964a2cf4a9b1736164ddd27c5672dbb2128a12c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateJob

## Description
Cause 1 of 1: MediaConvert never emits a Job State Change event onto the EventBridge default bus for any job transition, so an EventBridge rule matching source=aws.mediaconvert / detail-type="MediaConvert Job State Change" with an SQS target receives nothing, ever. Failing check: mediaconvert.job-canceled-event-delivered-via-eventbridge.

AWS: recorded behavior only for the event envelope (the event is not part of the MediaConvert Smithy model; Smithy only models the states it reports -- JobStatus = SUBMITTED | PROGRESSING | COMPLETE | CANCELED | ERROR, and Job$Id / Job$Status, which the event's detail mirrors). AWS MediaConvert publishes an event to the account's default EventBridge bus each time a job changes state once the job has begun processing (documented under "How AWS Elemental MediaConvert jobs progress"). The event is a standard EventBridge envelope with "source": "aws.mediaconvert", "detail-type": "MediaConvert Job State Change", and a "detail" object carrying at least "jobId" (the job id returned by CreateJob) and "status" (the job's new JobStatus, e.g. ERROR). All of those values -- the job id, the status, the queue/timestamps -- come from the job and the request; only the two string literals "aws.mediaconvert" and "MediaConvert Job State Change" and the member names jobId/status are fixed text. Correspondingly, a job that is canceled before it ever begins processing emits NO Job State Change event: the absence is part of the behavior.

Emulator: a job created on an ACTIVE queue does reach a terminal state (per open issue 20261024T051247Z-mediaconvert-getjob-wrong-behavior.md the emulator flips every job to ERROR within ~750 ms of CreateJob), but no event is ever delivered to a rule that matches aws.mediaconvert. The check creates an SQS queue, PutRule with the pattern {"source":["aws.mediaconvert"],"detail-type":["MediaConvert Job State Change"]}, PutTargets to the queue ARN (FailedEntryCount 0), grants events.amazonaws.com sqs:SendMessage, then submits a job and drains the SQS queue for its ERROR event. Nothing ever arrives: the drain loop never yields a message and the check runs out of time ("Check timed out after 60.0s") while polling, rather than failing on the control-plane asserts before it -- GetJob reports CANCELED for the canceled job as expected. The emulator publishes no event on any MediaConvert job transition, so the EventBridge hop is simply absent, not merely mis-shaped.

Why: every event-driven MediaConvert workflow breaks silently. The normal production pattern is not to poll GetJob but to react to Job State Change events (notify on COMPLETE, alarm/retry on ERROR, fan out to SQS/Lambda/SNS). Against this emulator such a client wires up a rule and a target successfully, the job runs and terminates, and the downstream step never runs and never errors -- the pipeline just stalls forever. A client that also asserts the negative (no event for a job canceled before it started) cannot distinguish "correctly silent" from "emits nothing at all", so it passes the negative case for the wrong reason.

Fix: the MediaConvert job state machine -- the same component that transitions a job out of SUBMITTED (the settle/transition path in the mediaconvert crate's state, which the open issue above cites as src/state.rs settle_job) -- must publish a Job State Change event onto the emulator's EventBridge default bus on each transition of a job that has begun processing, with source "aws.mediaconvert", detail-type "MediaConvert Job State Change", and detail.jobId / detail.status taken from the job record, and must publish nothing for a job canceled while still SUBMITTED. The event then needs to flow through the existing EventBridge rule-matching and target-delivery path so an SQS target receives the envelope.

Traces: mediaconvert.job-canceled-event-delivered-via-eventbridge.

## Evidence
Check mediaconvert.job-canceled-event-delivered-via-eventbridge, verdict mismatch, detail "Check timed out after 60.0s".

Expected (AWS): after CreateJob on an ACTIVE queue and the job entering a terminal state, an EventBridge rule with EventPattern {"source":["aws.mediaconvert"],"detail-type":["MediaConvert Job State Change"]} and an SQS target delivers a message whose JSON body has source == "aws.mediaconvert", detail-type == "MediaConvert Job State Change", detail.jobId == the Id returned by CreateJob and detail.status == the job's new status (here "ERROR"). Expected for the control job: a job canceled while still SUBMITTED on a PAUSED queue produces no event with that jobId.

Actual (emulator): PutRule and PutTargets succeed (FailedEntryCount == 0) and SetQueueAttributes installs the events.amazonaws.com SendMessage policy, the canceled job reaches CANCELED via GetJob, and the submitted job terminates, but ReceiveMessage on the target queue returns no messages at all; the check exhausts its wall clock inside _poll_for_job_event, which only returns on a matching detail.jobId/detail.status pair. No message bearing source "aws.mediaconvert" is ever delivered, for any job status.

Related but not covering it: 20261024T051247Z-mediaconvert-getjob-wrong-behavior.md (jobs terminate in ERROR ~750 ms after CreateJob and never reach PROGRESSING/COMPLETE) is about the job's own reported states; it does not ask for any event to be published. 20261022T040904Z-mediaconvert-queue-job-control-plane-4-fidelity-divergences.md covers queue/job control-plane refusals only.

## Steps to Reproduce
1. Boot the emulator; point mediaconvert, events, sqs and iam clients at it.
2. sqs.create_queue(QueueName='mc-evt'); read its QueueArn via get_queue_attributes(AttributeNames=['QueueArn']).
3. events.put_rule(Name='mc-rule', EventPattern='{"source":["aws.mediaconvert"],"detail-type":["MediaConvert Job State Change"]}'); events.put_targets(Rule='mc-rule', Targets=[{'Id':'sqs-target','Arn':<queue arn>}]) -- observe FailedEntryCount 0.
4. sqs.set_queue_attributes(QueueUrl=..., Attributes={'Policy': <allow events.amazonaws.com sqs:SendMessage on that queue>}).
5. iam.create_role(... mediaconvert.amazonaws.com trust ...); mc.create_queue(Name='q-active'); mc.create_job(Role=<role arn>, Queue='q-active', Settings={'Inputs':[{'FileInput':'s3://b/in.mp4'}],'OutputGroups':[{'Name':'File Group','OutputGroupSettings':{'Type':'FILE_GROUP_SETTINGS','FileGroupSettings':{'Destination':'s3://b/out/'}},'Outputs':[{'ContainerSettings':{'Container':'MP4'},'VideoDescription':{'CodecSettings':{'Codec':'H_264','H264Settings':{'RateControlMode':'QVBR','QvbrSettings':{'QvbrQualityLevel':7},'MaxBitrate':5000000}}}}]}]}).
6. Poll mc.get_job(Id=<id>) until it leaves SUBMITTED (the emulator terminates it within ~1 s).
7. Loop sqs.receive_message(QueueUrl=..., MaxNumberOfMessages=10, WaitTimeSeconds=10) for a minute.
8. Expect at least one message whose body has source 'aws.mediaconvert', detail-type 'MediaConvert Job State Change' and detail.jobId == <id> with detail.status == the job's terminal status; observe that the queue stays empty indefinitely.
