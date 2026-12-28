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
Issue-Commit: b838bd4bb44a0b764a5c3521c6728dafa26c9829

# GetHLSStreamingSessionURL skips the retention-period check on the fragment selector and returns 404 ResourceNotFoundException instead of 400 InvalidArgumentException

> _Note: this issue was identified against the code base at commit `b838bd4bb44a0b764a5c3521c6728dafa26c9829`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetHLSStreamingSessionURL

## Description
Cause 1 of 1: GetHLSStreamingSessionURL does not validate the HLSFragmentSelector timestamp range against the stream's data-retention window, so a request whose EndTimestamp falls outside the retention period falls through to the fragment lookup and is answered as a missing resource instead of an invalid argument.

AWS: Kinesis Video Streams Archived Media validates the requested timestamp range against the stream's retention period BEFORE it looks for fragments. When HLSFragmentSelector.TimestampRange.EndTimestamp lies outside the stream's retention period, the request is rejected with HTTP 400 and the modeled client error InvalidArgumentException (Smithy: GetHLSStreamingSessionURL errors include InvalidArgumentException @httpError 400, documented as "A specified parameter exceeds its restrictions, is not supported, or can't be used."; input member HLSFragmentSelector -> HLSTimestampRange.EndTimestamp documents the range restrictions on the end timestamp). The error message for this class is the fixed text "End timestamp " + <EndTimestamp, as epoch milliseconds taken from the request's HLSFragmentSelector.TimestampRange.EndTimestamp> + " is outside of the stream retention period." — only the millisecond value is variable; the surrounding wording is fixed. The recorded response for this step is HTTP 400 with exactly that message. ResourceNotFoundException (404) is reserved by the model for the different condition of a stream that has no fragments within an otherwise VALID requested time range (Smithy: ResourceNotFoundException docs for GetHLSStreamingSessionURL/GetDASHStreamingSessionURL).

Emulator: the step is answered with HTTP 404, header x-amzn-errortype: ResourceNotFoundException, and body $.Message = "No fragments found in the stream for the streaming request." The retention check is absent, so the only outcome left for an out-of-retention range is the empty fragment-lookup result.

Why: a client gets the wrong error class and the wrong status for a request it could fix. An out-of-retention selector is a caller error (400, non-retryable, fix the timestamps); a 404 ResourceNotFoundException tells the client the stream/fragments do not exist, so SDK error handling, retry policies and alarms that branch on InvalidArgumentException vs ResourceNotFoundException all take the wrong branch, and a caller probing retention boundaries can never distinguish "your end timestamp is too old" from "this stream has no data there".

Fix: the GetHLSStreamingSessionURL handler's input validation for HLSFragmentSelector — add the retention-window check on TimestampRange (and the matching one on StartTimestamp) ahead of the fragment lookup, and have it raise InvalidArgumentException (400) with the message template above, reading the retention window from the stream's state rather than falling through to the no-fragments path.

Traces: kinesisvideoarchivedmedia-hls-session-url-fragment-selector-rules#task#5.

## Evidence
Fixture kinesisvideoarchivedmedia-hls-session-url-fragment-selector-rules, step task#5 (operation GetHLSStreamingSessionURL, service kinesis-video-archived-media), verdict mismatch.

Expected (recorded AWS response): HTTP 400; $.Message = "End timestamp <EndTimestamp epoch millis> is outside of the stream retention period." (recorded instance: "End timestamp 1798441197000 is outside of the stream retention period."); error type InvalidArgumentException.

Actual (emulator): HTTP 404; $headers.x-amzn-errortype = "ResourceNotFoundException"; $.Message = "No fragments found in the stream for the streaming request."

Replay detail: "status: expected 400, got 404; $.Message: value_mismatch; $headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ResourceNotFoundException')". Divergence key: service=kinesis-video-archived-media|GetHLSStreamingSessionURL|status=400->404|keys=$.Message,$headers.x-amzn-errortype,status.

Model evidence: GetHLSStreamingSessionURL errors = ClientLimitExceededException(400), InvalidArgumentException(400), InvalidCodecPrivateDataException(400), MissingCodecPrivateDataException(400), NoDataRetentionException(400), NotAuthorizedException(401), ResourceNotFoundException(404), UnsupportedStreamMediaTypeException(400). ResourceNotFoundException is documented for "a stream that has no fragments within the requested time range", not for an out-of-retention selector.

Note: this is unrelated to the open issue 20261129T042222Z-kinesis-video-archived-media-getimages-echoes-every-image-timestamp-one-millisecond-early.md, which concerns GetImages timestamp rounding.

## Steps to Reproduce
1. Create a Kinesis Video stream with a data-retention period and ingest fragments.
2. Call GetHLSStreamingSessionURL with PlaybackMode ON_DEMAND and an HLSFragmentSelector whose TimestampRange.EndTimestamp is older than the stream's retention window (the start of retention).
3. Observe the emulator answers HTTP 404 with x-amzn-errortype ResourceNotFoundException and Message "No fragments found in the stream for the streaming request."
4. AWS answers HTTP 400 InvalidArgumentException with Message "End timestamp <EndTimestamp epoch millis> is outside of the stream retention period."
5. Replay fixture kinesisvideoarchivedmedia-hls-session-url-fragment-selector-rules, step task#5 to confirm.
