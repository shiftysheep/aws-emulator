Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kinesisvideo__sns.notification-configuration-on-zero-retention-stream-rejected
Issue-Key: kinesisvideo__sns.notification-configuration-on-zero-retention-stream-rejected|_drain#22|Timeout|for message in sqs.receive_message(QueueUrl=queue_url, MaxNumberOfMessages=10,
Issue-Finder-Service: com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Trace-Services: com.amazonaws.kinesisvideo#KinesisVideo_20170930 com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Commit: 938a2846b8285290b255d7361558474bef6af9f1

# kinesisvideo: a stream with a notification configuration publishes no fragment notification to its SNS topic (1 cause)

> _Note: this issue was identified against the code base at commit `938a2846b8285290b255d7361558474bef6af9f1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateNotificationConfiguration

## Description
Cause 1 of 1: a Kinesis Video stream whose NotificationConfiguration names an SNS topic never publishes a fragment notification, so the configured destination receives nothing.

AWS: once a retaining stream has an ENABLED NotificationConfiguration with DestinationConfig.Uri set to an SNS topic ARN, each persisted fragment produces a notification published to that topic; its Message carries the StreamArn of the stream and the FragmentNumber of a fragment PutMedia persisted (recorded behavior only; reference cited in the check: the Kinesis Video Streams notifications guide).
Emulator: after the retention raise and the accepted UpdateNotificationConfiguration, the check PUTs a single-fragment session per attempt and drains the subscribed queue for 20 s per attempt; nothing ever arrives and the check is cut at its 60 s ceiling, so the notification cannot be graded at all. (The earlier phases of the same check — the NoDataRetentionException refusal on a zero-retention stream, DescribeNotificationConfiguration and the retention raise — are not what the check is cut on; its only unbounded waits are the per-attempt drains for a notification.)
Why: the notification is the only signal a consumer has that a fragment was persisted; against the emulator a correctly configured stream+topic+queue chain reports nothing and a consumer waits forever.
Fix: the Kinesis Video fragment-ingest path that must publish to the stream's NotificationConfiguration destination (the notification publisher behind PutMedia persistence).
Traces: kinesisvideo__sns.notification-configuration-on-zero-retention-stream-rejected (check timed out after 60.0s).

## Evidence
Verdict mismatch, detail: "Check timed out after 60.0s". The check's remaining work after the accepted UpdateNotificationConfiguration is a loop of up to 8 PutMedia sessions, each followed by a 20 s drain of the topic's SQS subscriber, ending in the assertion "no notification reached the topic's subscriber after retention was raised"; the budget is consumed inside those drains with nothing received.

## Steps to Reproduce
1. Create an SNS topic with an SQS subscriber (queue policy admitting sns.amazonaws.com for that topic).
2. kinesisvideo.create_stream(StreamName=..., DataRetentionInHours=0, MediaType='video/h264'); confirm UpdateNotificationConfiguration is refused NoDataRetentionException.
3. update_data_retention(INCREASE_DATA_RETENTION, DataRetentionChangeInHours=1), wait for ACTIVE, then update_notification_configuration(NotificationConfiguration={'Status':'ENABLED','DestinationConfig':{'Uri':<topic arn>}}).
4. get_data_endpoint(APIName='PUT_MEDIA') and PutMedia one single-fragment session; poll the queue — AWS delivers a notification naming the StreamArn and a persisted FragmentNumber, the emulator delivers nothing.
