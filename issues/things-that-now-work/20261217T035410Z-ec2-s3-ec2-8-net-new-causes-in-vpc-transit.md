Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__s3.flow-log-object-last-modified-follows-its-file-name-timestamp ec2__s3.flow-log-partition-options-shape-the-delivered-s3-key-path ec2__s3.hive-hourly-flow-log-objects-land-under-partitioned-keys ec2__s3.hive-daily-parquet-flow-log-lands-under-its-dated-partition ec2__s3.transit-gateway-flow-log-files-in-s3-are-gzip-compressed ec2__s3.flow-log-file-in-an-acl-enabled-bucket-is-owned-apart-from-the-bucket-owner-with-full-control-for-both ec2__s3.flow-log-s3-destination-with-an-awslogs-subfolder-rejected ec2__s3.flow-log-to-a-bucket-whose-policy-the-creator-cannot-write-rejected ec2__s3.transit-gateway-flow-log-with-a-600-second-aggregation-interval-rejected ec2__s3.vpc-flow-log-to-s3-without-a-traffic-type-rejected
Issue-Key: ec2__s3.flow-log-object-last-modified-follows-its-file-name-timestamp|refused_knock#23|KeyError|return (rec["srcaddr"] == caller_ip and rec["dstaddr"] == target_ip
Issue-Key: ec2__s3.flow-log-partition-options-shape-the-delivered-s3-key-path|<genexpr>#13|KeyError|return any(r[col["srcaddr"]] == src and r[col["dstaddr"]] == dst
Issue-Key: ec2__s3.hive-hourly-flow-log-objects-land-under-partitioned-keys|refused_knock#23|KeyError|return (rec["srcaddr"] == caller_ip and rec["dstaddr"] == target_ip
Issue-Key: ec2__s3.hive-daily-parquet-flow-log-lands-under-its-dated-partition|_wait_for#29|AssertionError|raise AssertionError(f"{label} did not happen within {span:.0f}s; last read {value!r}")
Issue-Key: ec2__s3.transit-gateway-flow-log-files-in-s3-are-gzip-compressed|_wait_for#43|AssertionError|raise AssertionError(f"{label}: not reached in {budget_s:.0f}s, last read {value!r}")
Issue-Key: ec2__s3.flow-log-file-in-an-acl-enabled-bucket-is-owned-apart-from-the-bucket-owner-with-full-control-for-both|run#38|AssertionError|assert file_owner != owner_id, "in the ObjectWriter bucket the delivered file is owned by the bucket owner"
Issue-Key: ec2__s3.flow-log-s3-destination-with-an-awslogs-subfolder-rejected|run#11|AssertionError|assert refused["FlowLogIds"] == [], f"the AWSLogs/ subfolder created {refused['FlowLogIds']!r}"
Issue-Key: ec2__s3.flow-log-to-a-bucket-whose-policy-the-creator-cannot-write-rejected|run#21|AssertionError|assert bad.get("FlowLogIds") == [], f"a flow log was created to the ungranted bucket: {bad.get('FlowLogIds')!r}"
Issue-Key: ec2__s3.transit-gateway-flow-log-with-a-600-second-aggregation-interval-rejected|run#20|AssertionError|assert msg == ("max-aggregation-interval other than 60 sec / 1 min is not supported when the "
Issue-Key: ec2__s3.vpc-flow-log-to-s3-without-a-traffic-type-rejected|run#12|AssertionError|assert err["Code"] == "InvalidParameter", f"omitting TrafficType answered {err!r}"
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.s3#AmazonS3
Issue-Commit: 52bd24759de4ffb5143a7c74fcd8724d6d6a62e2

# ec2: 8 net-new causes in VPC/transit-gateway flow-log delivery to S3 — missing record fields, undelivered files, unvalidated destinations and wrong refusals

> _Note: this issue was identified against the code base at commit `52bd24759de4ffb5143a7c74fcd8724d6d6a62e2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateFlowLogs

## Description
Eight independent defects in flow-log delivery to S3 and in CreateFlowLogs' validation. The open issue 20261209T071435Z-ec2-s3-vpc-flow-logs-with-an-s3.md carries two other ec2__s3 flow-log checks and does not carry these replay keys.

Cause 1 of 8: delivered flow-log files omit the default record fields.
AWS: recorded behavior only — a flow log created without a custom `LogFormat` delivers files whose header line is the default format, which includes `srcaddr` and `dstaddr` (among version, account-id, interface-id, dstport, protocol, packets, bytes, start, end, action, log-status). Every row therefore has a `srcaddr`/`dstaddr` column.
Emulator: the delivered file's header has no `srcaddr` column at all — three independent checks fail with `KeyError: 'srcaddr'` when indexing the parsed header.
Why: no consumer can identify which flow a record describes; every Athena table, log parser or IDS built on the default format breaks on the first row.
Fix: the flow-log record writer's default `LogFormat` field set.
Traces: ec2__s3.flow-log-object-last-modified-follows-its-file-name-timestamp, ec2__s3.flow-log-partition-options-shape-the-delivered-s3-key-path, ec2__s3.hive-hourly-flow-log-objects-land-under-partitioned-keys.

Cause 2 of 8: a Hive-compatible, Parquet, daily-partitioned destination delivers no object at all.
AWS: recorded behavior only — a flow log whose `DestinationOptions` set `FileFormat=parquet`, `HiveCompatiblePartitions=true` and `PerHourPartition=false` delivers its files under a dated Hive partition path (`.../aws-account-id=<account>/aws-service=vpcflowlogs/aws-region=<region>/year=<y>/month=<m>/day=<d>/...`) and nothing under the plain layout.
Emulator: nothing is ever written under the bucket prefix (`the first flow log file under the bucket prefix did not happen within 5s; last read []`).
Why: the documented Hive/Parquet layout — the one Athena partition projection is built on — produces an empty bucket.
Fix: the flow-log delivery path's handling of `DestinationOptions` (file format and Hive partitioning).
Traces: ec2__s3.hive-daily-parquet-flow-log-lands-under-its-dated-partition.

Cause 3 of 8: transit-gateway flow logs are never delivered to S3.
AWS: recorded behavior only — a TransitGateway-resource flow log delivers gzip-compressed files to its bucket, each holding the records of that gateway only, and a flow driven across the gateway appears in one of them.
Emulator: the pinged flow never appears in any delivered file for the whole budget (`last read False`).
Why: transit-gateway traffic has no S3 audit trail at all.
Fix: the flow-log delivery path for `ResourceType=TransitGateway`.
Traces: ec2__s3.transit-gateway-flow-log-files-in-s3-are-gzip-compressed.

Cause 4 of 8: the delivered flow-log file in an ACL-enabled bucket is owned by the bucket owner.
AWS: recorded behavior only — in a bucket whose ObjectOwnership is ObjectWriter, the file the log-delivery service writes is owned by the DELIVERY account, not the bucket owner, and its ACL grants FULL_CONTROL to both; in an owner-enforced bucket the file carries the owner's grant alone.
Emulator: the delivered file's owner equals the bucket owner, so the ObjectWriter/owner-enforced distinction is erased.
Why: a bucket owner that relies on the two-grant ACL to tell service-delivered objects from its own cannot.
Fix: the flow-log delivery writer's object owner and ACL under ObjectWriter ownership.
Traces: ec2__s3.flow-log-file-in-an-acl-enabled-bucket-is-owned-apart-from-the-bucket-owner-with-full-control-for-both.

Cause 5 of 8: CreateFlowLogs accepts an S3 destination that points inside an `AWSLogs/` subfolder.
AWS: recorded behavior only — a `LogDestination` whose key prefix is or sits under `AWSLogs/` is refused: the response carries an empty `FlowLogIds` and an `Unsuccessful` entry, because that prefix is reserved by the log-delivery service.
Emulator: returns `FlowLogIds: ['fl-...']` — the flow log is created.
Why: the created flow log collides with the service's own reserved layout and the caller gets no refusal to correct.
Fix: CreateFlowLogs' validation of `LogDestination` key prefixes.
Traces: ec2__s3.flow-log-s3-destination-with-an-awslogs-subfolder-rejected.

Cause 6 of 8: CreateFlowLogs accepts a destination bucket whose policy denies the creator's write.
AWS: recorded behavior only — CreateFlowLogs checks at create time that the caller can write to the destination bucket; when the bucket policy denies it, the response carries an empty `FlowLogIds` and an `Unsuccessful` entry, and the pre-granted control bucket's policy is left untouched.
Emulator: returns `FlowLogIds: ['fl-...']` for the ungranted bucket.
Why: the flow log is created and then silently delivers nothing, instead of failing at the call the operator can fix.
Fix: CreateFlowLogs' create-time destination-bucket authorization check.
Traces: ec2__s3.flow-log-to-a-bucket-whose-policy-the-creator-cannot-write-rejected.

Cause 7 of 8: the refusal of a 600-second aggregation interval on a transit-gateway flow log uses the wrong sentence.
AWS: recorded behavior only — a TransitGateway flow log with `MaxAggregationInterval=600` is refused with the sentence `max-aggregation-interval other than 60 sec / 1 min is not supported when the resource type is TransitGateway or TransitGatewayAttachment` (fixed text; no per-run values). Smithy: `MaxAggregationInterval` is a plain Integer with no modelled range, so the restriction is runtime-only.
Emulator: answers `Invalid Flow Log Max Aggregation Interval.` — a generic sentence that names neither the value nor the resource-type rule.
Why: a caller cannot tell from the message that the restriction is resource-type-specific and that 60 is the only accepted value.
Fix: CreateFlowLogs' MaxAggregationInterval validation message.
Traces: ec2__s3.transit-gateway-flow-log-with-a-600-second-aggregation-interval-rejected.

Cause 8 of 8: CreateFlowLogs without TrafficType is refused with the wrong error code.
AWS: recorded behavior only — omitting `TrafficType` for a VPC flow log to S3 is refused with code `InvalidParameter`. Smithy: `TrafficType` is NOT @required on CreateFlowLogsRequest, so this is a runtime cross-member rule (it is required for VPC/Subnet/NetworkInterface resources), and AWS reports it as an invalid-parameter combination rather than a missing parameter.
Emulator: answers code `MissingParameter` with `The request must contain the parameter TrafficType`.
Why: a client branching on `InvalidParameter` to add TrafficType never matches, and generic missing-parameter handling misreports which member is at fault.
Fix: CreateFlowLogs' TrafficType validation — its error code and message.
Traces: ec2__s3.vpc-flow-log-to-s3-without-a-traffic-type-rejected.

## Evidence
Cause 1 — `KeyError: 'srcaddr'` while indexing the parsed header of a delivered file, in three checks.
Cause 2 — `AssertionError: the first flow log file under the bucket prefix did not happen within 5s; last read []`.
Cause 3 — `AssertionError: the pinged flow in a delivered log file: not reached in 5s, last read False`.
Cause 4 — `AssertionError: in the ObjectWriter bucket the delivered file is owned by the bucket owner`.
Cause 5 — `AssertionError: the AWSLogs/ subfolder created ['fl-...']`, expected `FlowLogIds == []`.
Cause 6 — `AssertionError: a flow log was created to the ungranted bucket: ['fl-...']`, expected `FlowLogIds == []`.
Cause 7 — got `'Invalid Flow Log Max Aggregation Interval.'`, expected `'max-aggregation-interval other than 60 sec / 1 min is not supported when the resource type is TransitGateway or TransitGatewayAttachment'`.
Cause 8 — got `{'Code': 'MissingParameter', 'Message': 'The request must contain the parameter TrafficType'}`, expected code `InvalidParameter`.

## Steps to Reproduce
1. CreateFlowLogs for a VPC with LogDestinationType=s3 and no LogFormat; drive traffic; read a delivered file's header — it has no srcaddr/dstaddr (cause 1).
2. Repeat with DestinationOptions {FileFormat: parquet, HiveCompatiblePartitions: true, PerHourPartition: false} and list the prefix — empty (cause 2).
3. CreateFlowLogs with ResourceType=TransitGateway, drive a flow across the gateway and search the delivered files (cause 3).
4. Deliver into a bucket with ObjectOwnership=ObjectWriter and read the delivered object's owner and ACL (cause 4).
5. CreateFlowLogs with LogDestination `arn:aws:s3:::<bucket>/AWSLogs/sub` (cause 5) and with a bucket whose policy denies the creator's s3:PutObject (cause 6).
6. CreateFlowLogs with ResourceType=TransitGateway and MaxAggregationInterval=600 (cause 7).
7. CreateFlowLogs for a VPC omitting TrafficType (cause 8).
