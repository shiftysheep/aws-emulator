Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__s3__sqs__ssm.instance-job-writes-objects-and-every-s3-event-lands-in-sqs-with-matching-etag-size-sequencer
Issue-Key: ec2__s3__sqs__ssm.instance-job-writes-objects-and-every-s3-event-lands-in-sqs-with-matching-etag-size-sequencer|_drain#7|Timeout|resp = sqs.receive_message(
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.s3#AmazonS3 com.amazonaws.sqs#AmazonSQS com.amazonaws.ssm#AmazonSSM
Issue-Commit: a4041f082e81f190b5d31fe25f8b1cb3f2b20aea

# ec2__s3__sqs__ssm: the in-guest S3 event-notification scenario reaches no verdict — killed at the 60 s replay budget before any S3 event is graded

> _Note: this issue was identified against the code base at commit `a4041f082e81f190b5d31fe25f8b1cb3f2b20aea`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunInstances

## Description
Cause 1 of 1: the scenario in which a private instance's job writes derived objects through an S3 gateway endpoint and every S3 event lands in SQS reaches no verdict — the check is killed at the suite's wall budget with no assertion graded. Failing check: ec2__s3__sqs__ssm.instance-job-writes-objects-and-every-s3-event-lands-in-sqs-with-matching-etag-size-sequencer (verdict mismatch, detail "Check timed out after 60.0s"). It was marked neither ALREADY FILED nor OWNED in this replay, so no open issue carries its replay key.

AWS: recorded behavior only for the fixture settle; the behavior graded afterwards is S3's notification delivery and SQS's. Smithy (com-amazonaws-ssm-amazonssm): DescribeInstanceInformation returns an InstanceInformationList entry whose PingStatus becomes Online once the node registers, and SendCommand/GetCommandInvocation must reach a terminal CommandInvocationStatus carrying the guest's StandardOutputContent. The recording shows: a VPC with DNS support/hostnames, a private subnet and route table, interface endpoints for ssm/ssmmessages/ec2messages reaching state available, an S3 Gateway endpoint on that route table, a bucket whose notification configuration carries queue configurations for s3:ObjectCreated:*/s3:ObjectRemoved:* filtered to one prefix and s3:ObjectCreated:* filtered to another, and one private t3.micro guest that comes Online and runs its job via run command. For exactly the keys the job writes under the first prefix, the configured queue receives one event record per object carrying that object's eTag, size and a sequencer; an overwrite and a delete of a key raise its sequencer and the delete produces an s3:ObjectRemoved record; the queue filtered to the other prefix receives nothing for those keys (prefix filters are exclusive). The key names, object count and byte sizes are the request's values; the eTag, size and sequencer must describe the bytes actually stored.

Emulator: the replay reports only "Check timed out after 60.0s" — the process is killed with nothing recorded, so no status, error code or message is attributable to one operation. Hypothesis: the fixture barrier never completes in budget; its waits, in order, are the vpc_available waiter, three interface endpoints polled to state available, the S3 gateway endpoint and notification setup, RunInstances of the private guest from the AMI resolved through ssm:GetParameter, and then the guest becoming an Online managed node and running its job through SendCommand. Any one of those that never settles consumes the whole budget.

Why: a client cannot verify S3 event notifications end to end against this emulator — neither that exactly the matching prefix produces events, nor that each record's eTag, size and sequencer describe the bytes written, nor that an overwrite and a delete raise the sequencer. A missing or mis-shaped notification is indistinguishable from a working one, and a private-subnet estate (interface endpoints plus an S3 gateway endpoint) cannot be shown to work at all.

Fix: the fixture path the run stalls in — VPC interface-endpoint provisioning reaching available, the instance boot path and the SSM managed-node registration state DescribeInstanceInformation reads, and the in-guest execution SendCommand/GetCommandInvocation drive — and then the S3 bucket-notification delivery that must publish one record per matching object into the configured queue with that object's eTag, size and sequencer.

Related, not covering: open issue 20261219T061229Z-ec2-s3-sqs-ssm-the-in-guest-s3.md describes this same check timing out, but this replay reports the failure as UNOWNED (its recorded replay key, a Timeout at a specific drain site, no longer matches the failure this run produced), so it is filed here rather than assumed covered. Sibling checks of the group are owned by 20261114T172248Z-ec2-s3-sqs-ssm-aws-runshellscript-invocations-that.md, 20261219T205745Z-ec2-s3-sqs-ssm-s3-a-403-headobject-refusal-carries-a-parseable.md and 20261216T063654Z-ec2-s3-sqs-ssm-the-single-worker-sqs.md, none of which lists this one.

Traces: ec2__s3__sqs__ssm.instance-job-writes-objects-and-every-s3-event-lands-in-sqs-with-matching-etag-size-sequencer.

## Evidence
Replay report, service heading '### ec2__s3__sqs__ssm' (not marked ALREADY FILED, not marked OWNED):

[mismatch] ec2__s3__sqs__ssm.instance-job-writes-objects-and-every-s3-event-lands-in-sqs-with-matching-etag-size-sequencer
  Error: Check timed out after 60.0s

Actual: killed with no assertion graded and no SQS message examined — no HTTP status, error code or body was produced to compare.
Expected (the recording): after the fixture settles (the three interface endpoints available, the S3 gateway endpoint on the private route table, the guest Online as a managed node), the guest's job writes its derived objects under the watched prefix from the source object, and the queue bound to that prefix receives one s3:ObjectCreated record per written key whose eTag, size and sequencer match the stored bytes; an overwrite and a delete of a key raise its sequencer and the delete yields an s3:ObjectRemoved record; the queue bound to the other prefix receives nothing for those keys. Bucket, queue and instance names/ids, the object count and byte sizes are the request's or per-run values; the requirement is one matching record per matching key with a sequencer that rises on overwrite and delete.

## Steps to Reproduce
1. Create a VPC (e.g. 10.72.0.0/16) with DNS support and hostnames, one private /24 subnet and its route table; create interface endpoints for com.amazonaws.<region>.ssm, .ssmmessages and .ec2messages with PrivateDnsEnabled and poll each to state available; create the com.amazonaws.<region>.s3 Gateway endpoint on that route table.
2. Create a bucket and two SQS queues whose policies allow s3.amazonaws.com from this account; PutBucketNotificationConfiguration with s3:ObjectCreated:*/s3:ObjectRemoved:* filtered to the output prefix on one queue and s3:ObjectCreated:* filtered to the input prefix on the other; PutObject the source object under the input prefix.
3. RunInstances one private t3.micro from the AL2023 AMI (resolved through ssm:GetParameter) with an instance profile carrying AmazonSSMManagedInstanceCore and poll ssm:DescribeInstanceInformation until it reports PingStatus Online — the emulator does not get past this fixture inside the 60 s budget.
4. SendCommand the job that writes the derived objects under the output prefix and wait for a terminal GetCommandInvocation.
5. ReceiveMessage from both queues and compare each record's key, eTag, size and sequencer with the stored objects; overwrite and delete one key and confirm the sequencer rises, an s3:ObjectRemoved record arrives and the input-prefix queue stays empty.
Observed: the check is killed after 60.0 s with no notification graded.
