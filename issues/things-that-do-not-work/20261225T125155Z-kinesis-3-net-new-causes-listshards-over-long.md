Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kinesis.list-shards-next-token-length-bounds-rejected kinesis.shard-count-beside-warm-throughput-and-all-beside-named-metrics-rejected kinesis.stream-arn-from-other-region-endpoint-and-unresolvable-key-ids-rejected
Issue-Shape-Id: com.amazonaws.kinesis#Kinesis_20131202
Issue-Key: kinesis.list-shards-next-token-length-bounds-rejected|run#10|AssertionError|assert got == want, f"a {_TOKEN_MAX + 1}-character token gave {_short(got)!r}"
Issue-Key: kinesis.shard-count-beside-warm-throughput-and-all-beside-named-metrics-rejected|_refusal#15|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: kinesis.stream-arn-from-other-region-endpoint-and-unresolvable-key-ids-rejected|run#30|AssertionError|assert got == ("KMSNotFoundException", f"Invalid arn {other}"), (
Issue-Finder-Service: com.amazonaws.kinesis#Kinesis_20131202
Issue-Trace-Services: com.amazonaws.kinesis#Kinesis_20131202
Issue-Commit: 3274328010d5b8814b98fc8cde0f7d7e3ad8e046

# kinesis: 3 net-new causes — ListShards' over-long NextToken message drops the offending value, EnableEnhancedMonitoring accepts ALL beside a named metric, and StartStreamEncryption's cross-Region key refusal is worded as a missing key

> _Note: this issue was identified against the code base at commit `3274328010d5b8814b98fc8cde0f7d7e3ad8e046`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
EnableEnhancedMonitoring

## Description
Three independent net-new divergences in the kinesis crate, all on refusal paths. None is covered by an open issue: the closest neighbours (20261204T054031Z-kinesis-2-net-new-causes-the-over-50.md on AddTagsToStream's over-50-tags refusal, 20261209T131202Z-kinesis-5-net-new-causes-getrecords-never-throttles.md on GetRecords/PutRecords limits, 20261103T071946Z-kinesis-4-net-new-root-causes-listchannels-misclassifies.md on ListChannels' NextToken classification) concern other operations and other members.

Cause 1 of 3: ListShards' over-length NextToken ValidationException message omits the rejected value.
AWS: Smithy: ListShards.NextToken targets NextToken with @length min 1, max 1048576. A value past that bound is caught by the service's front-end validator, which answers HTTP 400 ValidationException with the standard one-error sentence: fixed text "1 validation error detected: Value '" + the value as sent + "' at 'nextToken' failed to satisfy constraint: Member must have length less than or equal to " + the modelled maximum. The variable parts are the request's NextToken value and the member's modelled max (1048576); the rest is fixed. (The companion empty-token case, "...Value '' at 'nextToken' failed to satisfy constraint: Member must have length greater than or equal to 1", follows the same template with the min bound.)
Emulator: the code and status are right, but the message is "1 validation error detected: Value at 'nextToken' failed to satisfy constraint: Member must have length less than or equal to 1048576" — the "Value '<value>' " clause is missing entirely, so the message is 133 characters where AWS's is the value's length plus the fixed text.
Why: clients and test fixtures that parse the constraint sentence to recover which value was rejected (AWS's sentence always echoes it, and tooling that aggregates "N validation errors detected" splits on the quoted value) see a sentence that does not match AWS's template, so a string/regex assertion on the refusal fails and the offending input cannot be identified from the error alone.
Fix: the shared validation-error serializer behind ListShards' input validation — the constraint-violation formatter must interpolate the offending value into the "Value '...' at '<member>'" clause for length violations, not only the member name.
Traces: kinesis.list-shards-next-token-length-bounds-rejected.

Cause 2 of 3: EnableEnhancedMonitoring accepts ShardLevelMetrics containing ALL together with a named metric, and silently expands it.
AWS: Smithy: EnableEnhancedMonitoring.ShardLevelMetrics is a required MetricsNameList (@length min 1, max 7) whose documentation states the value "ALL" enables every metric; the operation models InvalidArgumentException. AWS refuses a list that mixes ALL with any named metric: HTTP 400 InvalidArgumentException with the message "Metric list cannot have ALL with other metric names." (entirely fixed text — no request values appear in it), and the stream's monitoring is left untouched.
Emulator: the request ShardLevelMetrics=["ALL","IncomingBytes"] is accepted with HTTP 200 and ALL is expanded, returning DesiredShardLevelMetrics = [IncomingBytes, IncomingRecords, IteratorAgeMilliseconds, OutgoingBytes, OutgoingRecords, ReadProvisionedThroughputExceeded, WriteProvisionedThroughputExceeded]. No refusal is raised and the stream's enhanced monitoring is mutated.
Why: a client whose code depends on AWS rejecting the ambiguous mix gets a state change instead of an error — every shard-level metric is enabled (a real billing and CloudWatch-volume consequence) where AWS would have enabled nothing, and error-handling paths that exist only for this refusal never execute.
Fix: EnableEnhancedMonitoring's input validation in the operation's handler — reject a metric list that contains ALL alongside any other member before any state mutation.
Traces: kinesis.shard-count-beside-warm-throughput-and-all-beside-named-metrics-rejected (the sibling CreateStream ShardCount-with-WarmThroughputMiBps refusal in the same check already matches AWS; only the EnableEnhancedMonitoring leg diverges).

Cause 3 of 3: StartStreamEncryption's refusal of a KMS key ARN from another Region is worded as a nonexistent key.
AWS: Smithy: StartStreamEncryption.KeyId is required (@length 1..2048) and the operation models KMSNotFoundException. When KeyId is a syntactically valid key ARN whose Region is not the endpoint's, AWS answers HTTP 400 KMSNotFoundException with the message "Invalid arn " + the Region parsed out of the supplied key ARN — the fixed text is "Invalid arn " and the one variable part is that ARN's Region field (not the endpoint's Region, not the ARN itself). The neighbouring unresolvable-key-id form AWS emits on the same operation, "Invalid keyId '<keyId as sent>'" for an alias name missing the alias/ prefix, is already matched by the emulator.
Emulator: the error code and status are right, but the message is "Key '<the full key ARN as sent>' does not exist" — a different template, with the whole ARN as its variable part and "does not exist" wording AWS does not use for this class.
Why: a client cannot distinguish "the key ARN names another Region" (a request-construction bug the caller fixes by re-targeting the endpoint or the key) from "the key is gone", because the emulator collapses both onto the missing-key wording; message-matching retry/diagnostic logic written against AWS's "Invalid arn <region>" never fires.
Fix: StartStreamEncryption's KeyId resolution in the operation's handler — when the supplied key ARN's Region differs from the serving Region, raise KMSNotFoundException with the "Invalid arn <arn-region>" message instead of falling through to the generic key-not-found message.
Traces: kinesis.stream-arn-from-other-region-endpoint-and-unresolvable-key-ids-rejected.

## Evidence
Cause 1 — kinesis.list-shards-next-token-length-bounds-rejected, ListShards with NextToken of 1048577 characters:
  expected: ('ValidationException', "1 validation error detected: Value '<the 1048577-character token>' at 'nextToken' failed to satisfy constraint: Member must have length less than or equal to 1048576")
  actual:   ('ValidationException', "1 validation error detected: Value at 'nextToken' failed to satisfy constraint: Member must have length less than or equal to 1048576")  [message length 133]
  AssertionError: a 1048577-character token gave ('ValidationException', 133, "1 validation error detected: Value at 'nextToken' failed to satisfy constraint: Member must have length less than or equal to 1048576", ...)

Cause 2 — kinesis.shard-count-beside-warm-throughput-and-all-beside-named-metrics-rejected, EnableEnhancedMonitoring(StreamName=<stream>, ShardLevelMetrics=["ALL","IncomingBytes"]):
  expected: ('InvalidArgumentException', 'Metric list cannot have ALL with other metric names.') and monitoring unchanged
  actual:   HTTP 200 with CurrentShardLevelMetrics [] and DesiredShardLevelMetrics ['IncomingBytes','IncomingRecords','IteratorAgeMilliseconds','OutgoingBytes','OutgoingRecords','ReadProvisionedThroughputExceeded','WriteProvisionedThroughputExceeded']
  AssertionError: expected a refusal, but the call succeeded: {'StreamName': ..., 'DesiredShardLevelMetrics': [...all seven...], ...}

Cause 3 — kinesis.stream-arn-from-other-region-endpoint-and-unresolvable-key-ids-rejected, StartStreamEncryption(StreamName=<stream>, EncryptionType='KMS', KeyId='arn:aws:kms:<other-region>:<account>:key/<uuid>') at the stream's home endpoint:
  expected: ('KMSNotFoundException', 'Invalid arn <other-region>')
  actual:   ('KMSNotFoundException', "Key '<the key ARN as sent>' does not exist")
  AssertionError: StartStreamEncryption with a key ARN in another Region answered ('KMSNotFoundException', "Key 'arn:aws:kms:us-east-1:...:key/...' does not exist")
(Account ids, stream names, key uuids, Regions and timestamps above are this run's values filling the templates; only the fixed text and the named variable parts are the requirement.)

## Steps to Reproduce
Cause 1: create a PROVISIONED stream with 2 shards and wait for ACTIVE. Call ListShards with NextToken set to 1048577 'T' characters. Expect ValidationException whose message is "1 validation error detected: Value '<that token>' at 'nextToken' failed to satisfy constraint: Member must have length less than or equal to 1048576"; the emulator returns the same code with the "Value '<token>' " clause omitted. (With parameter validation disabled client-side, NextToken="" must likewise report "Value '' at 'nextToken' ... greater than or equal to 1".)

Cause 2: create a stream with ShardCount=1 and wait for ACTIVE (DescribeStreamSummary reports no shard-level metrics). Call EnableEnhancedMonitoring(StreamName=<stream>, ShardLevelMetrics=["ALL","IncomingBytes"]). Expect InvalidArgumentException 'Metric list cannot have ALL with other metric names.' and DescribeStreamSummary still reporting no metrics; the emulator returns 200 and enables all seven metrics.

Cause 3: create a KMS key and a stream with ShardCount=1, wait for ACTIVE. Call StartStreamEncryption(StreamName=<stream>, EncryptionType='KMS', KeyId='arn:aws:kms:<a-Region-other-than-the-endpoint-s>:<account>:key/<random uuid>'). Expect KMSNotFoundException 'Invalid arn <that ARN's Region>'; the emulator answers KMSNotFoundException "Key '<arn>' does not exist". The sibling KeyId='aws/kinesis' case must answer KMSNotFoundException "Invalid keyId 'aws/kinesis'" (already correct).
