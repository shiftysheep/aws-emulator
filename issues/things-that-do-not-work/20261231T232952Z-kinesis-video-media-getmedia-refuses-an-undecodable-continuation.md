Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kinesis-video-media.get-media-continuation-token-over-max-length-rejected
Issue-Shape-Id: com.amazonaws.kinesisvideomedia#AWSAcuityInletService
Issue-Key: kinesis-video-media.get-media-continuation-token-over-max-length-rejected|run#19|AssertionError|assert got == ("InvalidArgumentException", f"Invalid version : {at_limit}"), (
Issue-Finder-Service: com.amazonaws.kinesisvideomedia#AWSAcuityInletService
Issue-Trace-Services: com.amazonaws.kinesisvideomedia#AWSAcuityInletService
Issue-Commit: 43093393a157410c8e82ab26357d5b55c1b0e5c8

# kinesis-video-media: GetMedia refuses an undecodable CONTINUATION_TOKEN with the fixed sentence "Illegal embedded sign character" instead of "Invalid version :  <token>"

> _Note: this issue was identified against the code base at commit `43093393a157410c8e82ab26357d5b55c1b0e5c8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetMedia

## Description
Cause 1 of 1: GetMedia words the refusal of a StartSelector$ContinuationToken it cannot decode with the wrong sentence. Failing check: kinesis-video-media.get-media-continuation-token-over-max-length-rejected.

AWS: StartSelector$ContinuationToken is modelled `@length(min:1,max:128)` with `pattern ^[a-zA-Z0-9_\.\-]+$` (Smithy: com.amazonaws.kinesisvideomedia#ContinuationToken), and GetMedia declares InvalidArgumentException (HTTP 400, "The value for this input parameter is invalid") among its errors. A continuation token is a value the service ISSUES and encodes, carrying a version field first; a token that satisfies the modelled length and pattern but is not one the service minted therefore fails on the first field that does not read — its VERSION — and Kinesis Video Streams refuses it with InvalidArgumentException whose message is the version-read sentence. That sentence's fixed text is `Invalid version :  ` (one space before the colon, TWO spaces after it) followed by one variable part: the token exactly as the request sent it. The recorded behavior shows this for a 128-character token (the value at the modelled maximum): code InvalidArgumentException, message `Invalid version :  ` + the presented token. It is the same wording this crate already uses for the sibling member whose version cannot be read (AfterFragmentNumber, `invalid_fragment_number_version`), which is consistent with both being a failure to read an issued identifier's version field.

Emulator: the handler refuses every undecodable continuation token with a single fixed constant, `UNDECODABLE_CONTINUATION_TOKEN_MESSAGE = "Illegal embedded sign character"`, and carries nothing from the request. Replay observed code/message `('InvalidArgumentException', 'Illegal embedded sign character')` where `('InvalidArgumentException', 'Invalid version :  1111...1' )` (the 128-character token) was required. The error CODE and the 400 status are correct; only the message diverges. The constant's own doc states the choice deliberately ("The whole message is fixed: no part of it comes from the request"), so this is a wrong requirement written into the crate, not a slip.

Why: a client that discriminates GetMedia refusals by message — all six refusal conditions here share the single class InvalidArgumentException, so the message is the only discriminator — cannot tell an unreadable-token refusal from any other invalid argument, and cannot echo back WHICH token it presented, because the emulator's sentence carries no value from the request. Resumption logic that distinguishes "this token is not mine to decode" (re-start from EARLIEST/NOW) from a throttle or an expired credential takes the wrong branch, and log/assertion comparisons against AWS's sentence fail. It also blocks the rest of this check: the 129-character case, which must be refused on length, is never reached.

Fix: the GetMedia handler's continuation-token refusal — replace the fixed `UNDECODABLE_CONTINUATION_TOKEN_MESSAGE` with the version-read sentence rendered over the token the request carried, i.e. the same message builder the handler already uses for an unreadable AfterFragmentNumber version, so the two statements of one rule cannot drift. Nothing about the status (400) or the class (InvalidArgumentException) changes.

Traces: the failing check kinesis-video-media.get-media-continuation-token-over-max-length-rejected, which creates a stream, waits for ACTIVE, resolves the GET_MEDIA endpoint and calls GetMedia with StartSelectorType=CONTINUATION_TOKEN and a 128-character token. Citations: services/service-com-amazonaws-kinesisvideomedia-awsacuityinletservice/src/ops/get_media.rs:234-242 (the fixed constant) and :251-264 (`invalid_fragment_number_version`, the correct sentence form already present in the same file). Related but distinct open issues on this operation that do NOT cover this message: 20261228T213435Z-kinesis-video-media-getmedia-maintainability--r8.md (a doc-link defect) and 20261229T160451Z-kinesis-video-media-kms-kinesis-video-media-getmedia-on-a-cmk-stream.md (missing KMS error tags).

## Evidence
Expected (AWS, from the recorded refusal and the model):
  HTTP 400
  Error.Code    = "InvalidArgumentException"
  Error.Message = "Invalid version :  <token>"
    fixed text:    "Invalid version :  " (space, colon, two spaces)
    variable part: <token> = StartSelector.ContinuationToken exactly as the request sent it
                   (in the check, a 128-character string of '1')

Actual (emulator):
  HTTP 400
  Error.Code    = "InvalidArgumentException"
  Error.Message = "Illegal embedded sign character"   <- fixed, carries no request value

Replay assertion:
  AssertionError: a 128-character token should pass the length bound and fail decoding;
  got ('InvalidArgumentException', 'Illegal embedded sign character')

Source of the wrong text — services/service-com-amazonaws-kinesisvideomedia-awsacuityinletservice/src/ops/get_media.rs:242:
  pub const UNDECODABLE_CONTINUATION_TOKEN_MESSAGE: &str = "Illegal embedded sign character";

The correct sentence form, already in the same file at :262-264:
  fn invalid_fragment_number_version(after: &str) -> GetMediaError {
      invalid_argument(format!("Invalid version :  {after}"))
  }

Model (com.amazonaws.kinesisvideomedia): StartSelector$ContinuationToken -> ContinuationToken,
@length min 1 max 128, pattern ^[a-zA-Z0-9_\.\-]+$; GetMedia errors include
InvalidArgumentException (httpError 400).

Not reached because of the above: the same check's second assertion, that a 129-character
token is refused ValidationException "1 validation error detected: Value at
'startSelector.continuationToken' failed to satisfy constraint: Member must have length less
than or equal to 128".

## Steps to Reproduce
1. kinesisvideo.CreateStream(StreamName=<new name>, DataRetentionInHours=1); poll DescribeStream until Status == ACTIVE.
2. kinesisvideo.GetDataEndpoint(StreamName=<name>, APIName="GET_MEDIA") and point a kinesis-video-media client at the returned DataEndpoint.
3. Confirm the control path works: GetMedia(StreamName=<name>, StartSelector={"StartSelectorType": "EARLIEST"}) answers HTTP 200.
4. Call GetMedia(StreamName=<name>, StartSelector={"StartSelectorType": "CONTINUATION_TOKEN", "ContinuationToken": "1"*128}) — a value at the modelled maximum length and matching the modelled pattern, so it passes validation and fails only as a token the service did not mint.
5. Observe the ClientError: code InvalidArgumentException, message "Illegal embedded sign character". AWS answers InvalidArgumentException with "Invalid version :  " followed by the token the request sent.
6. (Blocked by step 5) Call the same with "1"*129 and observe the length refusal ValidationException.
