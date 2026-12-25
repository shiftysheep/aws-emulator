Issue-Source: trace-sweep-divergence
Issue-Trace: kinesisvideoarchivedmedia-hls-session-url-fragment-selector-rules
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: kinesisvideoarchivedmedia-hls-session-url-fragment-selector-rules
Issue-Shape-Id: com.amazonaws.kinesisvideoarchivedmedia#AWSAcuityReader
Issue-Key: kinesis-video-archived-media|GetHLSStreamingSessionURL|4xx->4xx|$.Message
Issue-Key: kinesis-video-archived-media|GetHLSStreamingSessionURL|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: kinesis-video-archived-media|GetHLSStreamingSessionURL|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.kinesisvideoarchivedmedia#AWSAcuityReader
Issue-Trace-Services: com.amazonaws.kinesisvideoarchivedmedia#AWSAcuityReader
Issue-Commit: ceb496a8ed9368c75fc67b4177401f3cab9535f7

# GetHLSStreamingSessionURL skips retention-window validation of the fragment selector

> _Note: this issue was identified against the code base at commit `ceb496a8ed9368c75fc67b4177401f3cab9535f7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetHLSStreamingSessionURL

## Description
Cause 1 of 1: GetHLSStreamingSessionURL does not validate the requested HLSFragmentSelector.TimestampRange against the stream's data retention window, so a request whose EndTimestamp falls outside the retention period is reported as a missing-fragments condition instead of an invalid argument.

AWS: GetHLSStreamingSessionURL validates the requested timestamp range before it looks for fragments. When the range's EndTimestamp lies outside the stream's data retention period the request is rejected with HTTP 400 and the modelled client error InvalidArgumentException (Smithy: GetHLSStreamingSessionURL errors include InvalidArgumentException @httpError 400, documented as "A specified parameter exceeds its restrictions, is not supported, or can't be used"; input member HLSFragmentSelector -> HLSTimestampRange.EndTimestamp). The error message AWS returns for this class is "End timestamp <endTimestamp> is outside of the stream retention period." — the fixed text is "End timestamp " ... " is outside of the stream retention period." and the single variable part is the EndTimestamp taken from the request's HLSFragmentSelector.TimestampRange, rendered as epoch milliseconds (the recorded value 1797881429000 is just that request's value filling the template, not part of the requirement). ResourceNotFoundException (404) is reserved by the model for a stream that cannot be found or an ON_DEMAND/LIVE_REPLAY session with no fragments within a range that is itself valid; it is not the retention-window error.

Emulator: the retention check is absent, so the request reaches the fragment lookup, finds nothing in the out-of-retention window, and the emulator answers HTTP 404 with x-amzn-errortype: ResourceNotFoundException and Message "No fragments found in the stream for the streaming request." instead of HTTP 400 with InvalidArgumentException and the retention message.

Why: a client that asks for a playback window extending past the stream's retention cannot tell a bad request from a stream that genuinely has no media. The 4xx class is wrong for retry/branch logic (ResourceNotFoundException reads as "this stream/resource is gone", prompting clients to stop retrying or to re-create the stream), while InvalidArgumentException tells the caller to clamp its requested range to the retention window and retry. SDK error-type dispatch keys off x-amzn-errortype, so any caller with a catch on InvalidArgumentException never runs its handler, and the diagnostic naming the offending timestamp is lost.

Fix: validation for the GetHLSStreamingSessionURL handler in the kinesis-video-archived-media service crate — validate HLSFragmentSelector.TimestampRange against the stream's DataRetentionInHours window before the fragment lookup runs, and raise InvalidArgumentException (400) with the retention message, so the existing no-fragments 404 only fires for a range inside retention.

Traces: kinesisvideoarchivedmedia-hls-session-url-fragment-selector-rules#task#5.

## Evidence
Replay of fixture kinesisvideoarchivedmedia-hls-session-url-fragment-selector-rules, step task#5 (GetHLSStreamingSessionURL):
- status: expected 400, got 404
- $.Message: expected 'End timestamp 1797881429000 is outside of the stream retention period.', got 'No fragments found in the stream for the streaming request.'
- $headers.x-amzn-errortype: got 'ResourceNotFoundException' (expected an InvalidArgumentException-class 400 error; the recording does not assert the header shape)
Smithy model (services/service-com-amazonaws-kinesisvideoarchivedmedia-awsacuityreader): GetHLSStreamingSessionURL declares InvalidArgumentException @httpError 400 and ResourceNotFoundException @httpError 404; ResourceNotFoundException is documented for a stream that cannot be found or a session with no fragments in the requested time range, not for a range outside retention.
All other 75 steps of the corpus passed, so the divergence is isolated to the retention-window branch of this operation.

## Steps to Reproduce
1. Replay fixture 'kinesisvideoarchivedmedia-hls-session-url-fragment-selector-rules' against the emulator.
2. At step task#5 the fixture calls POST /getHLSStreamingSessionURL with an HLSFragmentSelector whose TimestampRange.EndTimestamp lies outside the stream's data retention period.
3. Observe HTTP 404 / x-amzn-errortype ResourceNotFoundException with Message 'No fragments found in the stream for the streaming request.'
4. Expected: HTTP 400 / InvalidArgumentException with Message 'End timestamp <EndTimestamp in epoch millis> is outside of the stream retention period.'
