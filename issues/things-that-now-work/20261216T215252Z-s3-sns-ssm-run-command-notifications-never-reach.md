Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3__sns__ssm.window-run-command-task-writes-output-to-bucket-and-summary-to-topic s3__sns__ssm.send-command-output-reaches-bucket-and-success-reaches-topic s3__sns__ssm.send-command-notification-filtered-to-failed-withholds-success-negative
Issue-Key: s3__sns__ssm.window-run-command-task-writes-output-to-bucket-and-summary-to-topic|run#60|AssertionError|raise AssertionError("no summary for the task's command reached the topic's queue")
Issue-Key: s3__sns__ssm.send-command-output-reaches-bucket-and-success-reaches-topic|run#48|Timeout|for msg in sqs.receive_message(QueueUrl=queue, MaxNumberOfMessages=10,
Issue-Key: s3__sns__ssm.send-command-notification-filtered-to-failed-withholds-success-negative|_drain#40|Timeout|return out
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.s3#AmazonS3 com.amazonaws.sns#AmazonSimpleNotificationService com.amazonaws.ssm#AmazonSSM
Issue-Commit: abafe1f8861317210adcb1f8c3ed1f1a5f690f85

# s3__sns__ssm: Run Command notifications never reach the SNS topic (direct sends and maintenance-window tasks)

> _Note: this issue was identified against the code base at commit `abafe1f8861317210adcb1f8c3ed1f1a5f690f85`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SendCommand

## Description
Cause 1 of 1: no Run Command notification is published to the configured SNS topic.
AWS: recorded behavior only. A SendCommand carrying a NotificationConfig (topic ARN, NotificationEvents, NotificationType) and a service role publishes the command's notifications to that topic — a Success event reaches a queue subscribed to it while the invocation's output lands in the configured S3 bucket; a config filtered to Failed publishes nothing for a successful command; and a maintenance-window RUN_COMMAND task likewise publishes its summary to the task's topic.
Emulator: no message for the command ever arrives on the topic's subscribed queue — the maintenance-window variant fails explicitly with "no summary for the task's command reached the topic's queue", and the two direct-send variants make no progress and are cut off at their 60 s budget while waiting for the same delivery.
Why: everything built on Run Command notifications — completion fan-out, failure alerting, event-driven follow-up — silently never fires; a caller cannot tell a withheld notification (the negative case) from a notification that is simply never sent, so the filtered-events behavior is unobservable too.
Fix: the Run Command notification delivery path (publish the configured NotificationEvents to NotificationArn for both direct SendCommand and maintenance-window RUN_COMMAND tasks).
Traces: s3__sns__ssm.window-run-command-task-writes-output-to-bucket-and-summary-to-topic, s3__sns__ssm.send-command-output-reaches-bucket-and-success-reaches-topic, s3__sns__ssm.send-command-notification-filtered-to-failed-withholds-success-negative.

## Evidence
AssertionError: no summary for the task's command reached the topic's queue (maintenance-window RUN_COMMAND task with NotificationConfig). The two direct-send checks report only "Error: Check timed out after 60.0s" while waiting for the same topic delivery.

## Steps to Reproduce
Create an SNS topic with an SQS subscription and a service role trusting ssm.amazonaws.com; SendCommand to an online managed node with OutputS3BucketName set and NotificationConfig={'NotificationArn': <topic>, 'NotificationEvents': ['Success','Failed'], 'NotificationType': 'Invocation'} and poll the queue; repeat with NotificationEvents ['Failed'] only, and with a maintenance-window RUN_COMMAND task carrying the same notification config. Re-run the three checks in trace_ids.
