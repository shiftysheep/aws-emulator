Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kinesis-video-media.get-media-start-selector-type-case-sensitive-rejected kinesis-video-media.get-media-unknown-start-selector-type-rejected kinesis-video-media.get-media-earliest-selector-with-after-fragment-number-rejected kinesis-video-media.get-media-after-fragment-number-length-bound kinesis-video-media.get-media-continuation-token-resumes-with-later-fragments kinesis-video-media.get-media-fragment-number-of-another-stream-rejected
Issue-Shape-Id: com.amazonaws.kinesisvideomedia#AWSAcuityInletService
Issue-Key: kinesis-video-media.get-media-start-selector-type-case-sensitive-rejected|run#11|AssertionError|assert err["Message"] == expected, f"enum refusal message was {err['Message']!r}, expected {expected!r}"
Issue-Key: kinesis-video-media.get-media-unknown-start-selector-type-rejected|run#7|AssertionError|assert got == (
Issue-Key: kinesis-video-media.get-media-earliest-selector-with-after-fragment-number-rejected|_refusal#12|AssertionError|raise AssertionError(f"expected GetMedia to be refused, but it succeeded: {result!r}")
Issue-Key: kinesis-video-media.get-media-after-fragment-number-length-bound|run#16|AssertionError|assert parsed["Message"] == f"Invalid version : {at_limit_value}", (
Issue-Key: kinesis-video-media.get-media-continuation-token-resumes-with-later-fragments|run#22|AssertionError|assert _frames(resumed) == later, (
Issue-Key: kinesis-video-media.get-media-fragment-number-of-another-stream-rejected|run#7|AssertionError|assert other_numbers[0] not in own_numbers, "the two streams issued the same fragment number"
Issue-Finder-Service: com.amazonaws.kinesisvideomedia#AWSAcuityInletService
Issue-Trace-Services: com.amazonaws.kinesisvideomedia#AWSAcuityInletService
Issue-Commit: 1c36643e469fe700180d0b6289719d3c76459f11

# kinesis-video-media: GetMedia StartSelector validation, continuation-token resume and fragment-number issuance diverge from AWS (5 causes)

> _Note: this issue was identified against the code base at commit `1c36643e469fe700180d0b6289719d3c76459f11`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetMedia

## Description
Five net-new root causes in the kinesis-video-media data plane, all reached through GetMedia (and the fragment numbers PutMedia issues). Each is listed separately below with its own failing check ids; a fixer must close all five before submitting. Neither open kinesis-video-media issue covers any of them: 20261228T213435Z-kinesis-video-media-getmedia-maintainability--r8.md is a maintainability note about the handler naming put_fragment, and 20261229T160451Z-kinesis-video-media-kms-...getmedia-on-a-cmk-stream.md is the KMS error-tag issue (its check is OWNED and was skipped here).

Cause 1 of 5: the ValidationException for a StartSelectorType outside the enum lists the allowed values in the wrong order.
AWS: Smithy: GetMedia.StartSelector.StartSelectorType is required and targets enum StartSelectorType, declared in the model as [FRAGMENT_NUMBER, SERVER_TIMESTAMP, PRODUCER_TIMESTAMP, NOW, EARLIEST, CONTINUATION_TOKEN]. Recorded behavior: AWS refuses an out-of-set value (the lower-case 'now', and 'OLDEST') with HTTP 400 ValidationException and the message "1 validation error detected: Value at 'startSelector.startSelectorType' failed to satisfy constraint: Member must satisfy enum value set: [PRODUCER_TIMESTAMP, CONTINUATION_TOKEN, EARLIEST, NOW, FRAGMENT_NUMBER, SERVER_TIMESTAMP]". Fixed text of that message: everything outside the member path; the member path 'startSelector.startSelectorType' is taken from the request's offending member, and the bracketed list is the fixed enum set in AWS's own order, which is NOT the model's declaration order.
Emulator: returns the right status and the right code (ValidationException) but renders the bracketed set in the Smithy declaration order, i.e. "... Member must satisfy enum value set: [FRAGMENT_NUMBER, SERVER_TIMESTAMP, PRODUCER_TIMESTAMP, NOW, EARLIEST, CONTINUATION_TOKEN]".
Why: a client or test that matches the refusal message of an invalid selector type — the only place the service enumerates the accepted values to the caller — does not match, so the refusal is reported as an unknown error even though the request was refused for the documented reason.
Fix: the enum-constraint message rendering used by the GetMedia request validation; the allowed-value list must be emitted in AWS's order, not the model's member order.
Traces: kinesis-video-media.get-media-start-selector-type-case-sensitive-rejected, kinesis-video-media.get-media-unknown-start-selector-type-rejected.

Cause 2 of 5: EARLIEST beside an AfterFragmentNumber is served instead of refused.
AWS: Smithy: StartSelector.StartSelectorType documents "If you choose the NOW, EARLIEST, or CONTINUATION_TOKEN as the startSelectorType, you don't provide any additional information in the startSelector", and AfterFragmentNumber is documented only for FRAGMENT_NUMBER; InvalidArgumentException is a modeled GetMedia error with httpError 400. Recorded behavior: GetMedia with StartSelectorType EARLIEST and an AfterFragmentNumber is refused with HTTP 400 InvalidArgumentException and the message "FRAGMENT_NUMBER can NOT be specified with EARLIEST : StartSelector(startSelectorType=EARLIEST, afterFragmentNumber=<the AfterFragmentNumber from the request>, startTimestamp=null, continuationToken=null)". Fixed text: "FRAGMENT_NUMBER can NOT be specified with EARLIEST : StartSelector(startSelectorType=EARLIEST, afterFragmentNumber=", then the request's value, then ", startTimestamp=null, continuationToken=null)"; the null members echo the StartSelector members the request left unset.
Emulator: accepts the combination and answers HTTP 200 with Content-Type video/webm and a media payload, silently ignoring the AfterFragmentNumber and serving from the earliest chunk.
Why: a producer/consumer that mistakenly pairs EARLIEST with a fragment number gets a full replay from the start of the stream instead of a refusal, so the bug is invisible against the emulator and the consumer reprocesses every retained fragment when it runs against AWS.
Fix: the GetMedia handler's StartSelector cross-member validation — reject AfterFragmentNumber (and the other selector inputs) for the selector types that take no further input, before any media is served.
Traces: kinesis-video-media.get-media-earliest-selector-with-after-fragment-number-rejected.

Cause 3 of 5: the refusal message for an unparsable AfterFragmentNumber is the emulator's own wording.
AWS: Smithy: StartSelector.AfterFragmentNumber targets FragmentNumberString with @length min 1 max 128 and pattern ^[0-9]+$; InvalidArgumentException is modeled with httpError 400. Recorded behavior: an AfterFragmentNumber exactly at the 128-character length bound passes length validation, reaches the fragment-number parser and is refused with HTTP 400 InvalidArgumentException and the message "Invalid version :  <the AfterFragmentNumber from the request>" — fixed text "Invalid version : " followed by a space (two spaces after the colon in total) and then the request's value verbatim.
Emulator: returns HTTP 400 InvalidArgumentException (code correct) with the message "Fragment numbers are invalid : [<value>]" — different fixed text and the value wrapped in brackets.
Why: a client that distinguishes a malformed/unknown fragment number from other InvalidArgumentException causes by the message text mis-classifies the refusal, and a message-asserting test passes against AWS and fails against the emulator.
Fix: the GetMedia fragment-number parsing/validation path that builds the InvalidArgumentException for a value that is within the length bound but not a fragment this service issued.
Traces: kinesis-video-media.get-media-after-fragment-number-length-bound.

Cause 4 of 5: a continuation token re-serves the fragment it was issued with once later fragments exist.
AWS: Smithy: StartSelector documents that each chunk's metadata carries a continuation token as the MKV tag AWS_KINESISVIDEO_CONTINUATION_TOKEN and that "The API then starts returning chunks starting where the last API ended". Recorded behavior: resuming with the token tagged on the LAST chunk a GetMedia response served returns, after further fragments are ingested, exactly the fragments ingested after it — nothing already delivered — and the AWS_KINESISVIDEO_FRAGMENT_NUMBER tags of that response equal exactly the new fragments' numbers.
Emulator: resuming with the last chunk's token after two further fragments were ingested serves THREE frames — the last frame of the already-delivered batch followed by the two new ones — instead of the two new ones. The same token read with nothing newly ingested correctly serves no frames, so the duplication only appears once the stream has advanced past the token. Hypothesis: the token is resolved to a position that is inclusive of, rather than strictly after, the chunk it was issued with whenever a later chunk exists.
Why: a consumer that checkpoints on the continuation token and resumes after a disconnect re-receives the last fragment it already processed on every resume, so exactly-once/at-most-once consumers double-process media and any dedup test built on the token's contract passes against AWS and fails here.
Fix: the continuation-token resolution in the GetMedia handler's chunk-selection state — a token must resume strictly after the chunk it was emitted on.
Traces: kinesis-video-media.get-media-continuation-token-resumes-with-later-fragments.

Cause 5 of 5: fragment numbers are not unique across streams, so one stream's fragment number is a valid number on another.
AWS: recorded behavior only (the data-plane model does not describe the fragment-number namespace): fragment numbers issued to two different streams in the same account and region never collide — the first fragment of a newly created stream is issued a number that is not among the numbers any other stream issued — and using a fragment number issued by one stream as AfterFragmentNumber on a different stream is refused with HTTP 400 InvalidArgumentException and the message "Invalid checksum" (fixed text, no variable part), while that same number is still a valid fragment of the stream that issued it.
Emulator: two freshly created streams issue the SAME fragment number for their first persisted fragment, so the number is indistinguishable between streams and the cross-stream refusal cannot occur at all; the cross-stream GetMedia is served rather than refused with InvalidArgumentException "Invalid checksum".
Why: fragment numbers are the identifiers a consumer stores and replays from, and applications rely on them being unambiguous: against the emulator a number checkpointed for stream A resolves against stream B and silently returns the wrong stream's media instead of being refused, so a mis-routed resume is undetectable.
Fix: fragment-number issuance in the stream's fragment state (the counter/encoding PutMedia uses) must be unique per stream — carrying the stream-scoped component AWS validates — and the GetMedia AfterFragmentNumber path must refuse a number that does not belong to the addressed stream with InvalidArgumentException "Invalid checksum".
Traces: kinesis-video-media.get-media-fragment-number-of-another-stream-rejected.

## Evidence
Cause 1 — kinesis-video-media.get-media-start-selector-type-case-sensitive-rejected (StartSelectorType 'now') and kinesis-video-media.get-media-unknown-start-selector-type-rejected (StartSelectorType 'OLDEST'):
  expected: ValidationException / "1 validation error detected: Value at 'startSelector.startSelectorType' failed to satisfy constraint: Member must satisfy enum value set: [PRODUCER_TIMESTAMP, CONTINUATION_TOKEN, EARLIEST, NOW, FRAGMENT_NUMBER, SERVER_TIMESTAMP]"
  actual:   ValidationException / "1 validation error detected: Value at 'startSelector.startSelectorType' failed to satisfy constraint: Member must satisfy enum value set: [FRAGMENT_NUMBER, SERVER_TIMESTAMP, PRODUCER_TIMESTAMP, NOW, EARLIEST, CONTINUATION_TOKEN]"
  (the actual order is byte-for-byte the Smithy enum StartSelectorType member order in services/service-com-amazonaws-kinesisvideomedia-awsacuityinletservice/smithy-model/com-amazonaws-kinesisvideomedia-awsacuityinletservice.json)

Cause 2 — kinesis-video-media.get-media-earliest-selector-with-after-fragment-number-rejected:
  request:  GetMedia StreamARN=<stream>, StartSelector={StartSelectorType: EARLIEST, AfterFragmentNumber: <a fragment number of that stream>}
  expected: HTTP 400 InvalidArgumentException / "FRAGMENT_NUMBER can NOT be specified with EARLIEST : StartSelector(startSelectorType=EARLIEST, afterFragmentNumber=<that number>, startTimestamp=null, continuationToken=null)"
  actual:   HTTP 200, Content-Type video/webm, streaming Payload served ('expected GetMedia to be refused, but it succeeded')

Cause 3 — kinesis-video-media.get-media-after-fragment-number-length-bound:
  request:  GetMedia StartSelector={StartSelectorType: FRAGMENT_NUMBER, AfterFragmentNumber: a 128-digit value (at the @length max)}
  expected: InvalidArgumentException / "Invalid version :  <value>"
  actual:   InvalidArgumentException / "Fragment numbers are invalid : [<value>]"
  (code and status matched; only the message text diverges)

Cause 4 — kinesis-video-media.get-media-continuation-token-resumes-with-later-fragments:
  setup:    2 fragments ingested and served by EARLIEST; resume token = the AWS_KINESISVIDEO_CONTINUATION_TOKEN of the 2nd (last) served chunk; read with that token immediately -> 0 frames (correct); then 2 more fragments ingested.
  expected: GetMedia CONTINUATION_TOKEN=<resume> serves exactly the 2 newly ingested frames, with AWS_KINESISVIDEO_FRAGMENT_NUMBER tags equal to the 2 new fragment numbers
  actual:   3 frames served — the last already-delivered frame followed by the 2 new ones ('the token must resume with exactly the later frames, got [...early-1, ...late-0, ...late-1]')

Cause 5 — kinesis-video-media.get-media-fragment-number-of-another-stream-rejected:
  setup:    stream A ingests 2 fragments, stream B (created after A) ingests 1 fragment
  expected: B's first fragment number is not among A's fragment numbers, and GetMedia on A with StartSelector={FRAGMENT_NUMBER, AfterFragmentNumber: <B's number>} is refused HTTP 400 InvalidArgumentException / "Invalid checksum"
  actual:   'the two streams issued the same fragment number' — B's first fragment number is identical to one of A's, so the cross-stream number is accepted on A

## Steps to Reproduce
All five reproduce against the emulator's kinesisvideo control plane plus the GET_MEDIA data endpoint it returns from GetDataEndpoint.

Cause 1: CreateStream + wait ACTIVE; GetMedia(StreamARN=<arn>, StartSelector={StartSelectorType: 'now'}) and GetMedia(StartSelector={StartSelectorType: 'OLDEST'}); compare Error.Message to "1 validation error detected: Value at 'startSelector.startSelectorType' failed to satisfy constraint: Member must satisfy enum value set: [PRODUCER_TIMESTAMP, CONTINUATION_TOKEN, EARLIEST, NOW, FRAGMENT_NUMBER, SERVER_TIMESTAMP]".

Cause 2: CreateStream (MediaType video/h264, DataRetentionInHours 1) + wait ACTIVE; PutMedia a Matroska stream of 3 Clusters so 3 fragments persist; take the 2nd fragment number; call GetMedia(StreamARN=<arn>, StartSelector={StartSelectorType: 'EARLIEST', AfterFragmentNumber: <that number>}) — the emulator answers 200 instead of InvalidArgumentException. (FRAGMENT_NUMBER with the same value is served correctly, so only the EARLIEST pairing is wrong.)

Cause 3: same stream; GetMedia(StartSelector={StartSelectorType: 'FRAGMENT_NUMBER', AfterFragmentNumber: '9' * 128}) and read Error.Message.

Cause 4: CreateStream + wait ACTIVE; PutMedia 2 Clusters; GetMedia EARLIEST and collect the AWS_KINESISVIDEO_CONTINUATION_TOKEN tag of the last chunk; GetMedia CONTINUATION_TOKEN with it (0 frames, correct); PutMedia 2 more Clusters; GetMedia CONTINUATION_TOKEN with the same token — the response contains the last already-delivered frame ahead of the 2 new ones.

Cause 5: CreateStream A + wait ACTIVE + PutMedia 2 Clusters; CreateStream B + wait ACTIVE + PutMedia 1 Cluster; compare B's AWS_KINESISVIDEO_FRAGMENT_NUMBER against A's — they collide. Then GetMedia on A with StartSelector={FRAGMENT_NUMBER, AfterFragmentNumber: <B's number>}, which must be refused with InvalidArgumentException "Invalid checksum".
