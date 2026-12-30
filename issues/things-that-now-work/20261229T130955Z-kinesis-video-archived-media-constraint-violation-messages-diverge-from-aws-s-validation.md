Issue-Source: trace-sweep-divergence
Issue-Trace: get-clip-stream-arn-pattern
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: get-clip-stream-arn-pattern get-clip-stream-name-length-bounds get-images-height-pixels-range kinesisvideoarchivedmedia-get-images-format-selector-and-max-results-bounds kinesisvideoarchivedmedia-get-images-jpeg-quality-value-length-bound kinesisvideoarchivedmedia-get-images-next-token-pattern kinesisvideoarchivedmedia-get-dash-streaming-session-url-manifest-bounds-and-timestamp-display kinesisvideoarchivedmedia-get-images-format-config-key-outside-enum kinesisvideoarchivedmedia-hls-fragment-selector-type-outside-enum
Issue-Shape-Id: com.amazonaws.kinesisvideoarchivedmedia#AWSAcuityReader
Issue-Key: kinesis-video-archived-media|GetClip|4xx->4xx|$.message
Issue-Key: kinesis-video-archived-media|GetImages|4xx->4xx|$.message
Issue-Key: kinesis-video-archived-media|GetDASHStreamingSessionURL|4xx->4xx|$.message
Issue-Key: kinesis-video-archived-media|GetImages|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: kinesis-video-archived-media|GetHLSStreamingSessionURL|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.kinesisvideoarchivedmedia#AWSAcuityReader
Issue-Trace-Services: com.amazonaws.kinesisvideoarchivedmedia#AWSAcuityReader
Issue-Commit: 9482deede1daa983283bb5217171a12bcdc9a2cf

# Constraint-violation messages diverge from AWS's validation-error template across GetClip, GetImages, GetDASH and GetHLS

> _Note: this issue was identified against the code base at commit `9482deede1daa983283bb5217171a12bcdc9a2cf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetClip

## Description
The emulator rejects out-of-constraint input on kinesis-video-archived-media with the right HTTP status (400) but formats the validation message with its own template instead of AWS's. Five distinct causes, all in this service's shared input-validation/error-message formatting path; each must be closed before this issue is submitted.

Cause 1 of 5 — GetClip: streamARN pattern message echoes the rejected value and the anchored regex.
AWS: Smithy: GetClip.StreamARN targets ResourceARN with @pattern "^arn:[a-z\\d-]+:kinesisvideo:[a-z0-9-]+:[0-9]+:[a-z]+/[a-zA-Z0-9_.-]+/[0-9]+$" and @length min 1 max 1024; error InvalidArgumentException (httpError 400). Recorded behavior for the message text: the body's lowercase `message` field reads "1 validation error detected: Value at 'streamARN' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:[a-z\\d-]+:kinesisvideo:[a-z0-9-]+:[0-9]+:[a-z]+/[a-zA-Z0-9_.-]+/[0-9]+". Fixed text: "1 validation error detected: Value at '", "' failed to satisfy constraint: Member must satisfy regular expression pattern: ". Variable parts: the member name taken from the request-shape member (`streamARN`) and the pattern taken from the model — with the leading ^ and trailing $ anchors stripped. The rejected value itself is NOT part of the message.
Emulator: returns 400 but with "1 validation error detected: Value 'arn:aws:kinesis:us-west-2:000000000000:stream/<name>/1' at 'streamARN' failed to satisfy constraint: Member must satisfy regular expression pattern: ^arn:[a-z\\d-]+:kinesisvideo:[a-z0-9-]+:[0-9]+:[a-z]+/[a-zA-Z0-9_.-]+/[0-9]+$" — it interpolates the offending value after "Value " and keeps the ^/$ anchors in the echoed pattern.
Why: a client that matches on or displays the validation message sees a different sentence than AWS produces, and a caller that re-uses the echoed pattern to validate locally gets an anchored regex AWS never emits; the echoed value also leaks request content into a message AWS keeps value-free.
Fix: the service crate's input-validation error-message formatter (pattern-constraint branch) — omit the value and strip the regex anchors.
Traces: get-clip-stream-arn-pattern#task#5, get-clip-stream-name-length-bounds#task#5.

Cause 2 of 5 — GetImages: range-constraint message echoes the rejected value.
AWS: Smithy: GetImages.HeightPixels @range max 2160 (min 1), WidthPixels @range 1..3840, MaxResults @range 1..100, NextToken @length 1..4096 @pattern "^[a-zA-Z0-9+/]+={0,2}$", FormatConfig @length 1..1; error InvalidArgumentException (400). Recorded message: "1 validation error detected: Value at 'heightPixels' failed to satisfy constraint: Member must have value less than or equal to 2160". Fixed text: "1 validation error detected: Value at '", "' failed to satisfy constraint: Member must have value less than or equal to ". Variable parts: the member name and the modelled bound; no rejected value.
Emulator: 400 with "1 validation error detected: Value '2161' at 'heightPixels' failed to satisfy constraint: Member must have value less than or equal to 2160" — same spurious "Value '<v>' " interpolation. The same cluster covers the maxResults/jpegQuality-length/nextToken-pattern steps of this operation.
Why: identical to cause 1 — the message text is a requirement and the emulator's differs for every range/length/pattern rejection on GetImages.
Fix: same formatter, range and length branches.
Traces: get-images-height-pixels-range#task#5, get-images-height-pixels-range#task#7, kinesisvideoarchivedmedia-get-images-format-selector-and-max-results-bounds#task#5, #task#7, #task#8, #task#9, kinesisvideoarchivedmedia-get-images-jpeg-quality-value-length-bound#task#5, kinesisvideoarchivedmedia-get-images-next-token-pattern#task#5, #task#6.

Cause 3 of 5 — GetDASHStreamingSessionURL: range-constraint message echoes the rejected value.
AWS: Smithy: GetDASHStreamingSessionURL.MaxManifestFragmentResults targets DASHMaxResults @range min 1 max 5000; Expires @range 300..43200; error InvalidArgumentException (400). Recorded message: "1 validation error detected: Value at 'maxManifestFragmentResults' failed to satisfy constraint: Member must have value less than or equal to 5000" — again no value echoed.
Emulator: 400 with "1 validation error detected: Value '5001' at 'maxManifestFragmentResults' failed to satisfy constraint: Member must have value less than or equal to 5000".
Why: as above; this operation's validation messages never match AWS's.
Fix: same formatter, reached from the GetDASHStreamingSessionURL handler's validation.
Traces: kinesisvideoarchivedmedia-get-dash-streaming-session-url-manifest-bounds-and-timestamp-display#task#5, #task#7, #task#9.

Cause 4 of 5 — GetImages: a map-key outside the enum is reported with an ad-hoc message and an InvalidArgumentException error type instead of AWS's map-key validation template.
AWS: Smithy: GetImages.FormatConfig is a map whose key targets FormatConfigKey, an enum whose only value is JPEGQuality. Recorded message: "1 validation error detected: Value at 'formatConfig' failed to satisfy constraint: Map keys must satisfy constraint: [Member must satisfy enum value set: [JPEGQuality]]". Fixed text: "1 validation error detected: Value at '", "' failed to satisfy constraint: Map keys must satisfy constraint: [Member must satisfy enum value set: [", "]]"; variable parts: the member name (`formatConfig`) and the enum's value list from the model. The recorded response's x-amzn-errortype header is asserted by shape and does not match the literal "InvalidArgumentException" the emulator sends (recorded behavior only).
Emulator: 400 with message "FormatConfig keys must be one of [JPEGQuality]" — not AWS's template at all, no "1 validation error detected:" prefix, no member path, and PascalCase member naming — and header x-amzn-errortype: InvalidArgumentException, whose shape diverges from the recording.
Why: a client cannot parse this at all as a validation error, and the error type it dispatches on differs from the recorded one, so SDK-level error handling branches differently than against AWS.
Fix: the GetImages handler's FormatConfig validation plus the error serializer that stamps x-amzn-errortype — route map-key enum violations through the shared validation-error formatter rather than a bespoke string.
Traces: kinesisvideoarchivedmedia-get-images-format-config-key-outside-enum#task#5.

Cause 5 of 5 — GetHLSStreamingSessionURL: enum-constraint message echoes the rejected value.
AWS: Smithy: HLSFragmentSelector.FragmentSelectorType targets FragmentSelectorType, enum values [PRODUCER_TIMESTAMP, SERVER_TIMESTAMP]; error InvalidArgumentException (400). Recorded message: "1 validation error detected: Value at 'hLSFragmentSelector.fragmentSelectorType' failed to satisfy constraint: Member must satisfy enum value set: [PRODUCER_TIMESTAMP, SERVER_TIMESTAMP]" — fixed text plus a variable member PATH (nested, lower-camel first segment) and the enum value list from the model, with no value echoed.
Emulator: 400 with "1 validation error detected: Value 'INGESTION_TIMESTAMP' at 'hLSFragmentSelector.fragmentSelectorType' failed to satisfy constraint: Member must satisfy enum value set: [PRODUCER_TIMESTAMP, SERVER_TIMESTAMP]" — the member path and enum list are right; only the spurious "Value '<v>' " interpolation diverges.
Why: as causes 1-3.
Fix: same formatter, enum branch.
Traces: kinesisvideoarchivedmedia-hls-fragment-selector-type-outside-enum#task#5.

Note: the open issue 20261228T070605Z-kinesis-video-archived-media-gethlsstreamingsessionurl-skips-the-retention-period-check-on-the.md covers a different GetHLSStreamingSessionURL divergence (status 404 vs 400 on the retention-period check) and does not cover any cause above; the open GetImages timestamp-rounding issue is likewise unrelated.

## Evidence
Replay of trace set simparity-wire-aws-v1 (147 steps, 130 passed, 17 mismatched):

Cause 1 — get-clip-stream-arn-pattern#task#5, GetClip, expected 400 / actual 400, $.message value_mismatch:
  expected: "1 validation error detected: Value at 'streamARN' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:[a-z\\d-]+:kinesisvideo:[a-z0-9-]+:[0-9]+:[a-z]+/[a-zA-Z0-9_.-]+/[0-9]+"
  actual:   "1 validation error detected: Value 'arn:aws:kinesis:us-west-2:000000000000:stream/sim2real-probe-kvam-cliparn-367e3946/1' at 'streamARN' failed to satisfy constraint: Member must satisfy regular expression pattern: ^arn:[a-z\\d-]+:kinesisvideo:[a-z0-9-]+:[0-9]+:[a-z]+/[a-zA-Z0-9_.-]+/[0-9]+$"
  (cluster also covers get-clip-stream-name-length-bounds#task#5)

Cause 2 — get-images-height-pixels-range#task#5, GetImages, 400/400, $.message value_mismatch:
  expected: "1 validation error detected: Value at 'heightPixels' failed to satisfy constraint: Member must have value less than or equal to 2160"
  actual:   "1 validation error detected: Value '2161' at 'heightPixels' failed to satisfy constraint: Member must have value less than or equal to 2160"
  (9 affected steps across get-images-height-pixels-range, ...-format-selector-and-max-results-bounds, ...-jpeg-quality-value-length-bound, ...-next-token-pattern)

Cause 3 — kinesisvideoarchivedmedia-get-dash-streaming-session-url-manifest-bounds-and-timestamp-display#task#5, GetDASHStreamingSessionURL, 400/400, $.message value_mismatch:
  expected: "1 validation error detected: Value at 'maxManifestFragmentResults' failed to satisfy constraint: Member must have value less than or equal to 5000"
  actual:   "1 validation error detected: Value '5001' at 'maxManifestFragmentResults' failed to satisfy constraint: Member must have value less than or equal to 5000"
  (3 affected steps: task#5, task#7, task#9)

Cause 4 — kinesisvideoarchivedmedia-get-images-format-config-key-outside-enum#task#5, GetImages, 400/400:
  $.message: expected "1 validation error detected: Value at 'formatConfig' failed to satisfy constraint: Map keys must satisfy constraint: [Member must satisfy enum value set: [JPEGQuality]]", got 'FormatConfig keys must be one of [JPEGQuality]'
  $headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'InvalidArgumentException')

Cause 5 — kinesisvideoarchivedmedia-hls-fragment-selector-type-outside-enum#task#5, GetHLSStreamingSessionURL, 400/400, $.message value_mismatch:
  expected: "1 validation error detected: Value at 'hLSFragmentSelector.fragmentSelectorType' failed to satisfy constraint: Member must satisfy enum value set: [PRODUCER_TIMESTAMP, SERVER_TIMESTAMP]"
  actual:   "1 validation error detected: Value 'INGESTION_TIMESTAMP' at 'hLSFragmentSelector.fragmentSelectorType' failed to satisfy constraint: Member must satisfy enum value set: [PRODUCER_TIMESTAMP, SERVER_TIMESTAMP]"

Model citations: Smithy GetClip.StreamARN/@pattern+@length; GetImages.HeightPixels @range 1..2160, MaxResults @range 1..100, NextToken @length 1..4096/@pattern, FormatConfig @length 1..1 with key FormatConfigKey enum [JPEGQuality]; GetDASHStreamingSessionURL.MaxManifestFragmentResults @range 1..5000; FragmentSelectorType enum [PRODUCER_TIMESTAMP, SERVER_TIMESTAMP]; InvalidArgumentException httpError 400.

## Steps to Reproduce
Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1, or issue the calls directly against the kinesis-video-archived-media endpoint:
1. POST /getClip with a StreamARN that does not match the ResourceARN pattern (e.g. a kinesis, not kinesisvideo, ARN) -> 400; compare the body's `message` to the recorded one (fixture get-clip-stream-arn-pattern, step task#5).
2. POST /getImages with HeightPixels = 2161 (one over the @range max) and the other required members valid -> 400; compare `message` (fixture get-images-height-pixels-range, step task#5). Repeat with MaxResults = 101 and a NextToken violating ^[a-zA-Z0-9+/]+={0,2}$.
3. POST /getDASHStreamingSessionURL with MaxManifestFragmentResults = 5001 -> 400; compare `message` (fixture kinesisvideoarchivedmedia-get-dash-streaming-session-url-manifest-bounds-and-timestamp-display, step task#5).
4. POST /getImages with FormatConfig = {"NotAKey": "80"} -> 400; compare both `message` and the x-amzn-errortype response header (fixture kinesisvideoarchivedmedia-get-images-format-config-key-outside-enum, step task#5).
5. POST /getHLSStreamingSessionURL with HLSFragmentSelector.FragmentSelectorType = "INGESTION_TIMESTAMP" -> 400; compare `message` (fixture kinesisvideoarchivedmedia-hls-fragment-selector-type-outside-enum, step task#5).
In every case the status is already correct; the divergence is the message text (and, in step 4, the error-type header).
