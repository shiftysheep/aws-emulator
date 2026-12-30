Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: docdb__sns.event-subscription-delivers-the-cluster-creation-event-to-its-topic
Issue-Key: docdb__sns.event-subscription-delivers-the-cluster-creation-event-to-its-topic|run#21|AssertionError|assert created.get("Event Message") == _CREATED, f"the cluster's first event is not its creation: {created!r}"
Issue-Finder-Service: com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Trace-Services: com.amazonaws.docdb#AmazonRDSv19 com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Commit: 938a2846b8285290b255d7361558474bef6af9f1

# docdb: the db-cluster creation event published to an SNS event subscription reports "DB cluster created" instead of AWS's RDS-EVENT-0170 text (1 cause)

> _Note: this issue was identified against the code base at commit `938a2846b8285290b255d7361558474bef6af9f1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDBCluster

## Description
Cause 1 of 1: the Event Message of the db-cluster creation notification is emulator-authored.

AWS: the event an active db-cluster event subscription publishes for a newly created cluster is RDS-EVENT-0170, whose message text is the fixed sentence `DB cluster created as a new cluster` (recorded behavior only; the event id the notification carries already points at the USER_Events reference for RDS-EVENT-0170). The notification's other fields — Event Source 'db-cluster', Source ID and Source ARN naming the cluster, Event Time, Event ID — are the variable parts taken from the cluster; the message text itself is fixed.
Emulator: the notification carries `Event Message: 'DB cluster created'` — a shortened, emulator-authored sentence — while every other field matches.
Why: the message is a requirement. Event-driven automation routinely matches on the event message (or on the event id plus its text) to distinguish a cluster creation from the other db-cluster events; a re-worded sentence makes such a matcher silently miss, and the notification cannot be reproduced against AWS.
Fix: the DocDB event-notification catalog/publisher that renders the db-cluster creation event — emit RDS-EVENT-0170's own text.
Traces: docdb__sns.event-subscription-delivers-the-cluster-creation-event-to-its-topic.

## Evidence
Delivered notification: {'Event Source': 'db-cluster', 'Event Time': ..., 'Source ID': '<cluster-id>', 'Source ARN': 'arn:aws:rds:<region>:<account>:cluster:<cluster-id>', 'Event ID': 'http://docs.aws.amazon.com/AmazonRDS/latest/UserGuide/USER_Events.html#RDS-EVENT-0170', 'Event Message': 'DB cluster created'}; expected Event Message 'DB cluster created as a new cluster'. The ids/timestamps are per-run values; the message sentence is the requirement.

## Steps to Reproduce
1. Create an SNS topic with an SQS subscriber.
2. docdb.create_event_subscription(SubscriptionName=..., SnsTopicArn=<topic>, SourceType='db-cluster', Enabled=True) and wait until it is active.
3. docdb.create_db_cluster(DBClusterIdentifier=<id>, Engine='docdb', ...) and wait for it to become available.
4. Read the notification naming <id> from the queue: Event Message must be 'DB cluster created as a new cluster'.
