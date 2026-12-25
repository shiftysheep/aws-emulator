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
Issue-Commit: 87051d423444d3a0018641ce050cec76fd764fa5

# firehose: a just-created delivery stream is still CREATING (and SSE still ENABLING) at the first DescribeDeliveryStream after CreateDeliveryStream returns, so four scenarios never observe ACTIVE

## Resolution: the single cause is DECLINED as a per-run clock time — the four checks still fail, by design

Read and closed without a behaviour change. The emulator already implements what the model
documents: `CreateDeliveryStream` answers immediately with the stream `CREATING` (and the SSE a
create asks for `ENABLING`), the settled `ACTIVE`/`ENABLED` state is owed by the CLOCK alone and
reached by repeated `DescribeDeliveryStream` reads with no other call of the client's, and the
create-then-use sequence is served once it has settled —
`services/service-com-amazonaws-firehose-firehose-20150804/tests/all/created_stream_readiness_convergence.rs`
pins the convergence and
`.../tests/all/created_stream_is_usable_once_settled.rs` (added with this resolution) pins the
usability: four destination/encryption rows create a stream, poll the description until it has
settled, then see `UpdateDestination` served and read back, the stream still `ACTIVE`, and
`PutRecord`/`PutRecordBatch` accepted and reporting `Encrypted` exactly when the settled
encryption is in force.

What differs from the recording is only the INSTANT the asynchronous transition completes, a
clock time AWS itself varies per run and fixes nowhere in the model. The four checks cannot
observe any span: measured here, they fail on their first poll with no time elapsed (cutting the
emulator's span to 1 ms lets three of the four pass end to end and the fourth reach its own
assertion; at 250 ms and 500 ms they fail again), matching the scope note in
`20261221T210346Z-firehose-the-opensearch-destination-negative-check-never-reaches.md`, which
records that each of these four computes its readiness wait as `min(X, time_left - H)` with an H
of 90-120 s against a 60 s cap, so the budget is non-positive. A zero span is also not available
to the emulator: it makes the transient status and its state errors unobservable, and advancing a
status because a resource was read would be a read that writes.

Still open behind this one, NOT fixed here: with the readiness wait out of the way, the recorded
check `firehose.update-destination-append-only-on-iceberg-stream-rejected` shows AWS refusing an
`UpdateDestination` that moves `IcebergDestinationUpdate$AppendOnly`, while this emulator merges
it. It needs the recorded error code and message, which the replay tooling withholds, so it
belongs in its own issue.

> _Note: this issue was identified against the code base at commit `87051d423444d3a0018641ce050cec76fd764fa5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDeliveryStream

## Description
Cause 1 of 1: CreateDeliveryStream leaves the new stream in a wall-clock-timed CREATING span, so the first DescribeDeliveryStream that follows the create still reports DeliveryStreamStatus 'CREATING' — and, for a stream created with DeliveryStreamEncryptionConfigurationInput, DeliveryStreamEncryptionConfiguration.Status 'ENABLING'. Four firehose checks read the stream right after the create returns and fail on that first read, so nothing the scenario exists to exercise (the UpdateDestination prefix/ErrorOutputPrefix refusal, Iceberg AppendOnly immutability, SSE-reported PutRecordBatch, the gzip switch) is ever reached. Failing check ids: firehose.put-record-batch-reports-encrypted-on-an-sse-stream-and-delivers-plaintext, firehose.update-destination-append-only-on-iceberg-stream-rejected, firehose.update-destination-expression-prefix-without-error-prefix-rejected, firehose.update-destination-gzip-applies-to-records-delivered-after-it.

AWS: Smithy CreateDeliveryStream documentation — "This is an asynchronous operation that immediately returns. The initial status of the Firehose stream is CREATING. After the Firehose stream is created, its status is ACTIVE and it now accepts data. ... To check the state of a Firehose stream, use DescribeDeliveryStream"; DeliveryStreamEncryptionConfigurationInput at create sets the encryption status to ENABLING "and then to ENABLED". The model fixes no span for either transition, so the requirement is only that a created stream becomes ACTIVE (and encryption ENABLED) and is then usable; recorded behavior only for the timing.

Emulator: the CREATING -> ACTIVE and ENABLING -> ENABLED transitions are made due a fixed wall-clock span after the create (services/service-com-amazonaws-firehose-firehose-20150804/src/state.rs, TRANSITION_DELAY, and are applied only by materialise_due on a later call. A client that creates a stream and immediately describes it therefore gets 'CREATING'/'ENABLING', and gets it for every describe issued inside that span. Replay output: "stream 'sim2real-fhsse-on-...' never reached ACTIVE with encryption ENABLED: status 'CREATING', encryption 'ENABLING'", "stream 'sim2real-fhapp-...' still 'CREATING'", and twice "stream never reached ACTIVE" — each raised on the FIRST describe after the create, i.e. with no wait having elapsed.

Why: a client that creates a stream and then proceeds (update its destination, put records, read its encryption state) is told the stream is not usable; PutRecord/PutRecordBatch on a non-ACTIVE stream are documented to fault, so the whole create-then-use sequence AWS supports does not complete against the emulator. Every assertion of these four scenarios is lost, not just the status value.

Fix: the delivery-stream state machine behind CreateDeliveryStream (services/service-com-amazonaws-firehose-firehose-20150804/src/state.rs and src/ops/create_delivery_stream.rs): settle the clock-owed Activate transition (status ACTIVE, and the encryption status that rides along with it) so a stream is ACTIVE by the next control-plane call rather than after a fixed wall-clock span, instead of tying observable readiness to elapsed real time.

Traces: the four failing check ids listed above; file/line citations only, no recorded value is a requirement.

## Evidence
Expected (AWS): after CreateDeliveryStream returns, DescribeDeliveryStream reports DeliveryStreamStatus ACTIVE (and, when the create carried DeliveryStreamEncryptionConfigurationInput, DeliveryStreamEncryptionConfiguration.Status ENABLED) in time for the caller to use the stream; PutRecordBatch and UpdateDestination then succeed.
Actual (emulator): the first DescribeDeliveryStream after the create reports DeliveryStreamStatus 'CREATING' and, with SSE requested at create, Status 'ENABLING'. Replay assertions:
- put-record-batch-reports-encrypted-on-an-sse-stream-and-delivers-plaintext: AssertionError: stream '<name>' never reached ACTIVE with encryption ENABLED: status 'CREATING', encryption 'ENABLING' (names and ids are per-run values, not part of the requirement)
- update-destination-append-only-on-iceberg-stream-rejected: AssertionError: stream '<name>' still 'CREATING'
- update-destination-expression-prefix-without-error-prefix-rejected: AssertionError: stream never reached ACTIVE
- update-destination-gzip-applies-to-records-delivered-after-it: AssertionError: stream never reached ACTIVE
The status is reported with HTTP 200 in all cases; no error code or message diverges — the divergence is the reported DeliveryStreamStatus / encryption Status value and the readiness it denies.

## Steps to Reproduce
1. CreateDeliveryStream with DeliveryStreamType=DirectPut and an ExtendedS3DestinationConfiguration (Prefix 'flat/', BufferingHints SizeInMBs 1 / IntervalInSeconds 60) against a bucket and a Firehose-trusted role.
2. Immediately call DescribeDeliveryStream for that name: the emulator reports DeliveryStreamStatus 'CREATING'; AWS reports the stream ACTIVE and usable.
3. Repeat with DeliveryStreamEncryptionConfigurationInput on the create: DescribeDeliveryStream reports DeliveryStreamEncryptionConfiguration.Status 'ENABLING' together with DeliveryStreamStatus 'CREATING'.
4. Repeat with IcebergDestinationConfiguration: same 'CREATING'.
5. Replay firehose.update-destination-expression-prefix-without-error-prefix-rejected, firehose.update-destination-gzip-applies-to-records-delivered-after-it, firehose.update-destination-append-only-on-iceberg-stream-rejected and firehose.put-record-batch-reports-encrypted-on-an-sse-stream-and-delivers-plaintext to confirm the fix.
