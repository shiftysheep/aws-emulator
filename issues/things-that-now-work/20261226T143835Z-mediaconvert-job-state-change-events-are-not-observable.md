Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: mediaconvert.job-canceled-event-delivered-via-eventbridge
Issue-Shape-Id: com.amazonaws.mediaconvert#MediaConvert
Issue-Key: mediaconvert.job-canceled-event-delivered-via-eventbridge|_drain_job_statuses#38|Timeout|resp = sqs.receive_message(QueueUrl=queue_url, MaxNumberOfMessages=10, WaitTimeSeconds=10)
Issue-Finder-Service: com.amazonaws.mediaconvert#MediaConvert
Issue-Trace-Services: com.amazonaws.mediaconvert#MediaConvert
Issue-Commit: 276e7175b76d2b2a104f1ac433e7998b7a2b56f7

# MediaConvert job state change events are not observable on an EventBridge rule's SQS target: a submitted job's terminal transition never reaches the rule's queue

> _Note: this issue was identified against the code base at commit `276e7175b76d2b2a104f1ac433e7998b7a2b56f7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateJob

## Description
One net-new root cause in the MediaConvert emulator's event-source path (the other three mediaconvert failures in this run are excluded: mediaconvert.create-job-unassumable-role-forbidden is OWNED by 20261022T040904Z-mediaconvert-queue-job-control-plane-4-fidelity-divergences.md, and the two create-job-* transcode checks failed in the runner's local ffmpeg before any AWS call was made).

Cause 1 of 1: a job that begins processing on an ACTIVE queue and then terminates publishes no 'MediaConvert Job State Change' event that an EventBridge rule's SQS target can observe.

AWS: recorded behavior only for the event envelope (EventBridge events are not in the Smithy model); the model's own statement that this service is an event SOURCE is CreateJob$StatusUpdateInterval -- "Specify how often MediaConvert sends STATUS_UPDATE events to Amazon CloudWatch Events ... MediaConvert sends an update at this interval from the time the service begins processing your job to the time it completes the transcode or encounters an error" -- and the check cites https://docs.aws.amazon.com/mediaconvert/latest/ug/how-mediaconvert-jobs-progress.html. The recording shows: a job that starts on an ACTIVE queue and fails delivers, onto the account's default event bus, an event with source 'aws.mediaconvert', detail-type 'MediaConvert Job State Change' and a detail carrying that job's own jobId and status 'ERROR'; a rule whose EventPattern is {"source":["aws.mediaconvert"],"detail-type":["MediaConvert Job State Change"]} with an SQS queue target (the queue's resource policy allowing sqs:SendMessage to Principal.Service events.amazonaws.com under Condition ArnEquals aws:SourceArn <ruleArn>) receives that event as an SQS message, with the client making NO further MediaConvert call after CreateJob. The jobId, the rule ARN and the queue ARN are values taken from the request/state; the source and detail-type strings and the presence of detail.jobId / detail.status are the fixed requirement. The companion requirement in the same recording: a job CANCELED before it ever began processing emits NO such event.

Emulator: nothing matching the rule is ever delivered to the target queue. mediaconvert.job-canceled-event-delivered-via-eventbridge reaches its event-poll phase and then stalls there until the replay budget expires -- reported as 'Check timed out after 60.0s' with no assertion raised. The stall is located after the control-plane half: the preceding step (the job canceled on a PAUSED queue reaching CANCELED) is bounded by a 30s poll that ENDS IN AN ASSERTION on failure, so a divergence there would have surfaced as "job never reached CANCELED" well inside the budget instead of as a timeout; the only unbounded wait left is _poll_for_job_event, which long-polls sqs.receive_message for the ERROR job's event. So the emulator accepted CreateQueue/CreateJob/CancelJob and the job's status machine moved, but no 'MediaConvert Job State Change' message for the terminated job became visible on the rule's queue, and the absence assertion for the canceled job (the point of the check) is never reached at all.

Why: a client that uses the documented MediaConvert workflow -- submit a job, then react to its state changes on an EventBridge rule and never call MediaConvert again -- never observes the job finishing. Event-driven pipelines (an SQS consumer, a Lambda, a Step Functions trigger wired to a 'MediaConvert Job State Change' rule) hang forever against the emulator while working on AWS, and any test asserting either the delivered ERROR event or the SILENCE for a job canceled before it began can never run to the silence half.

Fix: the seam between MediaConvert's job-state-change publication and EventBridge's delivery of a matched event to a queue target. The plumbing is all present -- services/service-com-amazonaws-mediaconvert-mediaconvert/src/state/job_events.rs publishes source 'aws.mediaconvert' / detail-type 'MediaConvert Job State Change' onto the 'default' bus, src/state/job_clock.rs pumps the clock with no request waiting, src/state/owed_job_deliveries.rs hands the owed publication to whichever service serves the consumer's SQS read, and the eventbridge crate's PutEvents does fan out to queue targets -- so the defect is in how those meet on this path rather than in a missing feature. The candidate seams, in the order a fixer should rule them out: (a) whether the transition of a job that terminates without a reader is in fact recorded and drained (record_job_state_change / publish_pending) when the ONLY subsequent client calls are sqs:ReceiveMessage; (b) whether EventBridge's target-policy decision admits the delivery under an SQS queue policy whose grant is conditioned on ArnEquals aws:SourceArn = the rule's ARN (a condition mis-evaluation denies the send SILENTLY, which is exactly this symptom); (c) whether the in-process service publication onto the default bus is matched against rules created with no EventBusName. Measurement note for the fixer: the check's own success path also spends a further 120s draining the queue after the ERROR event arrives (_drain_job_statuses(..., 120.0)), so do not judge the fix by this check's wall clock alone -- reproduce the path by hand and confirm the event lands on the queue within seconds of the job terminating.

Traces: mediaconvert.job-canceled-event-delivered-via-eventbridge.

## Evidence
Suite: simparity-behavioral-aws-v1, mediaconvert 35/39 (90%).

[mismatch] mediaconvert.job-canceled-event-delivered-via-eventbridge
  Error: Check timed out after 60.0s (no assertion raised).

Expected (from the check and its recording):
  - sqs.create_queue + events.put_rule(EventPattern={"source":["aws.mediaconvert"],"detail-type":["MediaConvert Job State Change"]}) + events.put_targets(Targets=[{Id:'sqs-target',Arn:<queueArn>}]) with FailedEntryCount 0, and the queue policy allowing sqs:SendMessage to events.amazonaws.com under ArnEquals aws:SourceArn <ruleArn>.
  - mc.create_job(Queue=<ACTIVE queue>) -> the job terminates -> an SQS message whose body has source 'aws.mediaconvert', detail.jobId == that job's Id and detail.status == 'ERROR'.
  - mc.create_job(Queue=<PAUSED queue>) + mc.cancel_job -> get_job Status 'CANCELED' and NO event for that job id on the queue during a further drain window.

Actual: the control-plane half completed (the 30s CANCELED poll ends in an AssertionError on failure and no AssertionError was raised), then the check stalled in _poll_for_job_event -- sqs.receive_message(WaitTimeSeconds=10) returning nothing matching -- until the 60s replay budget expired. No 'MediaConvert Job State Change' message was observed on the rule's target queue, and the canceled-job silence assertion was never reached.

Model/source citations used: Smithy CreateJobRequest$StatusUpdateInterval ("how often MediaConvert sends STATUS_UPDATE events to Amazon CloudWatch Events ... from the time the service begins processing your job to the time it completes the transcode or encounters an error"); emulator source services/service-com-amazonaws-mediaconvert-mediaconvert/src/state/job_events.rs (EVENT_SOURCE 'aws.mediaconvert', JOB_STATE_CHANGE_DETAIL_TYPE 'MediaConvert Job State Change', DEFAULT_EVENT_BUS 'default', publish_pending/publish_job_state_changes), src/state/job_clock.rs (drive_job_clock), src/state/owed_job_deliveries.rs (record_owed_job_events), src/ops/cancel_job.rs lines 199-206, and services/service-com-amazonaws-eventbridge-awsevents/src/ops/put_events.rs (queue-target delivery gated on the target's own resource policy).

Not part of this finding (named for completeness, NOT filed): mediaconvert.create-job-nonexistent-queue-rejected and mediaconvert.create-job-transcodes-source-clip-to-complete-output both failed in the runner's own local ffmpeg (subprocess.CalledProcessError, exit status 8, generating a test clip before any AWS call).

## Steps to Reproduce
Boot the emulator and point botocore clients for mediaconvert, events, sqs and iam at it (region us-west-2).

1. q = sqs.create_queue(QueueName='mc-evt'); arn = sqs.get_queue_attributes(QueueUrl=q, AttributeNames=['QueueArn'])['Attributes']['QueueArn'].
2. rule_arn = events.put_rule(Name='mc-rule', EventPattern='{"source":["aws.mediaconvert"],"detail-type":["MediaConvert Job State Change"]}')['RuleArn']; events.put_targets(Rule='mc-rule', Targets=[{'Id':'sqs-target','Arn':arn}]) and assert FailedEntryCount == 0.
3. sqs.set_queue_attributes(QueueUrl=q, Attributes={'Policy': json.dumps({'Version':'2012-10-17','Statement':[{'Effect':'Allow','Principal':{'Service':'events.amazonaws.com'},'Action':'sqs:SendMessage','Resource':arn,'Condition':{'ArnEquals':{'aws:SourceArn':rule_arn}}}]})}).
4. role = iam.create_role(RoleName='mc-role', AssumeRolePolicyDocument=<trusts mediaconvert.amazonaws.com>)['Role']['Arn']; mc.create_queue(Name='mc-active').
5. job = mc.create_job(Role=role, Queue='mc-active', Settings={'Inputs':[{'FileInput':'s3://no-such-bucket/in.mp4'}],'OutputGroups':[{'Name':'File Group','OutputGroupSettings':{'Type':'FILE_GROUP_SETTINGS','FileGroupSettings':{'Destination':'s3://no-such-bucket/out/'}},'Outputs':[{'ContainerSettings':{'Container':'MP4'},'VideoDescription':{'CodecSettings':{'Codec':'H_264','H264Settings':{'RateControlMode':'QVBR','QvbrSettings':{'QvbrQualityLevel':7},'MaxBitrate':5000000,'SceneChangeDetect':'ENABLED'}}}}]}]})['Job'].
6. WITHOUT calling MediaConvert again, poll sqs.receive_message(QueueUrl=q, MaxNumberOfMessages=10, WaitTimeSeconds=10) for ~30s. Expect a message whose JSON body has source 'aws.mediaconvert', detail-type 'MediaConvert Job State Change', detail.jobId == job['Id'] and detail.status == the terminal status the job reached; observe no message at all.
7. Control for the silence half: mc.create_queue(Name='mc-paused', Status='PAUSED'); j2 = mc.create_job(Role=role, Queue='mc-paused', Settings=<same>)['Job']; mc.cancel_job(Id=j2['Id']); poll get_job until Status 'CANCELED', then drain the queue -- no event for j2['Id'] may ever appear (this half can only be checked once step 6 delivers).
