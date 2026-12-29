Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: firehose.update-destination-expression-prefix-without-error-prefix-rejected firehose.update-destination-gzip-applies-to-records-delivered-after-it firehose.put-record-batch-reports-encrypted-on-an-sse-stream-and-delivers-plaintext firehose.update-destination-append-only-on-iceberg-stream-rejected
Issue-Shape-Id: com.amazonaws.firehose#Firehose_20150804
Issue-Key: firehose.update-destination-expression-prefix-without-error-prefix-rejected|run#18|AssertionError|assert time.monotonic() < deadline, "stream never reached ACTIVE"
Issue-Key: firehose.update-destination-gzip-applies-to-records-delivered-after-it|run#14|AssertionError|assert time.monotonic() < deadline, "stream never reached ACTIVE"
Issue-Key: firehose.put-record-batch-reports-encrypted-on-an-sse-stream-and-delivers-plaintext|_wait_ready#11|AssertionError|raise AssertionError(f"stream {name!r} never reached ACTIVE with encryption "
Issue-Key: firehose.update-destination-append-only-on-iceberg-stream-rejected|_wait_active#12|AssertionError|raise AssertionError(f"stream {name!r} still {desc['DeliveryStreamStatus']!r}")
Issue-Finder-Service: com.amazonaws.firehose#Firehose_20150804
Issue-Trace-Services: com.amazonaws.firehose#Firehose_20150804
Issue-Commit: 0abba6cd2e86d8f3b9f5cf06b92835c41ae1f1f7

# firehose: delivery streams rest in CREATING and never settle — plain ExtendedS3, SSE-enabled, and Iceberg destinations (3 causes)

## Resolution: the Iceberg control-plane rule behind Cause 3 is FIXED; the three status causes are DECLINED as a per-run clock instant

What changed: `UpdateDestination` no longer moves an Apache Iceberg Tables destination's
`AppendOnly`. The setting is settled when the destination is created; an update of a
destination already delivering append-only that does not state `AppendOnly` as in force —
stating it `false` or leaving the member out alike — is refused with `InvalidArgumentException`
and "AppendOnly field cannot be disabled once set to true.", leaving the destination
configuration (its `BufferingHints` among it) and the stream's `VersionId` untouched, and
every other update is served and leaves the stored setting standing whatever it states. Pinned
by `tests/all/iceberg_append_only.rs`.

What did not change: the `CREATING` -> `ACTIVE` and `ENABLING` -> `ENABLED` spans. The emulator
already implements the documented contract — a create answers the stream `CREATING` (and the
SSE it asks for `ENABLING`), the settled state is owed by the CLOCK alone and reached by
repeated `DescribeDeliveryStream` reads with no other call
(`tests/all/created_stream_readiness_convergence.rs`), and the create-then-use sequence is
served once it has settled (`tests/all/created_stream_is_usable_once_settled.rs`). What differs
from the recording is only the INSTANT the asynchronous transition completes, a clock time AWS
itself varies per run and fixes nowhere in the model. Measured here: each of the four checks
admits exactly ONE `DescribeDeliveryStream`, issued immediately after the create returns — with
the span cut to 1 ms all four pass end to end (which is how the refusal above was checked
against the recording), at 250 ms, 500 ms and 3 s they fail on that first poll. A zero span is
not available: it would make the transient status and every state-dependent refusal of this
service unobservable.

> _Note: this issue was identified against the code base at commit `0abba6cd2e86d8f3b9f5cf06b92835c41ae1f1f7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDeliveryStream

## Description
Three net-new root causes, all in the firehose delivery-stream creation state machine: a created stream is left in a non-terminal state that never settles, so every client that follows the documented create-then-wait-for-ACTIVE contract blocks until its own timeout. None of these are covered by the open firehose issues (20261217T024104Z-firehose-updatedestination-and-untagdeliverystream-validation-accepts-refused-values.md and 20261222T205416Z-firehose-validationexception-constraint-report-is-ordered-and-worded.md both concern UpdateDestination validation wording/classification, which these checks never reach because they are blocked at the create-wait); 20261225T040215Z and 20261224T193120Z concern OpenSearch domain readiness, not Firehose stream status.

Cause 1 of 3 — an ExtendedS3 DirectPut stream rests at DeliveryStreamStatus "CREATING".
Failing checks: firehose.update-destination-expression-prefix-without-error-prefix-rejected, firehose.update-destination-gzip-applies-to-records-delivered-after-it.
AWS: Smithy doc for CreateDeliveryStream — "This is an asynchronous operation that immediately returns. The initial status of the Firehose stream is CREATING. After the Firehose stream is created, its status is ACTIVE and it now accepts data. If the Firehose stream creation fails, the status transitions to CREATING_FAILED." Smithy enum DeliveryStreamStatus = CREATING | CREATING_FAILED | DELETING | DELETING_FAILED | ACTIVE. A created stream therefore reaches one of the two terminal create outcomes, ACTIVE or CREATING_FAILED, within the creation window; CREATING is transient.
Emulator: CreateDeliveryStream is accepted (HTTP 200, a DeliveryStreamARN is returned), but DescribeDeliveryStream then reports DeliveryStreamDescription.DeliveryStreamStatus = "CREATING" on every poll for the entire wait budget (the checks poll every 2 s for up to 300 s) and never reports ACTIVE or CREATING_FAILED. The two configurations observed are a DirectPut stream with ExtendedS3DestinationConfiguration {Prefix "flat/", no ErrorOutputPrefix, BufferingHints 1 MB / 60 s} and one with {Prefix "landed/", ErrorOutputPrefix "failed/", CompressionFormat UNCOMPRESSED, BufferingHints 1 MB / 0 s}.
Why: every SDK/CloudFormation/CDK client waits for ACTIVE before putting records (AWS documents that data sent to a stream not in ACTIVE raises an exception), so such a client never proceeds and no failure is ever reported either — the resource is neither usable nor failed. It also hides the downstream behavior these checks exist for: the expression-Prefix-without-ErrorOutputPrefix refusal and the UNCOMPRESSED-to-GZIP switch are never exercised.
Fix: the CreateDeliveryStream handler and the delivery-stream status state machine in the firehose service state — a created stream must advance from CREATING to ACTIVE (or to CREATING_FAILED with a FailureDescription) rather than resting in CREATING.
Traces: firehose.update-destination-expression-prefix-without-error-prefix-rejected ("stream never reached ACTIVE"; the preceding assertion confirms the status seen was "CREATING"), firehose.update-destination-gzip-applies-to-records-delivered-after-it (same assertion, same status).

Cause 2 of 3 — a stream created with DeliveryStreamEncryptionConfigurationInput rests at CREATING with encryption stuck at ENABLING.
Failing check: firehose.put-record-batch-reports-encrypted-on-an-sse-stream-and-delivers-plaintext.
AWS: CreateDeliveryStream doc — "To create a Firehose stream with server-side encryption (SSE) enabled, include DeliveryStreamEncryptionConfigurationInput in your request"; the stream still settles to ACTIVE. Smithy enum DeliveryStreamEncryptionStatus = ENABLED | ENABLING | ENABLING_FAILED | DISABLED | DISABLING | DISABLING_FAILED, and DeliveryStreamEncryptionConfiguration.Status is documented as the status of the most recent enable/disable attempt — ENABLING is transient and settles to ENABLED or ENABLING_FAILED. For KeyType AWS_OWNED_CMK no KeyARN is reported.
Emulator: for a DirectPut/ExtendedS3 stream created with DeliveryStreamEncryptionConfigurationInput {KeyType: AWS_OWNED_CMK}, DescribeDeliveryStream rests at DeliveryStreamStatus "CREATING" with DeliveryStreamEncryptionConfiguration.Status "ENABLING" for the whole 300 s budget — neither the stream status nor the encryption status ever becomes terminal. Its plaintext twin, created in the same check without the encryption input, is also waited on and the run never gets that far.
Why: a client enabling SSE at create time can never learn whether encryption came up; it cannot put records (not ACTIVE) and cannot report a KMS failure (no ENABLING_FAILED, no FailureDescription). Downstream, PutRecordBatch's Encrypted flag on an SSE stream is never observable.
Fix: the CreateDeliveryStream handler's encryption path and the encryption-status state machine in the firehose service state — ENABLING must settle to ENABLED (KeyType echoed, no KeyARN for AWS_OWNED_CMK) alongside the stream reaching ACTIVE.
Traces: firehose.put-record-batch-reports-encrypted-on-an-sse-stream-and-delivers-plaintext — "stream 'sim2real-fhsse-on-<suffix>' never reached ACTIVE with encryption ENABLED: status 'CREATING', encryption 'ENABLING'" (the stream name and suffix are per-run values, not part of the requirement).

Cause 3 of 3 — an Iceberg-destination stream rests at DeliveryStreamStatus "CREATING".
Failing check: firehose.update-destination-append-only-on-iceberg-stream-rejected.
AWS: same CreateDeliveryStream contract (CREATING then ACTIVE, or CREATING_FAILED). Smithy IcebergDestinationConfiguration requires RoleARN, CatalogConfiguration and S3Configuration and accepts DestinationTableConfigurationList, BufferingHints and AppendOnly; a stream created with it settles to ACTIVE and DescribeDeliveryStream then reports Destinations[0].IcebergDestinationDescription with AppendOnly as created.
Emulator: CreateDeliveryStream with IcebergDestinationConfiguration {AppendOnly true or false, DestinationTableConfigurationList naming an existing Glue database/table, CatalogConfiguration.CatalogARN arn:aws:glue:<region>:<account>:catalog, BufferingHints 1 MB / 60 s, S3Configuration with ErrorOutputPrefix} is accepted, but DescribeDeliveryStream reports "CREATING" on every poll for the whole 300 s budget and never ACTIVE or CREATING_FAILED.
Why: an Iceberg sink can never be used or diagnosed. It also blocks the Iceberg control-plane rules the check covers: that UpdateDestination with IcebergDestinationUpdate clearing or omitting AppendOnly on a stream created with AppendOnly=true is refused with InvalidArgumentException / "AppendOnly field cannot be disabled once set to true." (fixed text, no variable parts), leaves VersionId and BufferingHints unchanged, and that an accepted update bumps VersionId by one.
Fix: the CreateDeliveryStream handler's Iceberg destination path and the delivery-stream status state machine in the firehose service state.
Traces: firehose.update-destination-append-only-on-iceberg-stream-rejected — "stream 'sim2real-fhapp-<suffix>' still 'CREATING'" (name/suffix are per-run values).

## Evidence
Suite run: firehose 213/218 (98%), 5 failed; 4 of those 5 are these causes (the 5th, opensearch-destination-without-domain-or-endpoint-rejected, is OWNED by an existing issue).

Expected (AWS, per CreateDeliveryStream documentation and the DeliveryStreamStatus / DeliveryStreamEncryptionStatus enums):
  DescribeDeliveryStream -> DeliveryStreamStatus "ACTIVE" (or terminal "CREATING_FAILED" with FailureDescription) a short time after a 200 CreateDeliveryStream;
  for a stream created with DeliveryStreamEncryptionConfigurationInput {KeyType: AWS_OWNED_CMK}: DeliveryStreamEncryptionConfiguration.Status "ENABLED", KeyType "AWS_OWNED_CMK", no KeyARN.

Actual (emulator):
  Cause 1 — ExtendedS3 DirectPut: status stays "CREATING" for 300 s of 2 s polls.
    firehose.update-destination-expression-prefix-without-error-prefix-rejected:
      AssertionError: stream never reached ACTIVE   (prior assert confirms status == "CREATING")
    firehose.update-destination-gzip-applies-to-records-delivered-after-it:
      AssertionError: stream never reached ACTIVE
  Cause 2 — SSE at create time:
    firehose.put-record-batch-reports-encrypted-on-an-sse-stream-and-delivers-plaintext:
      AssertionError: stream 'sim2real-fhsse-on-dc95657e2c1a' never reached ACTIVE with encryption ENABLED: status 'CREATING', encryption 'ENABLING'
  Cause 3 — Iceberg destination:
    firehose.update-destination-append-only-on-iceberg-stream-rejected:
      AssertionError: stream 'sim2real-fhapp-68941c206293' still 'CREATING'

(The stream names and hex suffixes above are per-run generated values; the requirement is the status transition, not the name.)

## Steps to Reproduce
Cause 1:
1. s3.create_bucket; iam.create_role trusting firehose.amazonaws.com with an inline s3:PutObject policy for that bucket.
2. firehose.create_delivery_stream(DeliveryStreamName=<name>, DeliveryStreamType="DirectPut", ExtendedS3DestinationConfiguration={RoleARN, BucketARN, Prefix: "flat/", BufferingHints: {SizeInMBs: 1, IntervalInSeconds: 60}}) -> 200.
3. Poll firehose.describe_delivery_stream(DeliveryStreamName=<name>) every 2 s. Observed: DeliveryStreamStatus "CREATING" indefinitely. Expected: "ACTIVE" (or terminal "CREATING_FAILED").
   The same happens with {Prefix: "landed/", ErrorOutputPrefix: "failed/", CompressionFormat: "UNCOMPRESSED", BufferingHints: {SizeInMBs: 1, IntervalInSeconds: 0}}.

Cause 2:
1. Same bucket and role.
2. firehose.create_delivery_stream(..., ExtendedS3DestinationConfiguration={...}, DeliveryStreamEncryptionConfigurationInput={"KeyType": "AWS_OWNED_CMK"}) -> 200.
3. Poll describe_delivery_stream. Observed: DeliveryStreamStatus "CREATING" and DeliveryStreamEncryptionConfiguration.Status "ENABLING" indefinitely. Expected: "ACTIVE" with encryption Status "ENABLED" and KeyType "AWS_OWNED_CMK".
4. Then PutRecordBatch on that stream should report Encrypted=true (and false on a stream created without the encryption input) — unreachable today.

Cause 3:
1. s3.create_bucket; iam.create_role trusting firehose.amazonaws.com with s3 + glue (GetDatabase/GetTable/UpdateTable) permissions.
2. glue.create_database + glue.create_table with OpenTableFormatInput={"IcebergInput": {"MetadataOperation": "CREATE", "Version": "2"}}.
3. firehose.create_delivery_stream(DeliveryStreamType="DirectPut", IcebergDestinationConfiguration={RoleARN, AppendOnly: true, DestinationTableConfigurationList: [{DestinationDatabaseName, DestinationTableName}], CatalogConfiguration: {CatalogARN: "arn:aws:glue:<region>:<account>:catalog"}, BufferingHints: {SizeInMBs: 1, IntervalInSeconds: 60}, S3Configuration: {RoleARN, BucketARN, ErrorOutputPrefix: "errors/"}}) -> 200.
4. Poll describe_delivery_stream. Observed: DeliveryStreamStatus "CREATING" indefinitely. Expected: "ACTIVE" with Destinations[0].IcebergDestinationDescription.AppendOnly == true.
5. Once ACTIVE, UpdateDestination with IcebergDestinationUpdate={"AppendOnly": false} (and one omitting AppendOnly) must be refused with InvalidArgumentException / "AppendOnly field cannot be disabled once set to true." leaving VersionId and BufferingHints unchanged.
