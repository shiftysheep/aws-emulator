Issue-Source: trace-sweep-divergence
Issue-Trace: kinesisvideoarchivedmedia-get-dash-streaming-session-url-live-and-ondemand
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: kinesisvideoarchivedmedia-get-dash-streaming-session-url-live-and-ondemand
Issue-Shape-Id: com.amazonaws.kinesisvideoarchivedmedia#AWSAcuityReader
Issue-Key: kinesis-video-archived-media|GetDASHStreamingSessionURL|4xx->4xx|$.Message
Issue-Key: kinesis-video-archived-media|GetDASHStreamingSessionURL|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: kinesis-video-archived-media|GetDASHStreamingSessionURL|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.kinesisvideoarchivedmedia#AWSAcuityReader
Issue-Trace-Services: com.amazonaws.kinesisvideoarchivedmedia#AWSAcuityReader
Issue-Commit: 5e44e61bd6d95ba49e910eafd272ce26a0e8e585

# GetDASHStreamingSessionURL refuses an empty timestamp range with InvalidArgumentException instead of 404 ResourceNotFoundException

> _Note: this issue was identified against the code base at commit `5e44e61bd6d95ba49e910eafd272ce26a0e8e585`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDASHStreamingSessionURL

## Description
One cause.

Cause 1 of 1: an ON_DEMAND/LIVE_REPLAY DASH session whose DASHFragmentSelector.TimestampRange selects no fragments is refused as a bad parameter instead of being reported as "nothing to play".

AWS: Smithy (service-com-amazonaws-kinesisvideoarchivedmedia-awsacuityreader): GetDASHStreamingSessionURL errors include ResourceNotFoundException (httpError 404) and InvalidArgumentException (httpError 400). ResourceNotFoundException's own documentation states the rule for this operation verbatim: "GetHLSStreamingSessionURL and GetDASHStreamingSessionURL throw this error if a session with a PlaybackMode of ON_DEMAND or LIVE_REPLAY is requested for a stream that has no fragments within the requested time range, or if a session with a PlaybackMode of LIVE is requested for a stream that has no fragments within the last 30 seconds." So when the stream exists but the requested DASHTimestampRange yields no fragments, the answer is HTTP 404 with x-amzn-errortype naming ResourceNotFoundException and a Message whose text is fixed for this error class: "No fragments found in the stream for the streaming request." (no variable parts — no timestamps, stream name or ids are interpolated). The recorded response also carries the error type in its qualified form, `ResourceNotFoundException:https://kinesisvideo.amazonaws.com/doc/2017-09-30/` (code, then the service's doc-namespace shape id). InvalidArgumentException is modelled only for "a specified parameter exceeds its restrictions, is not supported, or can't be used" — a well-formed timestamp range that happens to contain no retained media is not that; the model places no retention-window constraint on DASHTimestampRange$StartTimestamp/EndTimestamp (their only stated rules are EndTimestamp later than StartTimestamp, within 24 hours of it, and in the past for SERVER_TIMESTAMP selection).

Emulator: answers HTTP 400 with x-amzn-errortype `InvalidArgumentException` (bare, with no `:<doc-namespace>` suffix) and Message "End timestamp <epoch-millis> is outside of the stream retention period." — i.e. it applies a retention-window precondition to the requested end timestamp and reports the empty result as a caller parameter error. The epoch-millis value in that message is the request's own EndTimestamp, so the whole sentence is emulator-authored prose AWS does not emit for this operation.

Why: a client branches on these two outcomes in opposite directions. 404/ResourceNotFoundException means "the stream is fine, this window simply has no media" — players widen the window, fall back to LIVE, or report an empty session and keep polling. 400/InvalidArgumentException is a non-retryable caller bug: SDK retry policies do not retry it and well-behaved players surface it as a configuration/validation failure. Any ON_DEMAND playback request over a window older (or newer) than the retained fragments therefore hard-fails against the emulator where AWS would report an empty session, and code that catches ResourceNotFoundException to implement that fallback never sees it.

Fix: the GetDASHStreamingSessionURL handler's fragment-selection path in the kinesis-video-archived-media crate — remove the retention-window precondition on the requested end timestamp and instead let the selector run, returning ResourceNotFoundException (404, fixed message "No fragments found in the stream for the streaming request.") when the selection is empty; keep InvalidArgumentException only for the modelled parameter faults. The same path must emit the error type in the qualified `<Code>:https://kinesisvideo.amazonaws.com/doc/2017-09-30/` form the recording shows. GetHLSStreamingSessionURL shares the documented rule and should be checked for the same precondition.

Traces: kinesisvideoarchivedmedia-get-dash-streaming-session-url-live-and-ondemand#task#6 (status: expected 404, got 400; $.Message value_mismatch; $headers.x-amzn-errortype shape_mismatch).

## Evidence
Fixture kinesisvideoarchivedmedia-get-dash-streaming-session-url-live-and-ondemand, step task#6, operation GetDASHStreamingSessionURL (POST /getDASHStreamingSessionURL).

Expected (recorded AWS response):
  HTTP 404
  x-amzn-errortype: ResourceNotFoundException:https://kinesisvideo.amazonaws.com/doc/2017-09-30/
  { "Message": "No fragments found in the stream for the streaming request." }

Actual (emulator):
  HTTP 400
  x-amzn-errortype: InvalidArgumentException
  { "Message": "End timestamp 1798155974000 is outside of the stream retention period." }

Replay detail, verbatim:
  status: expected 404, got 400
  $.Message: value_mismatch (expected 'No fragments found in the stream for the streaming request.', got 'End timestamp 1798155974000 is outside of the stream retention period.')
  $headers.x-amzn-errortype: shape_mismatch (expected 'ResourceNotFoundException:https://kinesisvideo.amazonaws.com/doc/2017-09-30/', got 'InvalidArgumentException')

Message anatomy: AWS's message for this error class is entirely fixed text, "No fragments found in the stream for the streaming request." The emulator's message is not an AWS message at all; its only non-fixed part (1798155974000) is the request's own DASHFragmentSelector.TimestampRange.EndTimestamp in epoch milliseconds, which is a per-run value and not a requirement.

Model citations: GetDASHStreamingSessionURL errors = [ClientLimitExceededException 400, InvalidArgumentException 400, InvalidCodecPrivateDataException 400, MissingCodecPrivateDataException 400, NoDataRetentionException 400, NotAuthorizedException 401, ResourceNotFoundException 404, UnsupportedStreamMediaTypeException 400]; ResourceNotFoundException doc assigns the no-fragments-in-requested-range case to this operation explicitly.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. Fixture kinesisvideoarchivedmedia-get-dash-streaming-session-url-live-and-ondemand, step task#6: against a stream that exists and has data retention, POST /getDASHStreamingSessionURL with PlaybackMode ON_DEMAND (or LIVE_REPLAY) and a DASHFragmentSelector.TimestampRange whose StartTimestamp/EndTimestamp select no retained fragments (e.g. an end timestamp beyond the stream's retained media).
3. Observe HTTP 400 with x-amzn-errortype 'InvalidArgumentException' and Message 'End timestamp <epoch-millis> is outside of the stream retention period.'
4. Expected: HTTP 404 with x-amzn-errortype 'ResourceNotFoundException:https://kinesisvideo.amazonaws.com/doc/2017-09-30/' and Message 'No fragments found in the stream for the streaming request.'
