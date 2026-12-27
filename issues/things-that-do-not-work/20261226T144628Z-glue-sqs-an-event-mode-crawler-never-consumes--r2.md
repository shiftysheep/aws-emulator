Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: glue__sqs.deploy-glue-crawler-sqs-dlq-configured-positive glue__sqs.glue-crawler-sqs-dlq-receives-malformed-event-rejected
Issue-Key: glue__sqs.deploy-glue-crawler-sqs-dlq-configured-positive|run#27|Timeout|dlq_messages = sqs.receive_message(
Issue-Key: glue__sqs.glue-crawler-sqs-dlq-receives-malformed-event-rejected|_receive_from_dlq#30|Timeout|resp = sqs.receive_message(QueueUrl=dlq_url, MaxNumberOfMessages=1, WaitTimeSeconds=wait)
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.glue#AWSGlue com.amazonaws.sqs#AmazonSQS
Issue-Commit: 276e7175b76d2b2a104f1ac433e7998b7a2b56f7

# glue__sqs: an event-mode crawler never consumes its configured EventQueueArn, so a malformed S3-event message is never drained and both DLQ checks reach no verdict

> _Note: this issue was identified against the code base at commit `276e7175b76d2b2a104f1ac433e7998b7a2b56f7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartCrawler

## Description
One net-new root cause (Cause 1 of 1) reached through the glue__sqs behavioral checks.

Cause 1 of 1 — a crawler whose S3 target carries EventQueueArn and DlqEventQueueArn and whose RecrawlPolicy is CRAWL_EVENT_MODE never reads from that event queue during a crawl, so a message sitting on it is neither consumed nor discarded and the crawl produces no event-driven catalog change. Failing checks: glue__sqs.deploy-glue-crawler-sqs-dlq-configured-positive, glue__sqs.glue-crawler-sqs-dlq-receives-malformed-event-rejected.

AWS: recorded behavior only for the runtime behavior — Glue's Smithy model types the wiring but not the queue-consumption contract. Smithy: S3Target.EventQueueArn ("A valid Amazon SQS ARN") and S3Target.DlqEventQueueArn ("A valid Amazon dead-letter SQS ARN") on com.amazonaws.glue#S3Target; RecrawlPolicy.RecrawlBehavior enum value CRAWL_EVENT_MODE, documented as "crawling only the changes identified by Amazon S3 events". The recordings show that for such a crawler StartCrawler drives a run that receives from the queue named by EventQueueArn: a body it cannot parse as an S3 event-notification payload is deleted from the source queue on the FIRST receive and discarded outright — it is not routed to the queue named by DlqEventQueueArn, it does not fail the crawl (LastCrawl.Status stays SUCCEEDED), and its receive count never grows, so it can never exhaust the source queue's RedrivePolicy maxReceiveCount. After the run the source queue's ApproximateNumberOfMessages is 0 and the DLQ is empty. A well-formed S3 event queued afterwards is consumed by the next run and adds exactly one partition to the already-cataloged table, still leaving the DLQ empty.

Emulator: neither check ever observes the queue being drained. Both end with the harness verdict "Check timed out after 60.0s" — the first while polling get_queue_attributes(ApproximateNumberOfMessages) for the main queue to fall to 0 after start_crawler/READY ("main queue drained of the malformed event by the crawl"), the second at the equivalent point of the same sequence. No refusal and no error is returned by any Glue or SQS call; the crawler simply reports READY again with the message still on the queue. Hypothesis: the crawler worker has no event-mode queue consumer at all, so EventQueueArn/DlqEventQueueArn are accepted and stored but never read.

Why: a client that uses S3-event-notification-driven incremental crawls (the documented CRAWL_EVENT_MODE pattern) sees messages accumulate on its event queue forever while every control-plane read reports a healthy, SUCCEEDED crawler. Nothing is cataloged from the events, the DLQ never fills, and the discard-vs-DLQ contract that distinguishes an unparseable payload from a processing failure cannot be exercised, so the whole incremental-crawl path silently does nothing and cannot be debugged from the API.

Fix: the crawler run worker's event-mode stage in the Glue service — it must receive from the queue named by S3Target.EventQueueArn while a CRAWL_EVENT_MODE run executes, delete an unparseable body on first receive without forwarding it to S3Target.DlqEventQueueArn, and apply a well-formed S3 event-notification record to the catalog (adding the partition for the object's key prefix) before returning the crawler to READY with LastCrawl.Status SUCCEEDED.

Related but NOT covering these checks: open issue 20261111T052620Z-glue-sqs-3-net-new-causes-an-event.md describes the same absent drain as its Cause 3 and names deploy-glue-crawler-sqs-dlq-configured-positive in its trace ids, but the replay did not attribute either of these failures to it — its recorded replay key for that check (_poll_until#25) no longer matches the failure, and glue-crawler-sqs-dlq-receives-malformed-event-rejected is not carried by it at all.

Traces: the two failing checks above; the crawler run/worker code under services/service-com-amazonaws-glue-awsglue/src.

## Evidence
Cause 1 of 1.

Expected (AWS): after StartCrawler on a CRAWL_EVENT_MODE crawler whose S3 target names an event queue and a DLQ, with one unparseable message on the event queue —
  - get_queue_attributes(event queue, ApproximateNumberOfMessages) == "0" (drained on first receive),
  - receive_message(DLQ) returns no message containing the malformed body,
  - get_crawler(...)["Crawler"]["LastCrawl"]["Status"] == "SUCCEEDED",
  - get_partitions(...) count unchanged by the malformed event, then +1 after a well-formed S3 event is queued and the crawler is started again.

Actual (emulator):
  [mismatch] glue__sqs.deploy-glue-crawler-sqs-dlq-configured-positive
  Error: Check timed out after 60.0s
  (stalls in _poll_until on "main queue drained of the malformed event by the crawl" — ApproximateNumberOfMessages never reaches 0)

  [mismatch] glue__sqs.glue-crawler-sqs-dlq-receives-malformed-event-rejected
  Error: Check timed out after 60.0s
  (same sequence: the malformed message is still on the event queue after the crawler returns to READY, so the "malformed message should have been drained from the event queue, N left" assertion is never reached within the cap)

No Glue or SQS call is refused; no error code or status diverges. The divergence is the absence of any receive/delete against the configured EventQueueArn.

## Steps to Reproduce
1. Create an S3 bucket and put an object under data/table1/dt=2024-01-01/data.csv.
2. Create two standard SQS queues: an event queue and a DLQ (give the event queue a RedrivePolicy at the DLQ with maxReceiveCount 1 to make a re-receive observable).
3. Create an IAM role trusted by glue.amazonaws.com with sqs:ReceiveMessage/DeleteMessage/GetQueueAttributes/PurgeQueue etc. on both queue ARNs and s3:GetObject/ListBucket on the bucket.
4. Create a Glue database, then glue.create_crawler with Targets={"S3Targets":[{"Path":"s3://<bucket>/data/","EventQueueArn":<event queue arn>,"DlqEventQueueArn":<dlq arn>}]}, RecrawlPolicy={"RecrawlBehavior":"CRAWL_EVENT_MODE"}.
5. glue.start_crawler and wait for State==READY; confirm LastCrawl.Status==SUCCEEDED and the first (full-listing) crawl cataloged the table/partition.
6. sqs.send_message onto the event queue with a body that is not an S3 event notification, e.g. {"not_an_s3_event": true, "marker": "sim2real-malformed"}.
7. glue.start_crawler again and wait for State==READY.
8. Poll sqs.get_queue_attributes(event queue, ["ApproximateNumberOfMessages"]) — observe it stays at 1: the crawl never received or deleted the message. Poll the DLQ — observe it stays empty, so the message is neither discarded nor redriven.
9. Repeat the same wiring deployed as a CloudFormation stack (AWS::SQS::Queue event queue + DLQ, AWS::S3::Bucket with a QueueConfigurations notification, AWS::IAM::Role, AWS::Glue::Database, AWS::Glue::Crawler with the two queue ARNs) — the same absence is observed.
10. Queue a well-formed S3 ObjectCreated:Put record for a new key under data/table1/dt=2024-01-02/ and start the crawler — observe no new partition is added, confirming the event queue is never consumed.
