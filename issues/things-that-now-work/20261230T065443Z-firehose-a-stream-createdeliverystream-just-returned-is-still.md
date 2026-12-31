Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: firehose.put-record-batch-reports-encrypted-on-an-sse-stream-and-delivers-plaintext firehose.update-destination-append-only-on-iceberg-stream-rejected firehose.update-destination-expression-prefix-without-error-prefix-rejected firehose.update-destination-gzip-applies-to-records-delivered-after-it
Issue-Shape-Id: com.amazonaws.firehose#Firehose_20150804
Issue-Key: firehose.put-record-batch-reports-encrypted-on-an-sse-stream-and-delivers-plaintext|_wait_ready#11|AssertionError|raise AssertionError(f"stream {name!r} never reached ACTIVE with encryption "
Issue-Key: firehose.update-destination-append-only-on-iceberg-stream-rejected|_wait_active#12|AssertionError|raise AssertionError(f"stream {name!r} still {desc['DeliveryStreamStatus']!r}")
Issue-Key: firehose.update-destination-expression-prefix-without-error-prefix-rejected|run#18|AssertionError|assert time.monotonic() < deadline, "stream never reached ACTIVE"
Issue-Key: firehose.update-destination-gzip-applies-to-records-delivered-after-it|run#14|AssertionError|assert time.monotonic() < deadline, "stream never reached ACTIVE"
Issue-Finder-Service: com.amazonaws.firehose#Firehose_20150804
Issue-Trace-Services: com.amazonaws.firehose#Firehose_20150804
Issue-Commit: e9ef40a8eae49f50eb096261ab2e2a606730f60f

# firehose: a stream CreateDeliveryStream just returned is still CREATING (and SSE still ENABLING) on every DescribeDeliveryStream inside a fixed wall-clock span, so four scenarios never observe ACTIVE

> _Note: this issue was identified against the code base at commit `e9ef40a8eae49f50eb096261ab2e2a606730f60f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDeliveryStream

## Description
Context, stated up front: this cause was previously filed and then closed WITHOUT a behaviour change as issues/things-that-now-work/20261223T020840Z-firehose-a-just-created-delivery-stream-is-still.md ('the single cause is DECLINED as a per-run clock time'). The same four behavioral checks still fail in this replay, so the divergence is live and is re-filed here; a resolved issue does not cover a failing check. It is NOT a REOPENS of a refusal: nothing was refused, every call answered HTTP 200 and the divergence is the reported DeliveryStreamStatus / DeliveryStreamEncryptionConfiguration.Status VALUE and the readiness it denies. The open firehose issues 20261228T232414Z-firehose-2-net-new-causes-the-tag-key.md and 20261229T074721Z-firehose-2-net-new-causes-in-input-constraint.md concern refusal wording and do not cover this.

Cause 1 of 1: CreateDeliveryStream puts the new stream in a CREATING span whose end is owed to WALL-CLOCK time alone, so the first (and every subsequent in-span) DescribeDeliveryStream a client issues after the create returns reports DeliveryStreamStatus 'CREATING' — and, when the create carried DeliveryStreamEncryptionConfigurationInput, DeliveryStreamEncryptionConfiguration.Status 'ENABLING'. A client whose readiness poll is shorter than that span never observes ACTIVE, so none of the behaviour the four scenarios exist to exercise is ever reached. Failing check ids for this cause: firehose.put-record-batch-reports-encrypted-on-an-sse-stream-and-delivers-plaintext, firehose.update-destination-append-only-on-iceberg-stream-rejected, firehose.update-destination-expression-prefix-without-error-prefix-rejected, firehose.update-destination-gzip-applies-to-records-delivered-after-it.

AWS: Smithy CreateDeliveryStream documentation — 'This is an asynchronous operation that immediately returns. The initial status of the Firehose stream is CREATING. After the Firehose stream is created, its status is ACTIVE and it now accepts data. If the Firehose stream creation fails, the status transitions to CREATING_FAILED. Attempts to send data to a delivery stream that is not in the ACTIVE state cause an exception. To check the state of a Firehose stream, use DescribeDeliveryStream.' For SSE asked for at create: 'To create a Firehose stream with server-side encryption (SSE) enabled, include DeliveryStreamEncryptionConfigurationInput in your request', and the encryption status is documented to pass through ENABLING and then to ENABLED. The model fixes NO span for either transition, so the requirement AWS states is only that a created stream becomes ACTIVE (and its encryption ENABLED) and is then usable by the client that created it; the duration is recorded behavior only, and no recorded timestamp is part of the requirement.

Emulator: the CREATING -> ACTIVE transition (and the ENABLING -> ENABLED transition that rides along with it for SSE requested at create) is scheduled a fixed wall-clock span after the create and applied only lazily on a later call, so readiness is tied to elapsed real time rather than to the caller's next control-plane call. Within that span every DescribeDeliveryStream answers 200 with DeliveryStreamStatus 'CREATING' (encryption 'ENABLING'), which is what all four replays observed on their readiness poll — including a poll that had no time to elapse at all.

Why: a client that does the documented create-then-use sequence (create, poll DescribeDeliveryStream, then UpdateDestination / PutRecord / PutRecordBatch) is told the stream is not usable, and because PutRecord/PutRecordBatch against a non-ACTIVE stream are documented to fault, the whole sequence AWS supports does not complete. The loss is not a single status field: every assertion behind the readiness gate — the UpdateDestination expression-Prefix-without-ErrorOutputPrefix refusal, Iceberg AppendOnly immutability, PutRecordBatch's Encrypted flag on an SSE stream, and the UNCOMPRESSED->GZIP switch taking effect for later records — is never exercised at all.

Fix: the delivery-stream state machine behind CreateDeliveryStream — the operation's state (services/service-com-amazonaws-firehose-firehose-20150804/src/state.rs, the clock-owed Activate transition and its TRANSITION_DELAY) and its handler (src/ops/create_delivery_stream.rs). Settle the owed Activate transition (status ACTIVE plus the encryption status that settles with it) so that a stream a client created is ACTIVE by the client's next control-plane call, instead of gating observable readiness on elapsed real time.

Traces: the four failing check ids listed above are examples of this one cause; file and line citations only, no recorded name, id or timestamp is part of the requirement.

Note, not claimed as a cause here because this replay never reached it: the prior resolution records a residual behind this gate — UpdateDestination merging IcebergDestinationUpdate$AppendOnly where AWS refuses it. It becomes observable only once cause 1 is fixed, so firehose.update-destination-append-only-on-iceberg-stream-rejected should be re-replayed after the fix and the residual filed separately if it then diverges.

## Evidence
Expected (AWS, per the CreateDeliveryStream documentation): after CreateDeliveryStream returns, a client's DescribeDeliveryStream poll observes DeliveryStreamStatus 'ACTIVE' — and, when the create carried DeliveryStreamEncryptionConfigurationInput, DeliveryStreamEncryptionConfiguration.Status 'ENABLED' with KeyType 'AWS_OWNED_CMK' — in time for the caller to go on and use the stream; UpdateDestination, PutRecord and PutRecordBatch then succeed.

Actual (emulator, HTTP 200 throughout; no error code or message diverges): the DescribeDeliveryStream reads a client makes inside the creation span report DeliveryStreamStatus 'CREATING' and, with SSE asked for at create, DeliveryStreamEncryptionConfiguration.Status 'ENABLING'. Replay assertions (stream names are per-run values, not part of the requirement):
- firehose.put-record-batch-reports-encrypted-on-an-sse-stream-and-delivers-plaintext: AssertionError: stream '<name>' never reached ACTIVE with encryption ENABLED: status 'CREATING', encryption 'ENABLING'
- firehose.update-destination-append-only-on-iceberg-stream-rejected: AssertionError: stream '<name>' still 'CREATING'
- firehose.update-destination-expression-prefix-without-error-prefix-rejected: AssertionError: stream never reached ACTIVE
- firehose.update-destination-gzip-applies-to-records-delivered-after-it: AssertionError: stream never reached ACTIVE
No check saw CREATING_FAILED or ENABLING_FAILED (each wait tests for those and reports them separately), so the stream is not failing creation — it is merely not settled when the client reads it.

## Steps to Reproduce
1. Create an S3 bucket and an IAM role that trusts firehose.amazonaws.com and may write to it.
2. Call CreateDeliveryStream with DeliveryStreamType=DirectPut and an ExtendedS3DestinationConfiguration (Prefix 'flat/', BufferingHints SizeInMBs 1 / IntervalInSeconds 60) naming that bucket and role.
3. As soon as the create returns, call DescribeDeliveryStream for that name: the emulator reports DeliveryStreamStatus 'CREATING' and keeps reporting it for the whole fixed span; AWS answers a client's poll with the stream ACTIVE and usable.
4. Repeat step 2 with DeliveryStreamEncryptionConfigurationInput={'KeyType':'AWS_OWNED_CMK'}: DescribeDeliveryStream reports DeliveryStreamEncryptionConfiguration.Status 'ENABLING' together with DeliveryStreamStatus 'CREATING', so a PutRecordBatch that should report Encrypted=true is never reached.
5. Repeat step 2 with an IcebergDestinationConfiguration: same 'CREATING'.
6. Re-replay firehose.put-record-batch-reports-encrypted-on-an-sse-stream-and-delivers-plaintext, firehose.update-destination-append-only-on-iceberg-stream-rejected, firehose.update-destination-expression-prefix-without-error-prefix-rejected and firehose.update-destination-gzip-applies-to-records-delivered-after-it to confirm the fix.
