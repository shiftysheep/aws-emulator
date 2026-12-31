Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: docdb__sns.event-subscription-delivers-the-cluster-creation-event-to-its-topic
Issue-Key: docdb__sns.event-subscription-delivers-the-cluster-creation-event-to-its-topic|run#25|AssertionError|assert created.get("Tags") == {"sim2real": CHECK}, f"the event does not carry the cluster's tags: {created!r}"
Issue-Finder-Service: com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Trace-Services: com.amazonaws.docdb#AmazonRDSv19 com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Commit: 6ad3be46a44a0c6bd2694636639ff6bdb541d676

# DocDB/RDS event-subscription notifications omit the Tags member, so a subscriber never sees the source resource's tags

> _Note: this issue was identified against the code base at commit `6ad3be46a44a0c6bd2694636639ff6bdb541d676`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEventSubscription

## Description
Cause 1 of 1: the JSON document an event-notification subscriber receives on its SNS topic is rendered with only six members and never carries `Tags`, the source resource's tag set.

Failing check id for this cause: docdb__sns.event-subscription-delivers-the-cluster-creation-event-to-its-topic.

AWS: the model declares no shape for an event notification (it is not an API response) — recorded behavior only. The recording shows the notification published for a db-cluster creation event carrying, besides `Event Source`, `Event Time`, `Source ID`, `Source ARN`, `Event ID` and `Event Message`, a `Tags` member: a JSON object of the tag key -> tag value pairs the event's source resource carries (here the DBCluster's own `Tags`, set at CreateDBCluster). The member name `Tags` and its object shape are the fixed part; the keys and values are taken entirely from the source resource's stored tags (an untagged resource carries an empty object). Smithy for the surrounding operations: CreateEventSubscription.SnsTopicArn is "the Amazon Resource Name (ARN) of the SNS topic created for event notification", and the subscription exists to be told about the change.

Emulator: the document is rendered by `notification_document` in services/service-com-amazonaws-rds-amazonrdsv19/src/state/event_notifications.rs:344-354 (the RDS front door also serves DocumentDB, which shares the `rds` endpoint prefix), which builds the JSON from exactly six members read off `EventRecord` — `Event Source`, `Event Time`, `Source ID`, `Source ARN`, `Event ID`, `Event Message` — and `EventRecord` (src/state/events.rs:239-260) holds no tags at all, so there is nothing for it to render. The replayed notification body was `{'Event Source': 'db-cluster', 'Event Time': '...', 'Source ID': '<cluster-id>', 'Source ARN': 'arn:aws:rds:<region>:<account>:cluster:<cluster-id>', 'Event ID': 'http://docs.aws.amazon.com/AmazonRDS/latest/UserGuide/USER_Events.html#RDS-EVENT-0170', 'Event Message': 'DB cluster created as a new cluster'}` — every other member correct, `Tags` absent.

Why: a consumer that routes or enriches RDS/DocDB event notifications off the source resource's tags (the common pattern for per-environment or per-owner alerting) reads nothing: `Tags` is missing rather than empty, so a lookup raises a KeyError or silently falls through to a default route, and the notification is attributed to the wrong owner or dropped. A consumer cannot tell an untagged resource from one whose tags the emulator failed to publish.

Fix: the notification serializer and the event state behind it. `EventRecord` (services/service-com-amazonaws-rds-amazonrdsv19/src/state/events.rs) must carry the source resource's tag set as it stood when the change was recorded, captured where `record_event_at` / `record_event_with_message_at` are called from each lifecycle handler, and `notification_document` (src/state/event_notifications.rs) must render it as a `Tags` JSON object alongside the six members it already writes. The same record feeds the default-bus envelope (`bus_events`), so the capture belongs on the record rather than in either renderer.

Traces: docdb__sns.event-subscription-delivers-the-cluster-creation-event-to-its-topic — a tagged DocumentDB cluster's creation notification arrives at the subscribed queue with every member but `Tags`.

## Evidence
Expected (AWS, recorded): the notification body for the db-cluster creation event carries the source cluster's tags, e.g. `"Tags": {"<key>": "<value>"}` built from the DBCluster's own Tags (here the single tag the create supplied).

Actual (emulator): AssertionError: the event does not carry the cluster's tags: {'Event Source': 'db-cluster', 'Event Time': '2026-12-30 11:13:11.912', 'Source ID': 'sim2real-xsvc-evcl-fda9eefe2acf', 'Source ARN': 'arn:aws:rds:us-west-2:000000000000:cluster:sim2real-xsvc-evcl-fda9eefe2acf', 'Event ID': 'http://docs.aws.amazon.com/AmazonRDS/latest/UserGuide/USER_Events.html#RDS-EVENT-0170', 'Event Message': 'DB cluster created as a new cluster'}

(The identifiers, timestamp and account above are this run's values; the requirement is the presence of the `Tags` object and that its contents are the source resource's stored tags.)

Code: services/service-com-amazonaws-rds-amazonrdsv19/src/state/event_notifications.rs:344-354 renders exactly six members; services/service-com-amazonaws-rds-amazonrdsv19/src/state/events.rs:239-260 defines EventRecord with no tag field.

## Steps to Reproduce
1. sns.create_topic(Name=<topic>) and give it a policy allowing events.rds.amazonaws.com to Publish; subscribe an SQS queue with RawMessageDelivery=true.
2. docdb.create_event_subscription(SubscriptionName=<name>, SnsTopicArn=<topic>, SourceType="db-cluster", Enabled=True); wait for Status "active".
3. docdb.create_db_subnet_group(...), then docdb.create_db_cluster(DBClusterIdentifier=<id>, Engine="docdb", EngineVersion="5.0.0", MasterUsername=..., MasterUserPassword=..., DBSubnetGroupName=..., Tags=[{"Key": "sim2real", "Value": "<value>"}]); wait for Status "available".
4. Receive from the queue and JSON-parse the body of the message whose "Source ID" is <id>.
   Expected: the body contains a "Tags" object equal to {"sim2real": "<value>"}.
   Actual: no "Tags" key at all; the body holds only Event Source, Event Time, Source ID, Source ARN, Event ID and Event Message.
