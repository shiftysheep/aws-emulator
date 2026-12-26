Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kinesis.list-channels-next-token-length-bounds-rejected kinesis.create-channel-log-group-name-over-512-characters-rejected kinesis.create-channel-tags-over-50-entries-rejected kinesis.put-record-megabyte-burst-throttled-and-refused-record-absent kinesis.shard-count-beside-warm-throughput-and-all-beside-named-metrics-rejected kinesis.stream-arn-from-other-region-endpoint-and-unresolvable-key-ids-rejected kinesis.stream-policy-statement-validation-rejected kinesis.subscribe-to-shard-at-timestamp-without-timestamp-rejected
Issue-Shape-Id: com.amazonaws.kinesis#Kinesis_20131202
Issue-Key: kinesis.list-channels-next-token-length-bounds-rejected|run#8|AssertionError|assert message == expected_over, (
Issue-Key: kinesis.create-channel-log-group-name-over-512-characters-rejected|run#17|AssertionError|assert (code, message) == ("ValidationException", expected), (
Issue-Key: kinesis.create-channel-tags-over-50-entries-rejected|run#11|AssertionError|assert (code, message) == ("ValidationException", expected), (
Issue-Key: kinesis.put-record-megabyte-burst-throttled-and-refused-record-absent|run#12|AssertionError|assert refusal is not None, (
Issue-Key: kinesis.shard-count-beside-warm-throughput-and-all-beside-named-metrics-rejected|_refusal#5|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: kinesis.stream-arn-from-other-region-endpoint-and-unresolvable-key-ids-rejected|run#24|AssertionError|assert got == ("InvalidArgumentException", mismatch), (
Issue-Key: kinesis.stream-policy-statement-validation-rejected|_refusal#16|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: kinesis.subscribe-to-shard-at-timestamp-without-timestamp-rejected|run#19|AssertionError|assert refusal == want, f"AT_TIMESTAMP with no Timestamp answered {refusal!r}, expected {want!r}"
Issue-Finder-Service: com.amazonaws.kinesis#Kinesis_20131202
Issue-Trace-Services: com.amazonaws.kinesis#Kinesis_20131202
Issue-Commit: 7555e8e8d74db4ce09ac6ebbdc10e94411ce8d0e

# kinesis: 6 causes — PutResourcePolicy validates nothing, PutRecord never throttles on per-shard write throughput, ShardCount beside WarmThroughputMiBps is accepted, a foreign-region stream ARN reads as not-found, and two refusal messages diverge (ValidationException echoes the rejected value, SubscribeToShard AT_TIMESTAMP)

> _Note: this issue was identified against the code base at commit `7555e8e8d74db4ce09ac6ebbdc10e94411ce8d0e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutResourcePolicy

## Description
Six net-new root causes on the kinesis control and data plane, all in the kinesis service, all grounded in failing behavioral checks. None is covered by an open issue: 20261209T131202Z-kinesis-5-net-new-causes-getrecords-never-throttles.md covers GetRecords throttling and PutRecords sizing (not PutRecord's per-shard write throughput); 20261202T123100Z-kinesis/cloudformation-5-net-new-causes covers AWS::Kinesis::ResourcePolicy through CloudFormation, not the PutResourcePolicy document validator; 20261217T010516Z-iam-kinesis-kinesis-getresourcepolicy-returns-a-one-element-principal-aws.md covers how a STORED policy is read back, not which documents are refused.

Cause 1 of 6: a ValidationException echoes the rejected member's value where AWS omits it.
AWS: for these members AWS's constraint message carries no value at all — it reads "1 validation error detected: Value at '<jsonPath>' failed to satisfy constraint: Member must have length less than or equal to <max>" (and "...greater than or equal to <min>" for the minimum). The fixed text is everything but <jsonPath> and the bound; <jsonPath> is the member's wire path and the bound comes from the model (Smithy: ListQueues/ListChannels NextToken @length 1..1048576; CreateStream.Tags and CreateChannel.Tags @length 1..200; LoggingConfiguration.CloudWatchLogs.logGroupName @length ..512). A NextToken refusal in particular never echoes the token.
Emulator: it renders "Value '<the entire rejected value>' at '<jsonPath>' failed to satisfy constraint: ..." — a 1,048,577-character token produces a 1,048,713-character message, a 513-character log group name is echoed in full, and a 201-entry tag map is echoed as a rendered "{fill-001=v1, fill-002=v2, ...}" map.
Why: a client logging or asserting on the error message gets a megabyte of echoed input instead of AWS's short sentence, and pagination tokens (which may carry opaque state) are reflected back to the caller.
Fix: the request-constraint error renderer shared by the kinesis operations — it must suppress the value for these members rather than interpolate it.
Traces: kinesis.list-channels-next-token-length-bounds-rejected, kinesis.create-channel-log-group-name-over-512-characters-rejected, kinesis.create-channel-tags-over-50-entries-rejected.

Cause 2 of 6: PutRecord never throttles past a shard's write throughput.
AWS: a single shard accepts 1 MiB/s (or 1,000 records/s) of writes; back-to-back ~1 MiB PutRecord calls to one shard are refused with ProvisionedThroughputExceededException once that rate is exceeded, and a refused PutRecord stores nothing (the record is absent from the shard afterwards). Recorded behavior: the burst is refused well before 24 calls.
Emulator: 24 consecutive one-MiB PutRecord calls to a single shard were ALL accepted; no ProvisionedThroughputExceededException is ever raised.
Why: a producer that is written to back off and re-drive on ProvisionedThroughputExceededException never exercises that path, and capacity planning against the emulator sees unlimited per-shard write throughput.
Fix: the per-shard write rate limiter in the PutRecord handler (the same limiter PutRecords must share).
Traces: kinesis.put-record-megabyte-burst-throttled-and-refused-record-absent.

Cause 3 of 6: CreateStream accepts ShardCount together with WarmThroughputMiBps.
AWS: ShardCount and WarmThroughputMiBps are mutually exclusive (Smithy: both optional on CreateStreamInput; WarmThroughputMiBps doc — "The target warm throughput in MB/s that the stream should be scaled to handle"). Sending both is refused InvalidArgumentException with the fixed message "Either 'warmThroughputMiBps' or 'shardCount' can be set but not both", and no stream is created.
Emulator: the call returns HTTP 200 with an empty body and the stream is created, so a request AWS refuses outright leaves a resource behind.
Fix: CreateStream's input validation.
Traces: kinesis.shard-count-beside-warm-throughput-and-all-beside-named-metrics-rejected.

Cause 4 of 6: a stream ARN whose region is not the endpoint's region reads as not-found instead of a region mismatch.
AWS: when an operation that takes a resource ARN (PutResourcePolicy, RegisterStreamConsumer, …) is called at an endpoint in region A with an ARN naming region B, the request is refused InvalidArgumentException with "The region specified in the ARN '<the ARN as sent>' does not match the endpoint region" — fixed text apart from the ARN copied from the request. The ARN's region is compared to the endpoint's BEFORE the resource is looked up.
Emulator: the ARN is looked up in the endpoint's own region, finds nothing, and the call is refused ResourceNotFoundException with "Stream <name> under account <account-id> not found."
Why: a caller that mis-targets a region is told the stream does not exist and may recreate it, instead of being told its ARN and endpoint disagree; and the verdict class changes from invalid-argument to resource-not-found.
Fix: the ARN parsing/region check shared by the ARN-taking handlers, ahead of the resource lookup.
Traces: kinesis.stream-arn-from-other-region-endpoint-and-unresolvable-key-ids-rejected.

Cause 5 of 6: PutResourcePolicy performs no validation of the policy document.
AWS: Smithy PutResourcePolicy declares InvalidArgumentException and ValidationException. AWS parses and validates the document and refuses InvalidArgumentException with a "Policy validation error: …" message, namely: "Policy validation error: Missing required field <Version|Effect|Action|Principal|Resource>"; "Policy validation error: Missing required field Action cannot be empty!"; "Policy validation error: Could not parse the policy: Statement is empty!"; "Policy validation error: Has prohibited field NotAction"; "Policy validation error: The policy must contain a valid version string" (for an unknown Version); and, for a statement-level fault, "Policy validation error: Resource policy contains invalid statement at line 1, column <column>: <fault>" where <column> is the 1-based offset of the first statement's opening brace in the document as sent and <fault> is one of "The resource policy's resource must be the same as the resource ARN.", "The resource policy cannot contain invalid actions: [<action list>]." (for wildcard actions such as kinesis:*, kinesis:Get*, *) or "Action field includes AWS services that are inconsistent with specified vendor" (for a foreign-service action such as logs:PutLogEvents). All of these leave GetResourcePolicy answering "{}".
Emulator: every one of those fourteen documents is ACCEPTED with HTTP 200 and an empty body; nothing is refused.
Why: this is an authorization document. The emulator stores policies AWS would never accept — resource-wildcard statements, bare "*" actions, cross-service actions, statements with no Principal or no Effect — so a caller testing its least-privilege policy authoring against the emulator gets a false pass on documents real AWS rejects.
Fix: a policy-document validator invoked by the PutResourcePolicy handler before the policy is stored.
Traces: kinesis.stream-policy-statement-validation-rejected.

Cause 6 of 6: SubscribeToShard's AT_TIMESTAMP-without-Timestamp refusal is re-worded.
AWS: Smithy SubscribeToShard.StartingPosition is required and declares InvalidArgumentException. AT_TIMESTAMP with no Timestamp is refused InvalidArgumentException with the fixed message "Must specify timestampInMillis parameter for iterator of type AT_TIMESTAMP. Current request has no timestamp parameter."
Emulator: InvalidArgumentException with the emulator-authored "StartingPosition.Timestamp is required with the AT_TIMESTAMP shard iterator type".
Fix: SubscribeToShard's StartingPosition validation (the message should match the wording GetShardIterator uses for the same fault).
Traces: kinesis.subscribe-to-shard-at-timestamp-without-timestamp-rejected.

## Evidence
Cause 1 — ListChannels(NextToken='A'*1048577): expected "1 validation error detected: Value at 'nextToken' failed to satisfy constraint: Member must have length less than or equal to 1048576"; got a 1,048,713-character message "1 validation error detected: Value 'AAAA…AAAA' at 'nextToken' failed to satisfy constraint: Member must have length less than or equal to 1048576". CreateChannel with a 513-character LogGroupName: expected "1 validation error detected: Value at 'loggingConfiguration.cloudWatchLogs.logGroupName' failed to satisfy constraint: Member must have length less than or equal to 512"; got the same sentence with the whole 513-character name interpolated as "Value '/sim2real/kch-log-…ggggg…'". CreateChannel with 201 tags: expected "1 validation error detected: Value at 'tags' failed to satisfy constraint: Member must have length less than or equal to 200"; got "Value '{fill-001=v1, fill-002=v2, … fill-109=…" with the whole map rendered.
Cause 2 — "24 back-to-back one-MiB PutRecord calls to one shard were all accepted; expected ProvisionedThroughputExceededException past the shard's write throughput".
Cause 3 — CreateStream(StreamName=…, ShardCount=1, WarmThroughputMiBps=100) answered HTTP 200 ({'ResponseMetadata': {'HTTPStatusCode': 200, …, 'content-length': '0'}}) and created the stream; expected ('InvalidArgumentException', "Either 'warmThroughputMiBps' or 'shardCount' can be set but not both") and no stream.
Cause 4 — PutResourcePolicy(ResourceARN=<ARN in region A>) issued at region B's endpoint answered ('ResourceNotFoundException', 'Stream sim2real-farregion-66123bf8e983 under account 000000000000 not found.'); expected ('InvalidArgumentException', "The region specified in the ARN '<arn>' does not match the endpoint region").
Cause 5 — all fourteen malformed policy documents (resource-star, action-kinesis-star, action-kinesis-get-star, action-star, action-logs, no-version, version-unknown, no-resource, not-action, no-principal, statement-empty, no-effect, no-action, action-empty) were accepted: "expected a refusal, but the call succeeded: {'ResponseMetadata': {'HTTPStatusCode': 200, …, 'content-length': '0'}}". Expected each as InvalidArgumentException with its own "Policy validation error: …" message and GetResourcePolicy still answering '{}'.
Cause 6 — SubscribeToShard with StartingPosition {'Type': 'AT_TIMESTAMP'} and no Timestamp answered ('InvalidArgumentException', 'StartingPosition.Timestamp is required with the AT_TIMESTAMP shard iterator type'); expected ('InvalidArgumentException', 'Must specify timestampInMillis parameter for iterator of type AT_TIMESTAMP. Current request has no timestamp parameter.').

## Steps to Reproduce
1. Cause 1: ListChannels(NextToken='A'*1048577) and ListChannels(NextToken='') ; CreateChannel with LoggingConfiguration.CloudWatchLogs.LogGroupName of 513 characters; CreateChannel with 201 tags. Read Error.Message and check whether the rejected value is echoed.
2. Cause 2: CreateStream with ShardCount=1, wait ACTIVE, then issue ~24 back-to-back PutRecord calls of (1 MiB − 64) bytes to the same partition key/shard with retries disabled; expect ProvisionedThroughputExceededException and the refused record absent from the shard.
3. Cause 3: CreateStream(StreamName=…, ShardCount=1, WarmThroughputMiBps=100); then ListStreams to confirm whether a stream was created.
4. Cause 4: create a stream in region A; call PutResourcePolicy and RegisterStreamConsumer with that stream ARN against a client pinned to region B's endpoint.
5. Cause 5: create a stream, then PutResourcePolicy with each malformed document above (missing Version / Effect / Action / Principal / Resource, empty Statement, empty Action list, NotAction, Version '2012-10-18', Resource '*', Action ['kinesis:*'], ['kinesis:Get*'], ['*'], ['logs:PutLogEvents']); then GetResourcePolicy.
6. Cause 6: RegisterStreamConsumer, then SubscribeToShard with StartingPosition {'Type': 'AT_TIMESTAMP'} and no Timestamp.
