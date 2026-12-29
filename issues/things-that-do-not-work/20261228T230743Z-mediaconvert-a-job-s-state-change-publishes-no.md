Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: mediaconvert.job-canceled-event-delivered-via-eventbridge
Issue-Shape-Id: com.amazonaws.mediaconvert#MediaConvert
Issue-Key: mediaconvert.job-canceled-event-delivered-via-eventbridge|_drain_job_statuses#38|Timeout|resp = sqs.receive_message(QueueUrl=queue_url, MaxNumberOfMessages=10, WaitTimeSeconds=10)
Issue-Finder-Service: com.amazonaws.mediaconvert#MediaConvert
Issue-Trace-Services: com.amazonaws.mediaconvert#MediaConvert
Issue-Commit: 613fad62cc3f76c4c75b9296efdd193b9cbac929

# mediaconvert: a job's state change publishes no 'MediaConvert Job State Change' event to EventBridge, so the canceled-vs-failed event differential reaches no verdict

> _Note: this issue was identified against the code base at commit `613fad62cc3f76c4c75b9296efdd193b9cbac929`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateJob

## Description
One net-new root cause in the MediaConvert emulator's eventing path.

=== Cause 1 of 1: no MediaConvert Job State Change event is ever published to the default EventBridge bus for a job's state transitions ===

AWS: recorded behavior only — the Smithy model for com.amazonaws.mediaconvert#MediaConvert describes only the control-plane API surface (CreateJob POST /2017-08-29/jobs -> 201, CancelJob, GetJob, CreateQueue) and does not model EventBridge emission at all, so this contract comes from the recording plus the service documentation the check cites (https://docs.aws.amazon.com/mediaconvert/latest/ug/how-mediaconvert-jobs-progress.html): once a job BEGINS PROCESSING, MediaConvert publishes a notification onto the account's default EventBridge bus with source "aws.mediaconvert" and detail-type "MediaConvert Job State Change", whose detail carries at least `jobId` (the Id CreateJob returned) and `status` (the JobStatus the job moved to — e.g. ERROR for a job that starts and then fails). A rule whose EventPattern matches {"source":["aws.mediaconvert"],"detail-type":["MediaConvert Job State Change"]} therefore delivers that event to its SQS target. The recording also establishes the paired absence: a job canceled before it ever began processing reaches Status CANCELED but emits NO Job State Change event at all, so nothing for that jobId ever arrives on the same rule. Field values in any one recording (the generated job Id, the queue name, timestamps, the message's request id) are per-run values that fill this shape, not part of it.

Emulator: nothing is ever delivered. The check wires an SQS queue, a put_rule with exactly that pattern, a put_targets that reports FailedEntryCount 0, and an SQS resource policy granting events.amazonaws.com sqs:SendMessage for that rule ARN — all of which the emulator accepts — then submits a job on an ACTIVE queue and polls the target queue for its event. No message with source "aws.mediaconvert" ever lands, so the poll never returns and the check is cut off by the harness: `Error: Check timed out after 60.0s`. The stall is located in the event poll, not earlier: every preceding assertion (PutTargets FailedEntryCount == 0, and the PAUSED-queue job reaching Status CANCELED within its own bounded 30 s poll) has its own deadline and would have failed as an AssertionError inside the 60 s budget rather than hanging. Because the positive half never arrives, the negative half (that the canceled job emitted nothing) is ungradeable too: an emulator that emits no events at all passes an absence check vacuously, so neither direction of the differential is actually being honored.

Why: a client that watches job progress the documented way — an EventBridge rule on aws.mediaconvert fanning out to SQS/Lambda/Step Functions instead of polling GetJob — receives nothing from the emulator and its pipeline simply never advances, with no error to diagnose: the rule matched, the target was accepted, and the queue stays empty. Worse, any test asserting the negative contract (no event for a job canceled before processing) passes against the emulator for the wrong reason, so a regression that starts emitting spurious cancel events would not be caught here either.

Fix: the MediaConvert job state machine and its integration with the EventBridge default bus — when a job leaves SUBMITTED and subsequently settles (PROGRESSING/COMPLETE/ERROR), publish a default-bus event with source "aws.mediaconvert", detail-type "MediaConvert Job State Change" and a detail carrying jobId and status (plus the job's queue/ARN), and deliberately publish nothing for a job that is canceled before it begins processing. This sits in the job-settlement path of the MediaConvert state module and whatever cross-service hook the emulator uses to put events on the default bus; note that the already-open issue 20261024T051247Z-mediaconvert-getjob-wrong-behavior.md (every job flips to ERROR ~750 ms after CreateJob) governs WHICH status the job reaches, and 20261022T040904Z-mediaconvert-queue-job-control-plane-4-fidelity-divergences.md covers unrelated queue/job control-plane wording — neither asks for any event to be published, so neither covers this cause.

Traces: mediaconvert.job-canceled-event-delivered-via-eventbridge.

## Evidence
Suite: simparity-behavioral-aws-v1, mediaconvert 35/39 (90%).

mediaconvert.job-canceled-event-delivered-via-eventbridge [mismatch]
  Expected: after CreateJob on an ACTIVE queue, an EventBridge rule with EventPattern {"source":["aws.mediaconvert"],"detail-type":["MediaConvert Job State Change"]} delivers to its SQS target a message whose envelope has source == "aws.mediaconvert" and whose detail has detail.jobId == the Id CreateJob returned and detail.status == "ERROR"; and, for a separate job canceled while its queue was PAUSED, NO event for that jobId is ever delivered on the same rule.
  Actual: Error: Check timed out after 60.0s. The target SQS queue receives no message at all; the run hangs in _poll_for_job_event(sqs, queue_url, failing['Id'], timeout_s=900.0) until the harness cap, so detail.status / detail.jobId / source are never produced and the canceled-job absence assertion is never reached.
  Accepted-but-inert setup observed in the same run: events.put_rule with that pattern succeeds, events.put_targets(Rule=..., Targets=[{'Id':'sqs-target','Arn':<queue arn>}]) returns FailedEntryCount 0, and sqs.set_queue_attributes with a Policy allowing events.amazonaws.com sqs:SendMessage under ArnEquals aws:SourceArn == <rule arn> succeeds. The job's own control-plane state machine is reached (the bounded 30 s CANCELED poll completes inside the 60 s budget), so the stall is the missing event, not the preceding control-plane calls.

Model citations used: Smithy com.amazonaws.mediaconvert#MediaConvert — CreateJob (POST /2017-08-29/jobs, 201, Role/Settings @required), CancelJob, GetJob, JobStatus enum SUBMITTED | PROGRESSING | COMPLETE | CANCELED | ERROR. The model does not describe EventBridge emission, hence "recorded behavior only" for the event envelope/detail contract.

## Steps to Reproduce
Boot the emulator and point botocore mediaconvert, events, sqs, iam and s3 clients at it (region us-west-2).

1. sqs.create_queue(QueueName=Q); read its QueueArn via get_queue_attributes(AttributeNames=['QueueArn']).
2. events.put_rule(Name=R, EventPattern=json.dumps({"source":["aws.mediaconvert"],"detail-type":["MediaConvert Job State Change"]})); events.put_targets(Rule=R, Targets=[{'Id':'sqs-target','Arn':<queue arn>}]) — assert FailedEntryCount == 0.
3. sqs.set_queue_attributes(QueueUrl=..., Attributes={'Policy': <policy allowing events.amazonaws.com sqs:SendMessage on the queue ARN with Condition ArnEquals aws:SourceArn == <rule arn>>}).
4. iam.create_role with a trust policy allowing sts:AssumeRole to Principal.Service 'mediaconvert.amazonaws.com'.
5. mediaconvert.create_queue(Name=QP, Status='PAUSED'); create_job(Role=<role arn>, Queue=QP, Settings={'Inputs':[{'FileInput':'s3://b/in.mp4'}],'OutputGroups':[{'Name':'File Group','OutputGroupSettings':{'Type':'FILE_GROUP_SETTINGS','FileGroupSettings':{'Destination':'s3://b/out/'}},'Outputs':[{'ContainerSettings':{'Container':'MP4'},'VideoDescription':{'CodecSettings':{'Codec':'H_264','H264Settings':{'RateControlMode':'QVBR','QvbrSettings':{'QvbrQualityLevel':7},'MaxBitrate':5000000,'SceneChangeDetect':'ENABLED'}}}}]}]}); cancel_job(Id=<id>) and poll get_job until Status == 'CANCELED'.
6. mediaconvert.create_queue(Name=QA) (ACTIVE); create_job with the same Settings on QA.
7. Poll sqs.receive_message(QueueUrl=...) for a message whose body parses to an event with source 'aws.mediaconvert' and detail.jobId == the Id from step 6. Expect it to arrive and carry detail.status == 'ERROR'; observe that no message ever arrives and the poll runs until the harness kills the check at 60 s.
8. After the step-7 event arrives, keep draining the queue for a further window and assert no message carries detail.jobId == the step-5 (canceled) job's Id — the absence half of the contract, currently ungradeable because nothing is delivered at all.
