Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__s3.flow-log-s3-destination-with-an-awslogs-subfolder-rejected ec2__s3.flow-log-to-a-bucket-whose-policy-the-creator-cannot-write-rejected ec2__s3.flow-log-file-in-an-acl-enabled-bucket-is-owned-apart-from-the-bucket-owner-with-full-control-for-both ec2__s3.flow-log-object-last-modified-follows-its-file-name-timestamp ec2__s3.flow-log-partition-options-shape-the-delivered-s3-key-path ec2__s3.hive-hourly-flow-log-objects-land-under-partitioned-keys ec2__s3.transit-gateway-flow-log-files-in-s3-are-gzip-compressed ec2__s3.vpc-flow-log-to-s3-without-a-traffic-type-rejected
Issue-Key: ec2__s3.flow-log-s3-destination-with-an-awslogs-subfolder-rejected|run#13|AssertionError|assert failures == [(vpc, "400", _NOT_ALLOWED)], f"AWSLogs/ subfolder failures {failures!r}"
Issue-Key: ec2__s3.flow-log-to-a-bucket-whose-policy-the-creator-cannot-write-rejected|run#21|AssertionError|assert bad.get("FlowLogIds") == [], f"a flow log was created to the ungranted bucket: {bad.get('FlowLogIds')!r}"
Issue-Key: ec2__s3.flow-log-file-in-an-acl-enabled-bucket-is-owned-apart-from-the-bucket-owner-with-full-control-for-both|run#38|AssertionError|assert file_owner != owner_id, "in the ObjectWriter bucket the delivered file is owned by the bucket owner"
Issue-Key: ec2__s3.flow-log-object-last-modified-follows-its-file-name-timestamp|_await_records#23|AssertionError|raise AssertionError(
Issue-Key: ec2__s3.flow-log-partition-options-shape-the-delivered-s3-key-path|_await_records#13|AssertionError|raise AssertionError(
Issue-Key: ec2__s3.hive-hourly-flow-log-objects-land-under-partitioned-keys|_await_records#23|AssertionError|raise AssertionError(
Issue-Key: ec2__s3.transit-gateway-flow-log-files-in-s3-are-gzip-compressed|_wait_for#43|AssertionError|raise AssertionError(f"{label}: not reached in {budget_s:.0f}s, last read {value!r}")
Issue-Key: ec2__s3.vpc-flow-log-to-s3-without-a-traffic-type-rejected|_until#26|Timeout|time.sleep(pause)
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.s3#AmazonS3
Issue-Commit: 4ea51bb52efdecffae4571af88e51f80dd37753d

# ec2__s3: 5 net-new causes — VPC flow-log delivery to S3 (refusal wording, missing bucket-policy check, delivered-object ownership, records omit the observed traffic, and a TrafficType refusal that never settles)

> _Note: this issue was identified against the code base at commit `4ea51bb52efdecffae4571af88e51f80dd37753d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateFlowLogs

## Description
Five independent defects in the EC2 VPC-flow-log-to-S3 path, all grounded in failing behavioral checks of the ec2__s3 suite that the replay report did not mark ALREADY FILED or OWNED. They are listed as five separate causes; all five must be closed before this issue is submitted.

Cause 1 of 5: CreateFlowLogs refuses an `AWSLogs/` subfolder with the wrong message.
AWS: Smithy: CreateFlowLogs input member LogDestination (String), output member Unsuccessful (UnsuccessfulItemSet); the operation declares no modeled errors, so a per-resource refusal is reported inside Unsuccessful[].Error as {Code, Message}. Recorded behavior: a LogDestination whose object-key prefix is the reserved `AWSLogs/` subfolder is refused per resource with Code "400" and Message "LogDestination prefix contains characters 'AWSLogs/' that are not allowed." — the whole sentence is fixed text; the only variable part is the quoted offending character sequence taken from the request's LogDestination prefix. FlowLogIds comes back empty, no flow log is created, and the bucket gains no policy. The same prefix without the trailing slash (`AWSLogs`) is accepted.
Emulator: refuses the request (FlowLogIds empty, one Unsuccessful entry, Code "400"), but the message is its own wording "AWSLogs is not allowed as a subfolder name in log-destination".
Why: a client that matches on the refusal message (or surfaces it to an operator) to distinguish a reserved-prefix rejection from any other per-resource failure sees text AWS never emits, so the rejection class cannot be recognised.
Fix: the message template in the LogDestination prefix validation of the CreateFlowLogs handler.
Traces: ec2__s3.flow-log-s3-destination-with-an-awslogs-subfolder-rejected.

Cause 2 of 5: CreateFlowLogs accepts an S3 destination whose bucket policy does not permit the creator to write delivery grants.
AWS: recorded behavior only — CreateFlowLogs naming a bucket whose policy the caller cannot write (so the log-delivery grant cannot be added) is refused per resource: FlowLogIds is empty and the VPC appears in Unsuccessful with the delivery-permission failure; no flow log is created.
Emulator: the call succeeds and returns a flow-log id (recorded run returned FlowLogIds=['fl-0000000000000015a'] for the ungranted bucket).
Why: a client relying on the refusal to detect a misconfigured destination bucket gets a flow log it believes is delivering, and never learns that no object will ever land.
Fix: the destination-permission validation of the CreateFlowLogs handler (the S3 bucket-policy/grant precondition), plus the Unsuccessful item it must report.
Traces: ec2__s3.flow-log-to-a-bucket-whose-policy-the-creator-cannot-write-rejected.

Cause 3 of 5: a flow-log file delivered to an ObjectWriter bucket is owned by the bucket owner.
AWS: recorded behavior only (documented at vpc/latest/userguide/flow-logs-file-permissions.html) — in a bucket whose ObjectOwnership is ObjectWriter, the delivered flow-log object is owned by the log-delivery canonical user, which is a different 64-hex canonical id from the bucket owner's, and the object ACL grants FULL_CONTROL to exactly those two canonical users. In a BucketOwnerEnforced bucket the object is owned by the bucket owner alone with a single FULL_CONTROL grant.
Emulator: the object delivered into the ObjectWriter bucket carries the bucket owner's canonical id as its owner, so no second grantee exists.
Why: a client that reads the object ACL to learn which principal wrote the file — or that relies on the two-grantee ACL to let a second account read deliveries — sees an ownership model AWS does not produce.
Fix: the object-ownership/ACL the flow-log delivery writer sets when it puts an object into an ACL-enabled bucket.
Traces: ec2__s3.flow-log-file-in-an-acl-enabled-bucket-is-owned-apart-from-the-bucket-owner-with-full-control-for-both.

Cause 4 of 5: delivered flow-log objects contain no record of the traffic that actually crossed the interface or transit gateway.
AWS: recorded behavior only — the records in the delivered .log.gz objects describe the flows that traversed the monitored ENI/transit gateway: a refused TCP connection appears as a REJECT record for the probe's 5-tuple, and an ICMP flow to a peer address appears under the configured tgw fields. The object layout the emulator produces is already correct (default, hive-daily and hive-hourly key paths and gzip encoding all match), so only the record content diverges.
Emulator: objects are delivered under the right keys, but none of them holds the probe flow. Replay shows many delivered keys and the assertion "no record of the refused connections arrived under s3://<bucket>/<prefix>/" and "the pinged flow in a delivered log file: not reached", i.e. the content is synthetic and not derived from the traffic the guest generated.
Why: a client that reads flow logs to answer "did this connection happen, and was it accepted or rejected" — the entire purpose of the feature — gets objects that never mention its traffic.
Fix: the flow-log record producer in the EC2 data plane (the source of the records written by the S3 delivery path), not the key layout or the compression.
Traces: ec2__s3.flow-log-object-last-modified-follows-its-file-name-timestamp, ec2__s3.flow-log-partition-options-shape-the-delivered-s3-key-path, ec2__s3.hive-hourly-flow-log-objects-land-under-partitioned-keys, ec2__s3.transit-gateway-flow-log-files-in-s3-are-gzip-compressed.

Cause 5 of 5: the CreateFlowLogs-to-S3-without-TrafficType refusal never settles.
AWS: recorded behavior only — a VPC flow log to S3 that omits TrafficType is refused: no flow log exists afterwards and the bucket gains no delivery grant for its prefix, while the same request naming TrafficType=ALL is accepted. (Smithy: CreateFlowLogs.TrafficType targets the TrafficType enum and is not marked required, so the requirement is enforced by the service, not by shape validation.)
Emulator: the check reaches no verdict at all — its process outlives the 60 s budget and is killed, so neither the refusal nor the positive control is ever observed.
Why: a client cannot tell whether the omission is rejected or silently accepted, and any call on this path may hang instead of answering.
Fix: the TrafficType precondition of the CreateFlowLogs handler and whatever in that path fails to answer within the budget.
Traces: ec2__s3.vpc-flow-log-to-s3-without-a-traffic-type-rejected.

## Evidence
Cause 1 — expected Unsuccessful entry (vpc-id, '400', "LogDestination prefix contains characters 'AWSLogs/' that are not allowed."); got (vpc-00000000000000150, '400', 'AWSLogs is not allowed as a subfolder name in log-destination').
Cause 2 — AssertionError: a flow log was created to the ungranted bucket: ['fl-0000000000000015a'] (expected FlowLogIds == []).
Cause 3 — AssertionError: in the ObjectWriter bucket the delivered file is owned by the bucket owner (expected the delivered object's Owner.ID to be a 64-hex canonical id different from GetBucketAcl's Owner.ID, with FULL_CONTROL granted to both).
Cause 4 — AssertionError: "no record of the refused connections arrived under s3://<bucket>/edge-traffic/ ...; keys read: [9 objects under .../vpcflowlogs/...log.gz]"; "probe flow 10.73.4.5->10.73.4.4:27431 not delivered under every prefix"; "no record of the refused connections arrived under s3://<bucket>/netlogs/"; "the pinged flow in a delivered log file: not reached, last read False". Objects exist and are keyed/compressed correctly; only their records are missing the observed flows.
Cause 5 — Error: Check timed out after 60.0s (no verdict reached).

## Steps to Reproduce
1. Replay the ec2__s3 behavioral checks named in trace_ids against the emulator.
2. Cause 1: CreateFlowLogs(ResourceIds=[vpc], ResourceType=VPC, TrafficType=ACCEPT, LogDestinationType=s3, LogDestination=arn:aws:s3:::<bucket>/AWSLogs/) and read Unsuccessful[0].Error.Message.
3. Cause 2: create a bucket whose policy denies the caller the ability to add the delivery grant, then CreateFlowLogs to it and read FlowLogIds.
4. Cause 3: create a bucket with ObjectOwnership=ObjectWriter, attach an ENI flow log to it, generate traffic, then GetObjectAcl on the first delivered object and compare Owner.ID with GetBucketAcl Owner.ID.
5. Cause 4: run a flow log (default, hive-daily and hive-hourly layouts, and a transit-gateway flow log), generate a known probe flow, then gunzip the delivered objects and look for the probe 5-tuple.
6. Cause 5: CreateFlowLogs to S3 omitting TrafficType and observe that the call never produces a verdict within the check budget.
