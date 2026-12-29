Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: firehose__kinesis__s3.cfn-deploy-firehose-missing-kinesis-permission-negative
Issue-Key: firehose__kinesis__s3.cfn-deploy-firehose-missing-kinesis-permission-negative|run#19|Timeout|time.sleep(10)
Issue-Finder-Service: com.amazonaws.kinesis#Kinesis_20131202
Issue-Trace-Services: com.amazonaws.firehose#Firehose_20150804 com.amazonaws.kinesis#Kinesis_20131202 com.amazonaws.s3#AmazonS3
Issue-Commit: d71daf5337c65e0ea04c8330f82a3d07771a53ed

# firehose__kinesis__s3: a CloudFormation-deployed KinesisStreamAsSource delivery stream reaches no verdict — the deploy-and-deliver pipeline never completes within the check's budget

> _Note: this issue was identified against the code base at commit `d71daf5337c65e0ea04c8330f82a3d07771a53ed`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDeliveryStream

## Description
Cause 1 of 1: the CloudFormation-provisioned Firehose estate whose delivery streams read a Kinesis data stream (DeliveryStreamType "KinesisStreamAsSource") never gets as far as delivering a record, so the check consumes its entire budget and is killed without ever reaching an assertion. Nothing about the scenario's verdict — positive control, negative control or restore — is observable.
Failing check: firehose__kinesis__s3.cfn-deploy-firehose-missing-kinesis-permission-negative.

AWS:      recorded behavior only for the end-to-end timing; the contract the check follows is the documented one. CreateDeliveryStream "is an asynchronous operation that immediately returns. The initial status of the Firehose stream is CREATING. After the Firehose stream is created, its status is ACTIVE and it now accepts data. If the Firehose stream creation fails, the status transitions to CREATING_FAILED" — so a CloudFormation stack carrying AWS::Kinesis::Stream, AWS::S3::Bucket, AWS::Logs::LogGroup/LogStream, two AWS::IAM::Role and two AWS::KinesisFirehose::DeliveryStream resources reaches CREATE_COMPLETE (or a terminal CREATE_FAILED/ROLLBACK_COMPLETE), and a KinesisStreamAsSource stream whose role may read the source stream then pulls records put to that stream and writes them under its configured S3 Prefix within its buffering hints (here IntervalInSeconds 0, SizeInMBs 1), i.e. promptly. A stream whose role lacks only kinesis:GetRecords delivers nothing and writes a delivery-error record carrying "errorCode": "Kinesis.AccessDenied" to its configured CloudWatch log stream.
Emulator: the check is killed by the harness at its 60 s wall-clock cap with no assertion having fired and nothing recorded beyond the timeout — the pipeline never produces the observable the first blocking beat waits for. The blocking beats, in order, are: cloudformation.create_stack of that estate followed by polling describe_stacks for a terminal CREATE_* status (300 s budget), then two kinesis.put_record calls, then polling s3.list_objects_v2/get_object under the "good/" prefix for the fully-permissioned sibling's marker (240 s budget). The run never emerges from that sequence.
Why:      every client of a Kinesis-sourced Firehose follows exactly this contract — deploy, wait for the stack/stream to settle, put to the source stream, read the delivered object — and gets neither a delivered object nor a failure: the estate is neither usable nor reported broken, so a CloudFormation/CDK pipeline and any integration test built on it hang rather than fail. It also hides every behavior this scenario exists to pin: that the role missing only kinesis:GetRecords delivers nothing under "bad/", that Firehose logs the specific error code "Kinesis.AccessDenied" (not a generic one) to its CloudWatch log stream, and that granting kinesis:GetRecords in place on the same role name restores delivery on the same delivery stream without anything being recreated.
Fix:      the CreateDeliveryStream handler's KinesisStreamAsSource path together with the delivery-stream status state machine and the Kinesis-source ingestion/delivery loop in the firehose service state, plus the CloudFormation AWS::KinesisFirehose::DeliveryStream resource provisioning that drives them — a created stream must settle to a terminal status and a settled KinesisStreamAsSource stream must pull from its source stream and write to its S3 destination (and, when its role cannot read the source, emit the Kinesis.AccessDenied delivery-error log record instead).
Traces:   firehose__kinesis__s3.cfn-deploy-firehose-missing-kinesis-permission-negative ("Check timed out after 60.0s", verdict mismatch, no assertion reached).

Related open issues, named because they look similar and none of them covers this check (the suite marked this failure neither ALREADY FILED nor OWNED): 20261225T183944Z-firehose-delivery-streams-rest-in-creating-and-never.md covers DirectPut/ExtendedS3, SSE and Iceberg streams created through the Firehose API resting in CREATING — not a CloudFormation-provisioned KinesisStreamAsSource stream; 20261129T054559Z (Lambda ProcessingConfiguration never delivers) and 20261220T212033Z (a record put to the nine-stack estate's ExtendedS3 stream never lands) concern other destinations/estates. If the Kinesis-source path turns out to share the create-settlement defect of 20261225T183944Z, this check still needs the ingestion and delivery-error-logging beats above, which that issue does not cover.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator booted from this checkout: 636/689 passed (92.3%). firehose__kinesis__s3 24/25 (96%), 1 failed — this check; the other 24 checks of that service heading pass, so the budget cap is not failing the group as a whole.

[mismatch] firehose__kinesis__s3.cfn-deploy-firehose-missing-kinesis-permission-negative
  Error: Check timed out after 60.0s

No assertion fired and no response body was recorded: the check was killed inside its first blocking wait, so the emulator's answer is the absence of the awaited state change rather than a wrong value.

Expected (AWS, per the CreateDeliveryStream contract and the check's own asserted sequence):
  1. cloudformation.describe_stacks(StackName=<stack>) -> StackStatus 'CREATE_COMPLETE' for the estate below (or a terminal CREATE_FAILED/ROLLBACK_COMPLETE, which the check reports as a hard failure rather than hanging on).
  2. after kinesis.put_record to the stack's AWS::Kinesis::Stream, s3.list_objects_v2(Bucket=<DestBucket>, Prefix='good/') eventually yields an object whose body contains the good marker (the fully-permissioned sibling delivers).
  3. logs.get_log_events(logGroupName=<LogGroup>, logStreamName=<BadLogStream>, startFromHead=True) eventually yields an event whose message carries "errorCode": "Kinesis.AccessDenied" (fixed error code; the surrounding record is the delivery-error JSON).
  4. no object under Prefix='bad/' contains the bad marker for the whole absence window (the denied role delivers nothing).
  5. after iam.put_role_policy grants the same role kinesis:GetRecords in place, a newly put record's marker appears under 'bad/'.

Actual (emulator):
  the run never leaves step 1-2: the 60 s wall-clock cap elapses with no stack-settled or object-delivered observation. Both waits are generous by design (300 s for the stack, 240 s for the first delivery, with BufferingHints IntervalInSeconds 0 / SizeInMBs 1 so a working pipeline delivers in seconds).

The estate under test (from the check's template builder) — stack names, bucket names, generated stream/role/log-stream names and markers are per-run values, not requirements:
  AWS::Kinesis::Stream (ShardCount 1); AWS::S3::Bucket; AWS::Logs::LogGroup (RetentionInDays 1) with two AWS::Logs::LogStream;
  two AWS::IAM::Role trusting firehose.amazonaws.com, identical except that GoodRole's inline policy grants kinesis:DescribeStream, DescribeStreamSummary, GetShardIterator, ListShards AND GetRecords on the stream while BadRole grants the same set WITHOUT kinesis:GetRecords (both grant the full S3 set and logs:PutLogEvents);
  two AWS::KinesisFirehose::DeliveryStream with DeliveryStreamType 'KinesisStreamAsSource', KinesisStreamSourceConfiguration {KinesisStreamARN, RoleARN} and S3DestinationConfiguration {BucketARN, RoleARN, Prefix 'good/' resp. 'bad/', BufferingHints {IntervalInSeconds 0, SizeInMBs 1}, CloudWatchLoggingOptions {Enabled true, LogGroupName, LogStreamName}}.
  Capabilities CAPABILITY_IAM, CAPABILITY_NAMED_IAM.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay firehose__kinesis__s3.cfn-deploy-firehose-missing-kinesis-permission-negative (or the whole simparity-behavioral-aws-v1 suite).
2. cloudformation.create_stack with the estate described under Evidence (one AWS::Kinesis::Stream of ShardCount 1, one AWS::S3::Bucket, one AWS::Logs::LogGroup plus two AWS::Logs::LogStream, GoodRole and BadRole as described, and two AWS::KinesisFirehose::DeliveryStream of DeliveryStreamType 'KinesisStreamAsSource' pointing at that stream with Prefix 'good/' and 'bad/'), Capabilities ['CAPABILITY_IAM','CAPABILITY_NAMED_IAM'].
3. Poll cloudformation.describe_stacks every 5 s. Expect StackStatus to reach a terminal CREATE_COMPLETE (or terminal CREATE_FAILED/ROLLBACK_COMPLETE). Record which status it rests in and for how long.
4. Poll firehose.describe_delivery_stream for both delivery streams. Expect DeliveryStreamStatus 'ACTIVE' (or terminal 'CREATING_FAILED' with a FailureDescription), with Source.KinesisStreamSourceDescription naming the stack's Kinesis stream.
5. kinesis.put_record(StreamName=<the stack's stream>, Data=json of {"marker": "good-<id>"}, PartitionKey='pk-good') and a second record with marker 'bad-<id>'.
6. Poll s3.list_objects_v2(Bucket=<DestBucket>, Prefix='good/') and read each object. Expect the good marker to appear (the GoodRole stream delivers). Observe: nothing within the budget.
7. Poll logs.get_log_events(logGroupName=<LogGroup>, logStreamName=<BadLogStream>, startFromHead=True). Expect an event whose message contains "errorCode": "Kinesis.AccessDenied" for the BadRole stream.
8. For 150 s assert no object under Prefix='bad/' contains the bad marker.
9. iam.put_role_policy(RoleName=<BadRole>, PolicyName='FirehoseAccess', PolicyDocument=the same policy with kinesis:GetRecords added) — same role, same delivery stream, nothing recreated — then put a record with marker 'restored-<id>' and expect it to appear under Prefix='bad/'.
