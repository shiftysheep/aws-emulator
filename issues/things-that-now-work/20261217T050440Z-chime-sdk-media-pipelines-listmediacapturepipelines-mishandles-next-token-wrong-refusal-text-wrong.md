Issue-Source: trace-sweep-divergence
Issue-Trace: chime-sdk-media-pipelines-list-media-capture-pipelines-next-token-length-bound
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: chime-sdk-media-pipelines-list-media-capture-pipelines-next-token-length-bound chime-sdk-media-pipelines-list-media-capture-pipelines-next-token-pattern
Issue-Shape-Id: com.amazonaws.chimesdkmediapipelines#ChimeSDKMediaPipelinesService
Issue-Key: chime-sdk-media-pipelines|ListMediaCapturePipelines|4xx->4xx|$.Message
Issue-Key: chime-sdk-media-pipelines|ListMediaCapturePipelines|4xx->4xx|$.message
Issue-Key: chime-sdk-media-pipelines|ListMediaCapturePipelines|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: chime-sdk-media-pipelines|ListMediaCapturePipelines|4xx->2xx|$.Code
Issue-Key: chime-sdk-media-pipelines|ListMediaCapturePipelines|4xx->2xx|$.Message
Issue-Key: chime-sdk-media-pipelines|ListMediaCapturePipelines|4xx->2xx|$.RequestId
Issue-Key: chime-sdk-media-pipelines|ListMediaCapturePipelines|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: chime-sdk-media-pipelines|ListMediaCapturePipelines|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.chimesdkmediapipelines#ChimeSDKMediaPipelinesService
Issue-Trace-Services: com.amazonaws.chimesdkmediapipelines#ChimeSDKMediaPipelinesService
Issue-Commit: bcc04f465da6b910f7949164c85499e0c6c65b1f

# ListMediaCapturePipelines mishandles next-token: wrong refusal text, wrong error shape, and one token accepted

> _Note: this issue was identified against the code base at commit `bcc04f465da6b910f7949164c85499e0c6c65b1f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListMediaCapturePipelines

## Description
Three net-new wire divergences, all in ListMediaCapturePipelines' handling of the next-token query parameter. The emulator has ONE pagination-token refusal and applies it everywhere, while AWS distinguishes member validation from token recognition — and in one case it refuses nothing at all. THREE causes, all three must be closed.

Cause 1 of 3 — an unrecognized next-token is refused with the emulator's own wording instead of AWS's.
AWS: Smithy: ListMediaCapturePipelines.NextToken -> String, @httpQuery 'next-token', @length 0..4096, @pattern '.*'; errors include BadRequestException @httpError 400 (members Code: ErrorCode enum, Message, RequestId). Recorded behavior for a token that passes member validation but is not a token this account/collection issued: 400 BadRequestException, $.Code = 'BadRequest', $.Message = 'The provided NextToken is not recognized' — entirely fixed text, nothing interpolated from the request.
Emulator: 400 with $.Message = 'The next-token value is not a valid pagination token.'
Why: a client that keys on AWS's message (or a human reading it) sees a message AWS never emits; the trailing-period, differently-worded text is not the service's contract.
Fix: the ListMediaCapturePipelines handler's pagination-token decoding path, where the not-recognized refusal message is built.
Traces: chime-sdk-media-pipelines-list-media-capture-pipelines-next-token-length-bound#task#1 (cluster also covers chime-sdk-media-pipelines-list-media-capture-pipelines-next-token-pattern#task#2).

Cause 2 of 3 — a next-token that violates the member's @pattern is answered with BadRequestException instead of the framework validation error.
AWS: Smithy: NextToken @pattern '.*' — '.' does not match a newline, so a token containing a line feed fails member validation BEFORE the token is ever decoded. Recorded behavior: 400 with the framework validation body in $.message (lowercase): fixed text "1 validation error detected: Value '<value>' at 'nextToken' failed to satisfy constraint: Member must satisfy regular expression pattern: .*", where <value> is the rejected token from the request and 'nextToken' is the member name; the recording does not assert x-amzn-errortype as BadRequestException.
Emulator: 400 with the Chime error shape instead — $.message is 'The next-token value is not a valid pagination token.' and header x-amzn-errortype is 'BadRequestException'.
Why: member-constraint violations and unrecognized-token conditions are different failures with different bodies and different error types; a client that inspects x-amzn-errortype/validation detail to decide whether to retry with a fresh token versus fix its request is misled, and SDK validation-error parsing finds no validation detail.
Fix: the request-deserialization/validation stage for ListMediaCapturePipelines — enforce NextToken's @pattern and @length as member validation (emitting the shared validation error) before the handler attempts to decode the token.
Traces: chime-sdk-media-pipelines-list-media-capture-pipelines-next-token-pattern#task#1.

Cause 3 of 3 — an unrecognized next-token is ACCEPTED and answered 200.
AWS: as cause 1 — 400 BadRequestException, $.Code 'BadRequest', $.Message 'The provided NextToken is not recognized', with x-amzn-errortype set and a RequestId member in the body.
Emulator: 200 with a normal ListMediaCapturePipelinesResponse body; no Code, no Message, no RequestId, no x-amzn-errortype.
Why: this is a missing refusal, not a wording difference. A client paging with a stale, truncated or foreign token silently receives a page (plausibly page one) instead of an error, so pagination loops can restart or repeat without the client ever learning the token was invalid — data loss or duplication in the caller's traversal.
Fix: the ListMediaCapturePipelines handler's token-recognition check — it must reject every token it did not itself issue for this collection rather than falling through to an unpaged listing. Note that cause 1 and cause 3 are the SAME condition on two different token values, so only a check that covers both values closes this issue.
Traces: chime-sdk-media-pipelines-list-media-capture-pipelines-next-token-pattern#task#3.

Not covered by any open issue: the two open chime-sdk-media-pipelines issues are behavioral findings on the create paths and the control plane and carry no replay key for these steps.

## Evidence
Replay of trace set simparity-wire-aws-v1 (score 78.2%).

Cause 1 — fixture chime-sdk-media-pipelines-list-media-capture-pipelines-next-token-length-bound step task#1 (cluster affected_count 2; also ...next-token-pattern#task#2), ListMediaCapturePipelines: status 400 expected / 400 actual; $.Message value_mismatch — expected 'The provided NextToken is not recognized', actual 'The next-token value is not a valid pagination token.'

Cause 2 — fixture chime-sdk-media-pipelines-list-media-capture-pipelines-next-token-pattern step task#1: status 400/400; $.message value_mismatch — expected "1 validation error detected: Value 'sim2real\ntoken' at 'nextToken' failed to satisfy constraint: Member must satisfy regular expression pattern: .*", actual 'The next-token value is not a valid pagination token.'; $headers.x-amzn-errortype shape_mismatch — expected not asserted as BadRequestException, actual 'BadRequestException'.

Cause 3 — fixture chime-sdk-media-pipelines-list-media-capture-pipelines-next-token-pattern step task#3: status expected 400, actual 200; $.Code missing (expected 'BadRequest'); $.Message missing (expected 'The provided NextToken is not recognized'); $.RequestId missing; $headers.x-amzn-errortype missing.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Cause 1: GET /sdk-media-capture-pipelines?next-token=<a 4096-char token that satisfies the member constraints but was never issued> — expect 400 BadRequestException with Message 'The provided NextToken is not recognized'.
3. Cause 2: GET /sdk-media-capture-pipelines with next-token containing a literal newline — expect the shared validation error in $.message naming member 'nextToken' and pattern '.*', not the pagination-token refusal and not x-amzn-errortype BadRequestException.
4. Cause 3: GET /sdk-media-capture-pipelines?next-token=<another unissued token> — the emulator answers 200 with a page; AWS answers 400 BadRequest 'The provided NextToken is not recognized'.
