Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: firehose__s3.query-partition-key-in-prefix-without-dynamic-partitioning-rejected
Issue-Key: firehose__s3.query-partition-key-in-prefix-without-dynamic-partitioning-rejected|_refused#6|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {answer!r}")
Issue-Finder-Service: com.amazonaws.firehose#Firehose_20150804
Issue-Trace-Services: com.amazonaws.firehose#Firehose_20150804 com.amazonaws.s3#AmazonS3
Issue-Commit: cffae02eb28fd1f721e1982a3bb98266b014e477

# firehose__s3: CreateDeliveryStream accepts a partitionKeyFromQuery namespace in the prefix while dynamic partitioning is disabled

> _Note: this issue was identified against the code base at commit `cffae02eb28fd1f721e1982a3bb98266b014e477`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDeliveryStream

## Description
Cause 1 of 1: the prefix/dynamic-partitioning cross-check is missing on the disabled side.
AWS: a !{partitionKeyFromQuery:<key>} namespace may appear in an ExtendedS3 Prefix only when DynamicPartitioningConfiguration.Enabled is true. With dynamic partitioning off, CreateDeliveryStream is refused InvalidArgumentException (400) with message "Dynamic Partitioning Namespaces can only be part of a prefix expression when Dynamic Partitioning is enabled." — fixed text, no variable part — and the refused name is not readable (DescribeDeliveryStream answers ResourceNotFoundException). The identical request with dynamic partitioning enabled is accepted and substitutes the key into the delivered object's prefix.
Emulator: the create with dynamic partitioning disabled answers HTTP 200 with a DeliveryStreamARN, so a stream whose prefix contains an expression nothing will ever expand is created.
Why: objects land under a literal, unexpanded '!{partitionKeyFromQuery:...}' path instead of the partitioned one the client asked for, and the client's negative test for this configuration passes against the emulator only.
Fix: the CreateDeliveryStream handler's prefix-expression validation (the namespace-requires-dynamic-partitioning rule), the mirror of the enabled-side rule.
Traces: firehose__s3.query-partition-key-in-prefix-without-dynamic-partitioning-rejected. This is distinct from the already-open issue 20261127T120636Z-firehose-s3-3-net-new-causes-in-custom.md, which covers expression evaluation (!{firehose:random-string}, !{timestamp:DDD}, quoted literals), not the admission rule.

## Evidence
firehose__s3.query-partition-key-in-prefix-without-dynamic-partitioning-rejected:
AssertionError: the call was expected to be refused but returned {'DeliveryStreamARN': 'arn:aws:firehose:us-west-2:...:deliverystream/sim2real-xsvc-dpk-...', 'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/x-amz-json-1.1', ...}}}
Expected: ('InvalidArgumentException', 'Dynamic Partitioning Namespaces can only be part of a prefix expression when Dynamic Partitioning is enabled.'), followed by ResourceNotFoundException from DescribeDeliveryStream for that name.

## Steps to Reproduce
1. Create a bucket and a delivery role.
2. CreateDeliveryStream(DeliveryStreamType='DirectPut', ExtendedS3DestinationConfiguration={RoleARN, BucketARN, Prefix:'tenants/!{partitionKeyFromQuery:tenant}/', ErrorOutputPrefix:..., DynamicPartitioningConfiguration:{Enabled:false}}).
3. The emulator answers 200 and the stream is describable; AWS answers 400 InvalidArgumentException with the namespace rule and creates nothing.
