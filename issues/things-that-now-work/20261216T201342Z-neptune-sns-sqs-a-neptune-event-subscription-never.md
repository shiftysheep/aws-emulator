Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: neptune__sns__sqs.cluster-parameter-change-event-reaches-queue-and-describe-events neptune__sns__sqs.disabled-event-subscription-withholds-events-until-enabled
Issue-Key: neptune__sns__sqs.cluster-parameter-change-event-reaches-queue-and-describe-events|_wait_for_note#21|Timeout|for msg in sqs.receive_message(QueueUrl=url, MaxNumberOfMessages=10,
Issue-Key: neptune__sns__sqs.disabled-event-subscription-withholds-events-until-enabled|_latency#14|Timeout|time.sleep(1)
Issue-Finder-Service: com.amazonaws.neptune#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.neptune#AmazonRDSv19 com.amazonaws.sns#AmazonSimpleNotificationService com.amazonaws.sqs#AmazonSQS
Issue-Commit: 6d4c35c43d6f71f4dc2645834fc26d3fd9836e27

# neptune__sns__sqs: a Neptune event subscription never publishes anything to its SNS topic — neither the subscription-confirmation notice nor the parameter-change event (RDS-EVENT-0037) reaches the subscribed queue

> _Note: this issue was identified against the code base at commit `6d4c35c43d6f71f4dc2645834fc26d3fd9836e27`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEventSubscription

## Description
THIS ISSUE HAS 1 CAUSE.

Cause 1 of 1: Neptune event notifications are never delivered to the SNS topic an event subscription names, so an SQS queue subscribed to that topic receives nothing.
AWS: Smithy CreateEventSubscription (com.amazonaws.neptune#AmazonRDSv19) binds a SubscriptionName to an SnsTopicArn with a SourceType and optional SourceIds/EventCategories/Enabled; the notifications themselves are not modelled, so this is recorded behavior. Recorded behavior shows two publications on the topic:
  (a) immediately after the subscription is created, an SNS message with Subject "RDS Notification Message" whose Message is "This is a message to notify that RDS will attempt to send you event notifications of type <source type> to the topic <topic arn>." (fixed text around two variable parts: the SourceType from the request and the SnsTopicArn from the request);
  (b) for each matching event, an SNS message with Subject "AWS Neptune Notification Message" whose Message is a JSON document carrying "Event Source" = the source type, "Source ID" = the resource identifier, "Source ARN" = arn:<partition>:rds:<region>:<account>:pg:<group> for a parameter group, "Event Message" = the event text — for a cluster parameter change "Updated parameter <name> to <value> with apply method <apply method>" (fixed text "Updated parameter ", " to ", " with apply method "; the variable parts are the ParameterName, ParameterValue and ApplyMethod from the ModifyDBClusterParameterGroup request) — and an "Event ID" ending in "#RDS-EVENT-0037". The same event is also listed by DescribeEvents with SourceType 'db-parameter-group' and EventCategories ['configuration change']. A subscription created with Enabled=false publishes neither for the events it withholds, while an enabled twin on another topic receives them.
Emulator: nothing is ever published. Both checks create the topic, an SQS queue with an sns.amazonaws.com SendMessage policy, an SNS sqs subscription and a Neptune event subscription, then modify a neptune1.4 DB cluster parameter group and poll ReceiveMessage; no envelope with Subject "RDS Notification Message" or "AWS Neptune Notification Message" ever arrives, so each check exhausts its receive budget and is killed at the 60 s check timeout. (SNS->SQS delivery itself is exercised by other passing checks; what is missing is the Neptune side ever publishing.)
Why: the entire Neptune event-notification data plane is inert. A client that wires alarms, automation or audit pipelines to Neptune events receives nothing at all, and the Enabled=false semantics cannot be distinguished from the enabled case because neither delivers — so a test that proves notifications are suppressed passes for the wrong reason.
Fix: the Neptune crate's event pipeline — the mutating handlers (ModifyDBClusterParameterGroup and its siblings) must record an event (event id RDS-EVENT-0037, category 'configuration change', source type/identifier/ARN) and fan it out to every ENABLED event subscription whose SourceType/SourceIds/EventCategories match, publishing the "AWS Neptune Notification Message" envelope to the subscription's SnsTopicArn; CreateEventSubscription must publish the "RDS Notification Message" confirmation notice on the named topic; DescribeEvents must list the same events and filter them by SourceType/SourceIdentifier.
Traces: neptune__sns__sqs.cluster-parameter-change-event-reaches-queue-and-describe-events, neptune__sns__sqs.disabled-event-subscription-withholds-events-until-enabled.

## Evidence
Replay of simparity-behavioral-aws-v1 — both neptune__sns__sqs checks: "Error: Check timed out after 60.0s" (verdict: mismatch).

neptune__sns__sqs.cluster-parameter-change-event-reaches-queue-and-describe-events: after CreateDBClusterParameterGroup(family='neptune1.4'), CreateTopic, CreateQueue + SetQueueAttributes(Policy allowing sns.amazonaws.com SendMessage) and Subscribe(Protocol='sqs'), the check calls CreateEventSubscription(SourceType='db-parameter-group', Enabled=True) and then polls ReceiveMessage for up to 180 s for an envelope with Subject 'RDS Notification Message'.
  Expected: that confirmation envelope, with Message "This is a message to notify that RDS will attempt to send you event notifications of type db-parameter-group to the topic <topic arn>."; then, after ModifyDBClusterParameterGroup(neptune_query_timeout=61000, ApplyMethod='pending-reboot'), an envelope with Subject 'AWS Neptune Notification Message' whose Message JSON has Event Source 'db-parameter-group', Event Message "Updated parameter neptune_query_timeout to 61000 with apply method pending-reboot", Source ARN arn:<partition>:rds:<region>:<account>:pg:<group> and an Event ID ending '#RDS-EVENT-0037'; and DescribeEvents listing the same event with EventCategories ['configuration change'].
  Actual: no envelope of either kind arrives; the check is killed by the harness at 60 s still inside the first receive loop.

neptune__sns__sqs.disabled-event-subscription-withholds-events-until-enabled: two topic/queue pairs with an Enabled=True and an Enabled=False subscription; after ModifyDBClusterParameterGroup(neptune_query_timeout=62000) the enabled twin must deliver "Updated parameter neptune_query_timeout to 62000 with apply method pending-reboot" (and the disabled one nothing).
  Actual: the enabled subscription delivers nothing either; the check is killed at 60 s inside its delivery-latency loop.

## Steps to Reproduce
1. Boot the emulator; point botocore 'neptune', 'sns' and 'sqs' clients at it.
2. CreateDBClusterParameterGroup(DBClusterParameterGroupName='probe-cpg', DBParameterGroupFamily='neptune1.4', Description='probe').
3. CreateTopic(Name='probe'); CreateQueue(QueueName='probe'); GetQueueAttributes(QueueArn); SetQueueAttributes(Policy allowing Service sns.amazonaws.com sqs:SendMessage on that queue ARN for the topic ARN); Subscribe(TopicArn=..., Protocol='sqs', Endpoint=<queue arn>, ReturnSubscriptionArn=True).
4. CreateEventSubscription(SubscriptionName='probe-es', SnsTopicArn=<topic>, SourceType='db-parameter-group', Enabled=True).
5. ReceiveMessage(QueueUrl=..., WaitTimeSeconds=2) in a loop.
   Observed: nothing. Expected: an envelope with Subject 'RDS Notification Message' and the confirmation sentence above.
6. ModifyDBClusterParameterGroup(DBClusterParameterGroupName='probe-cpg', Parameters=[{'ParameterName':'neptune_query_timeout','ParameterValue':'61000','ApplyMethod':'pending-reboot'}]) and keep receiving.
   Observed: nothing. Expected: an envelope with Subject 'AWS Neptune Notification Message' carrying Event Source 'db-parameter-group', Event Message 'Updated parameter neptune_query_timeout to 61000 with apply method pending-reboot', Source ARN arn:aws:rds:<region>:<account>:pg:probe-cpg and an Event ID ending '#RDS-EVENT-0037'.
7. DescribeEvents(Duration=60) and DescribeEvents(SourceType='db-parameter-group', SourceIdentifier='probe-cpg') must list that event with EventCategories ['configuration change'], and a read with SourceType='db-instance' must not.
8. Repeat with Enabled=False on a second topic/queue pair: it must receive nothing until ModifyEventSubscription(Enabled=True), after which only events created AFTER enabling arrive.
Or replay the behavioral checks listed in trace_ids.
