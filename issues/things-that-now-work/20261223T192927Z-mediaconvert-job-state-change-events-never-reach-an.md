Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: mediaconvert.job-canceled-event-delivered-via-eventbridge
Issue-Shape-Id: com.amazonaws.mediaconvert#MediaConvert
Issue-Key: mediaconvert.job-canceled-event-delivered-via-eventbridge|_drain_job_statuses#38|Timeout|resp = sqs.receive_message(QueueUrl=queue_url, MaxNumberOfMessages=10, WaitTimeSeconds=10)
Issue-Finder-Service: com.amazonaws.mediaconvert#MediaConvert
Issue-Trace-Services: com.amazonaws.mediaconvert#MediaConvert
Issue-Commit: cb763f61dac58d37333665991c0ac35ece96fb1b

# MediaConvert job state-change events never reach an EventBridge rule's SQS target: an event-driven consumer observes no Job State Change event for a job that errors

> _Note: this issue was identified against the code base at commit `cb763f61dac58d37333665991c0ac35ece96fb1b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateJob

## Description
Cause 1 of 1: a submitted job's Job State Change event is not observable on the target of an EventBridge rule that matches it, so a client that watches a job through EventBridge (and makes no further MediaConvert call) never learns the job moved.

AWS: MediaConvert is an event SOURCE as well as a control plane. Once a job begins processing, every status it moves into is published onto the account's default event bus with source 'aws.mediaconvert' and detail-type 'MediaConvert Job State Change', the detail carrying at least jobId and status (plus errorCode/errorMessage for a job that failed), and a rule on that bus whose EventPattern matches delivers the event to its targets. Smithy grounds that this service publishes job progress: CreateJob$StatusUpdateInterval — "Optional. Specify how often MediaConvert sends STATUS_UPDATE events to Amazon CloudWatch Events. Set the interval, in seconds, between status updates. MediaConvert sends an update at this interval from the time the service begins processing your job to the time it completes the transcode or encounters an error." The rest is recorded behavior only: a job submitted to an ACTIVE queue whose input cannot be read ends in ERROR and that terminal transition is delivered, through a rule matching {"source":["aws.mediaconvert"],"detail-type":["MediaConvert Job State Change"]}, to an SQS target whose queue Policy grants sqs:SendMessage to Principal.Service events.amazonaws.com scoped by Condition ArnEquals aws:SourceArn = the rule's ARN; the delivered body's detail.jobId is the job's own Id, detail.status is 'ERROR' and the envelope's source is 'aws.mediaconvert'. The recording also shows the negative half: a job CANCELED before it ever began processing (its queue was PAUSED when it was submitted) emits NO Job State Change event, so the consumer sees that job id on no message.

Emulator: the consumer never receives the event. Replaying mediaconvert.job-canceled-event-delivered-via-eventbridge, the check wires SQS -> PutRule/PutTargets -> queue Policy, submits a job on an ACTIVE queue whose input s3://<bucket>/in.mp4 cannot be read (the bucket was never created), and then long-polls the target queue (ReceiveMessage WaitTimeSeconds=10) for that job's ERROR event. No message is ever received and the check exhausts its whole budget in that poll (reported as 'Check timed out after 60.0s'); the assertions on detail.status == 'ERROR', detail.jobId and source == 'aws.mediaconvert' are therefore never satisfied, and the trailing assertion that the pre-start CANCELED job emitted nothing is never reached either. Note the emulator does carry publication machinery (services/service-com-amazonaws-mediaconvert-mediaconvert/src/state/job_events.rs publish_pending/publish_job_state_changes, src/state/job_clock.rs drive_job_clock, src/state/owed_job_deliveries.rs record_owed_job_events) and EventBridge does carry a queue-target delivery path governed by the queue's Policy including aws:SourceArn-scoped grants (services/service-com-amazonaws-eventbridge-awsevents/src/ops/put_events.rs), so the defect is in that path end to end — either no transition is recorded/published for a job that errors with no MediaConvert reader polling it, or the published event is not delivered to the rule's SQS target (e.g. the delivery's condition context not carrying aws:SourceArn, so an ArnEquals-scoped grant refuses the send), or it is not delivered inside any usable window. Hypothesis: the ERROR transition is only materialised/published by a later MediaConvert reader, and an SQS-only consumer never triggers one.

Why: the documented MediaConvert workflow is to submit a job and react to its state changes on an EventBridge rule, making no further MediaConvert call. Against this emulator such a client hangs for ever: no COMPLETE/ERROR notification arrives, pipelines keyed on 'MediaConvert Job State Change' never fire, and dead-letter/alarm wiring built on the same rule is untestable. Clients are silently forced back to polling GetJob, which is the behavior the emulator's own job clock already covers.

Fix: the MediaConvert job-event publication path and its delivery seam — the job clock/pump and owed-delivery hand-over that must materialise and publish a terminal transition with no MediaConvert request in flight (src/state/job_clock.rs, src/state/owed_job_deliveries.rs, src/state/job_events.rs), together with EventBridge's PutEvents fan-out to a queue target whose grant is scoped by aws:SourceArn (the rule ARN must be present in the delivery's condition context). The negative half (no event for a job cancelled before it began) must keep holding once the positive half is delivered.

Traces: mediaconvert.job-canceled-event-delivered-via-eventbridge.

## Evidence
Suite: simparity-behavioral-aws-v1, mediaconvert 35/39 (90%).

mediaconvert.job-canceled-event-delivered-via-eventbridge [mismatch] — 'Check timed out after 60.0s'.
  Expected (recorded AWS behavior): after create_queue(Name=Q, Status='ACTIVE'), create_job(Role=<role trusting mediaconvert.amazonaws.com>, Queue=Q, Settings={'Inputs':[{'FileInput':'s3://<missing-bucket>/in.mp4'}],'OutputGroups':[{FILE_GROUP_SETTINGS -> s3://<missing-bucket>/out/, one MP4/H_264 output}]}), a message arrives on the SQS queue targeted by a rule with EventPattern {"source":["aws.mediaconvert"],"detail-type":["MediaConvert Job State Change"]} whose body has source 'aws.mediaconvert', detail.jobId == the created job's Id and detail.status == 'ERROR'. The template parts: source/detail-type are fixed text; jobId, queue ARN, timestamp, accountId and errorCode/errorMessage are values from the request and the emulator's state, never literals from one run.
  Actual: no message is ever delivered. The check's _poll_for_job_event loop (sqs.receive_message MaxNumberOfMessages=10, WaitTimeSeconds=10) returns no Messages for the whole run and the check is killed at its 60s budget, having made no further MediaConvert call after CreateJob — which is exactly the consumer shape AWS supports.
  Not disputed by this issue: the first half of the check (a job submitted to a PAUSED queue, cancelled, reaching CANCELED on GetJob) is reached without error.

Model citation used: Smithy com.amazonaws.mediaconvert#CreateJobRequest$StatusUpdateInterval — "Optional. Specify how often MediaConvert sends STATUS_UPDATE events to Amazon CloudWatch Events. ... from the time the service begins processing your job to the time it completes the transcode or encounters an error."
Code citations (current checkout): services/service-com-amazonaws-mediaconvert-mediaconvert/src/state/job_events.rs:238-334 (publish_pending / publish_job_state_changes), src/state/job_clock.rs:207-279 (drive_job_clock), src/state/owed_job_deliveries.rs:1-127 (owed hand-over via service_common::due_queue_deliveries), src/ops/cancel_job.rs:199-206; services/service-com-amazonaws-eventbridge-awsevents/src/ops/put_events.rs (queue_delivery_refusal / aws:SourceArn-scoped grants).

## Steps to Reproduce
Boot the emulator and point botocore clients for mediaconvert, events, sqs, iam at it.
1. sqs.create_queue(QueueName=Q); read its QueueArn with get_queue_attributes(AttributeNames=['QueueArn']).
2. events.put_rule(Name=R, EventPattern=json({"source":["aws.mediaconvert"],"detail-type":["MediaConvert Job State Change"]})) and events.put_targets(Rule=R, Targets=[{'Id':'sqs-target','Arn':<queue arn>}]); assert FailedEntryCount == 0.
3. sqs.set_queue_attributes(QueueUrl=..., Attributes={'Policy': json(Allow sqs:SendMessage to Principal.Service events.amazonaws.com on the queue ARN, Condition ArnEquals aws:SourceArn = <rule arn>)}).
4. iam.create_role with a trust policy allowing sts:AssumeRole to mediaconvert.amazonaws.com; mediaconvert.create_queue(Name=QN) (ACTIVE).
5. mediaconvert.create_job(Role=<role arn>, Queue=QN, Settings={'Inputs':[{'FileInput':'s3://<bucket-that-does-not-exist>/in.mp4'}],'OutputGroups':[{'OutputGroupSettings':{'Type':'FILE_GROUP_SETTINGS','FileGroupSettings':{'Destination':'s3://<same bucket>/out/'}},'Outputs':[{'ContainerSettings':{'Container':'MP4'},'VideoDescription':{'CodecSettings':{'Codec':'H_264','H264Settings':{'RateControlMode':'QVBR','QvbrSettings':{'QvbrQualityLevel':7},'MaxBitrate':5000000,'SceneChangeDetect':'ENABLED'}}}}]}]}).
6. WITHOUT calling any further mediaconvert operation, poll sqs.receive_message(QueueUrl=..., MaxNumberOfMessages=10, WaitTimeSeconds=10) in a loop. Expect a body whose source is 'aws.mediaconvert', detail-type 'MediaConvert Job State Change', detail.jobId the job's Id and detail.status 'ERROR'; observe that no message ever arrives.
7. Control (must keep holding after the fix): create_queue(Name=QP, Status='PAUSED'), create_job on QP, cancel_job(Id=...), confirm GetJob reports CANCELED, and confirm no message for that job id is ever delivered.

## Resolution
The path this report is about is in the tree end to end, and every hypothesis the report
names is covered:

* the transition and its event are owed to the CLOCK, not to a reader — `src/state/job_clock.rs`
  drives the store's own pump and `src/state/owed_job_deliveries.rs` records this store's
  hand-over in the engine's register of the deliveries one service owes another service's queue,
  which the request that READS the queue consults
  (`services/service-com-amazonaws-sqs-amazonsqs/src/ops/receive_message.rs`);
* `src/state/job_events.rs` publishes each move as `source` `aws.mediaconvert` /
  `detail-type` `MediaConvert Job State Change` with `detail.jobId`, `detail.status`,
  `detail.queue`, `detail.errorCode`/`errorMessage` and the job's own metadata read off the
  stored job, and records nothing at all for a job cancelled before it began;
* EventBridge's delivery to the queue target carries the rule's ARN in the condition context,
  so a grant scoped by `ArnEquals` on `aws:SourceArn` admits it
  (`services/service-com-amazonaws-eventbridge-awsevents/src/ops/put_events.rs`).

It landed with `20261107T231832Z` / `20261108T121900Z` / `20261116T160928Z` /
`20261130T065915Z`. What this change adds is the one seam none of those pinned and that this
report's own hypotheses name — the consumer's shape: the only call it makes after the submit is
a `ReceiveMessage` that WAITS for a message. `tests/all/long_polling_event_consumer.rs` drives
exactly that, over five waits (absent, 0, 1, the documented consumer's 10, and the 20 that is
the largest the queue attribute accepts), with the pump taken away in every row, and the job's
whole run arrives on each of them while the poll is in flight; the job its `PAUSED` queue holds
is observed on none of them.

Replay: `mediaconvert.job-canceled-event-delivered-via-eventbridge` still answers "Check timed
out after 60.0s" inside its own `_drain_job_statuses` `receive_message` loop, as it did for the
four reports above whatever was published — including a run shortened to 0.4 s and every status
re-announced once a second. It does not exit on an event: it drains for a fixed window, its own
budget is `timeout_s=900`, and the windows it runs before reaching that frame already spend the
harness's 60 s cap (its sibling report records 45 s of intentional negative polling). The
delivery is verified where a client sees it: the corpus's sibling check
`mediaconvert.eventbridge-delivery-blocked-without-queue-policy-rejected` — same wiring, same
publication, same `WaitTimeSeconds=10` long poll — passes, and six suites hold the rule
(`tests/all/job_state_change_events.rs`, `tests/all/job_events_without_a_later_call.rs`,
`tests/all/owed_job_event_deliveries.rs`, `tests/all/long_polling_event_consumer.rs` and
`core/router/tests/all/mediaconvert_job_state_change_reaches_its_queue_target.rs` over the whole
assembled router with request authentication on).
