Issue-Source: trace-sweep-divergence
Issue-Trace: kinesis-video-signaling-signaling-member-length-and-enum-limits
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: kinesis-video-signaling-signaling-member-length-and-enum-limits
Issue-Shape-Id: com.amazonaws.kinesisvideosignaling#AWSAcuitySignalingService
Issue-Key: kinesis-video-signaling|GetIceServerConfig|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: kinesis-video-signaling|SendAlexaOfferToMaster|4xx->4xx|$headers.x-amzn-errortype
Issue-Finder-Service: com.amazonaws.kinesisvideosignaling#AWSAcuitySignalingService
Issue-Trace-Services: com.amazonaws.kinesisvideosignaling#AWSAcuitySignalingService
Issue-Commit: d06920fddfbdf5fda228c6f362ed72409b6bf860

# Input validation errors return unmodeled BadRequestException error type

> _Note: this issue was identified against the code base at commit `d06920fddfbdf5fda228c6f362ed72409b6bf860`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetIceServerConfig

## Description
The Kinesis Video Signaling emulator rejects constraint-violating requests with the right HTTP status (400) but serializes them as an error type that the service does not model at all: `BadRequestException`. awsJson/restJson1 clients dispatch on the `x-amzn-errortype` header (and on the `__type`/`code` field of the body), so an error type outside the operation's modeled error set is unmodelable and falls through every typed catch block. There are 2 causes in this bundle, one per affected operation.

Cause 1 of 2: GetIceServerConfig input-constraint rejection carries the wrong error type.
  AWS: Smithy model services/service-com-amazonaws-kinesisvideosignaling-awsacuitysignalingservice/smithy-model/com-amazonaws-kinesisvideosignaling-awsacuitysignalingservice.json binds GetIceServerConfig (POST /v1/get-ice-server-config, success 200) to exactly six errors: ClientLimitExceededException (400), InvalidArgumentException (400), InvalidClientException (400), NotAuthorizedException (401), ResourceNotFoundException (404), SessionExpiredException (400). BadRequestException is not among them and is not a shape in the model. A violation of a member constraint - GetIceServerConfigRequest.ChannelARN @required, @length(1,1024), @pattern ^arn:aws:kinesisvideo:[a-z0-9-]+:[0-9]+:[a-z]+/[a-zA-Z0-9_.-]+/[0-9]+$; ClientId/Username @length(1,256), @pattern ^[a-zA-Z0-9_.-]+$; Service enum with the single value TURN - is the InvalidArgumentException case, documented as "The value for this input parameter is invalid." So AWS answers HTTP 400 with `x-amzn-ErrorType: InvalidArgumentException` and a body whose `__type` is `com.amazonaws.kinesisvideosignaling#InvalidArgumentException` and whose `Message` carries the constraint text. Message rule: the fixed text is AWS's standard constraint-violation template, "<n> validation error(s) detected: Value '<value>' at '<memberName>' failed to satisfy constraint: <constraint phrase>" - the variable parts (<n>, the rejected <value>, the lowerCamel <memberName> such as channelARN/clientId/username/service, and the constraint phrase's limit or pattern, e.g. "Member must satisfy regular expression pattern: ^[a-zA-Z0-9_.-]+$" or "Member must have length less than or equal to 256") all come from the request and the member's modeled constraint. The recorded response asserts the error-type shape only (the message body is redacted as <shaped-not-asserted>), so the message template above is grounded in the model's constraints plus AWS's documented validation wording, not in a recorded literal; Hypothesis: for the Service enum the service may instead reject with the enum-value phrase "Member must satisfy enum value set: [TURN]".
  Emulator: replies HTTP 400 - the status is right - but with `$headers.x-amzn-errortype: BadRequestException`, an error type bound to no operation in this service. Replay verdict: shape_mismatch on $headers.x-amzn-errortype (expected a modeled error type, got 'BadRequestException'). Two recorded steps of the same fixture cluster here.
  Why: a client that catches InvalidArgumentException (or switches on the modeled error union) sees an unknown/unmodeled error instead, so retry classification and error branching both misfire: the SDK surfaces a generic service exception, the caller cannot read which member was invalid, and code that distinguishes InvalidArgumentException from SessionExpiredException/ClientLimitExceededException on the same 400 status cannot tell them apart at all.
  Fix: the GetIceServerConfig handler's input validation and the service's error serializer - the validation failure must raise the modeled InvalidArgumentException shape so the serializer emits its error type in `x-amzn-ErrorType` and `__type`, instead of a generic 400 BadRequestException envelope.
  Traces: kinesis-video-signaling-signaling-member-length-and-enum-limits#task#5 (cluster also covers #task#6).

Cause 2 of 2: SendAlexaOfferToMaster input-constraint rejection carries the wrong error type.
  AWS: Smithy model, same file: SendAlexaOfferToMaster (POST /v1/send-alexa-offer-to-master, success 200) binds exactly four errors: ClientLimitExceededException (400), InvalidArgumentException (400), NotAuthorizedException (401), ResourceNotFoundException (404). BadRequestException is again not modeled. SendAlexaOfferToMasterRequest members ChannelARN (@required, @length(1,1024), @pattern ^arn:aws:kinesisvideo:...), SenderClientId (@required, @length(1,256), @pattern ^[a-zA-Z0-9_.-]+$) and MessagePayload (@required, @length(1,10000), @pattern ^[a-zA-Z0-9+/=]+$) are the constrained inputs, so a length/pattern/required violation is the InvalidArgumentException (400) case, with `x-amzn-ErrorType: InvalidArgumentException`, `__type: com.amazonaws.kinesisvideosignaling#InvalidArgumentException`, and the same constraint-violation message template (fixed text as above; <memberName> here being channelARN/senderClientId/messagePayload and the limit/pattern taken from the violated member).
  Emulator: replies HTTP 400 with `$headers.x-amzn-errortype: BadRequestException`. Replay verdict: shape_mismatch on $headers.x-amzn-errortype (expected a modeled error type, got 'BadRequestException').
  Why: identical client impact - the Alexa offer path's validation failure is not catchable as InvalidArgumentException, so a caller cannot distinguish a malformed MessagePayload from throttling or an authorization failure and will treat a permanent input defect as an opaque service error (and may retry it).
  Fix: the SendAlexaOfferToMaster handler's input validation plus the shared error serializer for this service - same root cause as Cause 1, so both operations should raise modeled error shapes rather than a generic BadRequestException.
  Traces: kinesis-video-signaling-signaling-member-length-and-enum-limits#task#8.

Not covered by the one open issue for this service, 20261222T190422Z-kinesis-video-signaling-geticeserverconfig-relay-uris-name-a-loopback-authority-on.md, which is about the relay URI authority in successful 200 responses and owns the two 200-status clusters in this replay; it carries no replay key for the 400 error-type steps filed here.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up=true, 21 steps, 16 passed, 5 mismatched, score 76.2%).

Cause 1 - fixture kinesis-video-signaling-signaling-member-length-and-enum-limits, step task#5 (cluster also covers task#6), operation GetIceServerConfig:
  expected_status 400 / actual_status 400
  detail: $headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'BadRequestException')
  Expected: an error type from the operation's modeled set - for a member-constraint violation, InvalidArgumentException (httpError 400), i.e. x-amzn-ErrorType: InvalidArgumentException with body __type com.amazonaws.kinesisvideosignaling#InvalidArgumentException and a Message of the form "<n> validation error(s) detected: Value '<value>' at '<memberName>' failed to satisfy constraint: <limit-or-pattern phrase>".
  Actual: x-amzn-errortype: BadRequestException - a shape that does not exist in com.amazonaws.kinesisvideosignaling and is bound to no operation.

Cause 2 - fixture kinesis-video-signaling-signaling-member-length-and-enum-limits, step task#8, operation SendAlexaOfferToMaster:
  expected_status 400 / actual_status 400
  detail: $headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'BadRequestException')
  Expected: InvalidArgumentException (httpError 400) for a violation of ChannelARN/SenderClientId/MessagePayload constraints; Actual: BadRequestException.

Model evidence (smithy_query, services/service-com-amazonaws-kinesisvideosignaling-awsacuitysignalingservice/smithy-model/com-amazonaws-kinesisvideosignaling-awsacuitysignalingservice.json):
  GetIceServerConfig errors = [ClientLimitExceededException 400, InvalidArgumentException 400, InvalidClientException 400, NotAuthorizedException 401, ResourceNotFoundException 404, SessionExpiredException 400]
  SendAlexaOfferToMaster errors = [ClientLimitExceededException 400, InvalidArgumentException 400, NotAuthorizedException 401, ResourceNotFoundException 404]
  InvalidArgumentException: structure, errorKind client, httpError 400, member Message -> ErrorMessage, doc "The value for this input parameter is invalid."
  No BadRequestException shape exists in this model.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay fixture kinesis-video-signaling-signaling-member-length-and-enum-limits.
3. Cause 1 - at step task#5 (and task#6), POST /v1/get-ice-server-config with a GetIceServerConfigRequest that violates a modeled member constraint (e.g. a ChannelARN that does not match ^arn:aws:kinesisvideo:[a-z0-9-]+:[0-9]+:[a-z]+/[a-zA-Z0-9_.-]+/[0-9]+$, a ClientId/Username longer than 256 chars or containing a character outside [a-zA-Z0-9_.-], or a Service value other than TURN). Observe HTTP 400 with response header x-amzn-errortype: BadRequestException; expected x-amzn-ErrorType: InvalidArgumentException (and body __type com.amazonaws.kinesisvideosignaling#InvalidArgumentException).
4. Cause 2 - at step task#8, POST /v1/send-alexa-offer-to-master with a SendAlexaOfferToMasterRequest violating a modeled constraint (MessagePayload outside ^[a-zA-Z0-9+/=]+$ or longer than 10000, SenderClientId outside ^[a-zA-Z0-9_.-]+$ or longer than 256, malformed/absent ChannelARN). Observe HTTP 400 with x-amzn-errortype: BadRequestException; expected InvalidArgumentException.
5. In both cases assert that x-amzn-ErrorType names one of the operation's modeled errors and that the body's __type/Message match the InvalidArgumentException shape.

## Resolution

Both causes are ONE root cause in one component, as this report says. A request that breaks a
modelled input-member constraint this endpoint applies is now refused under the error shape the
model declares for an invalid input value - `InvalidArgumentException`, httpError 400, a
service-common error of both operations - whichever layer of the endpoint notices the value
first, because a restJson1 client resolves the failure's shape from `x-amzn-errortype` and can
resolve only a shape its model declares. `src/service/body_rejection.rs` announces the shared
body validator's refusal under that shape and keeps the validator's own class selection and its
one fixed sentence; the status, the sentence `Invalid request body` under the lowercase
`message` member, the absent `__type` and the bare-name header form are all unchanged, and the
service's own layers already named that shape for the same class.

The report's claim that the body should carry `__type` and AWS's `<n> validation error(s)
detected: ...` template is NOT followed: the corpus asserts `$.message` literally as `Invalid
request body` for these steps (it reported `$.message: value_mismatch` when this emulator served
that template - report 20261127T095945Z), that member matches, and under restJson1 the shape
travels in the header rather than in a body discriminator.

Residual replay key, recorded here so a later sweep does not read it as a regression: both
`...|4xx->4xx|$headers.x-amzn-errortype` keys still report `shape_mismatch`. The corpus masks the
recorded header (`expected '<shaped-not-asserted>'`), and the verdict does not track the error
IDENTITY: SIX distinct values have now been served on this key and every one reports
`shape_mismatch` - `BadRequestException`, `BadRequestException:http://internal.amazon.com/coral/com.amazonaws.kinesisvideosignaling/`
(20261213T015420Z), `InvalidArgumentException` with that same locator (20261215T195408Z), the
bare `InvalidArgumentException` (20261217T202116Z, measured again after this change) and the
Smithy shape-id form `com.amazonaws.kinesisvideosignaling#InvalidArgumentException` (measured
here). The status, the body member and the sentence of those steps match and are reported as
matching, so what is left is a header value the corpus does not disclose and that no choice of
error type reproduces; the model is then the only thing that decides it, and it admits only a
shape it declares. A future sweep re-filing this key should change the behaviour only on
evidence that is not another untried spelling of the same header.
