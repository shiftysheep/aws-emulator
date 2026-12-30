Issue-Source: trace-sweep-divergence
Issue-Trace: chime-sdk-messaging-channel-flow-callback-callback-id-length-bound
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: chime-sdk-messaging-channel-flow-callback-callback-id-length-bound chime-sdk-messaging-create-channel-ban-member-arn-length-bound chime-sdk-messaging-delete-channel-message-id-over-length-rejected chime-sdk-messaging-describe-membership-for-user-arn-leading-slash-rejected chime-sdk-messaging-membership-preferences-filter-rule-min-length-bound
Issue-Shape-Id: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Key: chime-sdk-messaging|ChannelFlowCallback|4xx->4xx|$.Code
Issue-Key: chime-sdk-messaging|ChannelFlowCallback|4xx->4xx|$.Message
Issue-Key: chime-sdk-messaging|ChannelFlowCallback|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: chime-sdk-messaging|ChannelFlowCallback|4xx->4xx|status
Issue-Key: chime-sdk-messaging|CreateChannelBan|4xx->4xx|$.Code
Issue-Key: chime-sdk-messaging|CreateChannelBan|4xx->4xx|$.Message
Issue-Key: chime-sdk-messaging|CreateChannelBan|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: chime-sdk-messaging|CreateChannelBan|4xx->4xx|status
Issue-Key: chime-sdk-messaging|DeleteChannelMessage|2xx->4xx|$
Issue-Key: chime-sdk-messaging|DeleteChannelMessage|2xx->4xx|status
Issue-Key: chime-sdk-messaging|DescribeChannelMembershipForAppInstanceUser|4xx->4xx|$.Code
Issue-Key: chime-sdk-messaging|DescribeChannelMembershipForAppInstanceUser|4xx->4xx|$.Message
Issue-Key: chime-sdk-messaging|DescribeChannelMembershipForAppInstanceUser|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: chime-sdk-messaging|DescribeChannelMembershipForAppInstanceUser|4xx->4xx|status
Issue-Key: chime-sdk-messaging|PutChannelMembershipPreferences|4xx->2xx|$.Code
Issue-Key: chime-sdk-messaging|PutChannelMembershipPreferences|4xx->2xx|$.Message
Issue-Key: chime-sdk-messaging|PutChannelMembershipPreferences|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: chime-sdk-messaging|PutChannelMembershipPreferences|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Trace-Services: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Commit: efbcb03cd20c1310656c1ac0eb73090632352e7d

# chime-sdk-messaging refusals answer with the wrong HTTP status and error class

> _Note: this issue was identified against the code base at commit `efbcb03cd20c1310656c1ac0eb73090632352e7d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ChannelFlowCallback

## Description
Five independent defects in which the chime-sdk-messaging emulator reaches a different VERDICT from AWS on the same request: it answers a different HTTP status and a different modeled error shape (or none at all). Each cause below is a separate root cause and must be closed on its own; close all five before submitting.

=== Cause 1 of 5: a channel-flow callback for a message that is not pending is refused 409 ConflictException instead of 400 BadRequestException ===
AWS: Smithy: ChannelFlowCallback (POST /channels/{ChannelArn}?operation=channel-flow-callback) with CallbackId -> CallbackIdType (@length 32..64, @idempotencyToken, required) and ChannelMessage -> ChannelMessageCallback (required); modeled errors include BadRequestException(400) AND ConflictException(409), so the service chooses between them. The recording shows that a callback naming a message that is not in the pending-processing state is refused with HTTP 400, code `BadRequest` (x-amzn-errortype BadRequestException), message:
  `Unable to complete processing of non-pending message for callback id: <CallbackId>, message id: <MessageId>, and channel arn: <ChannelArn>`
Fixed text: `Unable to complete processing of non-pending message for callback id: `, `, message id: `, `, and channel arn: `. The three variable parts come from the request: CallbackId from the body, MessageId from the body's ChannelMessage, and ChannelArn from the URI label. (The recording's concrete values are an example, not part of the template.)
Emulator: HTTP 409, `Code` = `Conflict`, x-amzn-errortype = `ConflictException`, message `The specified channel message is not being processed by a channel flow.` — a fixed sentence that interpolates nothing.
Why: 409 is a retryable/conflict signal in every AWS SDK's default retry classification, while 400 BadRequest is terminal. A channel-flow processor whose callback arrives late now sees a conflict it will retry, instead of a terminal bad-request it should log and drop; and the message carries none of the three identifiers a caller needs to correlate the failure with the callback it sent.
Fix: the ChannelFlowCallback handler's state check for the target message — the non-pending verdict must raise BadRequestException (HTTP 400) with the interpolated message above, not ConflictException.
Traces: chime-sdk-messaging-channel-flow-callback-callback-id-length-bound#task#7 (also #task#8).

=== Cause 2 of 5: CreateChannelBan refuses a malformed MemberArn with 403 ForbiddenException instead of 400 BadRequestException, and words it for the wrong rule ===
AWS: Smithy: CreateChannelBan.MemberArn -> ChimeArn (@required, @length 5..1600, pattern ^arn:[a-z0-9-\.]{1,63}:...:[^/].{0,1023}$); modeled errors include BadRequestException(400) and ForbiddenException(403). Recorded: a MemberArn the service cannot parse as an ARN is refused HTTP 400, `Code` = `BadRequest`, message `An invalid ARN was supplied for the input parameter.` — entirely fixed text, interpolating nothing.
Emulator: HTTP 403, `Code` = `Forbidden`, x-amzn-errortype `ForbiddenException`, message `An invalid app instance user ARN was supplied for the input parameter.`
Why: a client cannot distinguish a malformed input from a denial. 403 drives callers into credential/permission diagnosis and makes SDK retry and alarm policies treat a plain input error as an authorization failure; the request would never succeed no matter what identity made it.
Fix: CreateChannelBan's input validation for MemberArn — an unparseable ARN belongs on the 400 BadRequestException path with AWS's fixed sentence, not on the authorization path.
Traces: chime-sdk-messaging-create-channel-ban-member-arn-length-bound#task#9.

=== Cause 3 of 5: DescribeChannelMembershipForAppInstanceUser has the same two verdicts the other way round — 400 where AWS answers 403 ===
AWS: Smithy: DescribeChannelMembershipForAppInstanceUser (GET /channels/{ChannelArn}?scope=app-instance-user-membership) with AppInstanceUserArn -> ChimeArn (@httpQuery "app-instance-user-arn", required, @length 5..1600, same pattern); modeled errors BadRequestException(400) and ForbiddenException(403). Recorded: an AppInstanceUserArn whose resource part begins with a leading slash (rejected by the ChimeArn pattern's `[^/]`) is refused HTTP 403, `Code` = `Forbidden`, message `An invalid ARN was supplied for the input parameter.` — fixed text, no interpolation.
Emulator: HTTP 400, `Code` = `BadRequest`, x-amzn-errortype `BadRequestException`, message `An invalid app instance user ARN was supplied for the input parameter.`
Why: taken with cause 2, the emulator has AWS's two verdicts for the same class of malformed ARN exactly inverted between these two operations, and uses one invented sentence for both. Callers that branch on status (403 -> stop and re-check the principal; 400 -> correct and re-send) branch wrongly on both operations.
Fix: this operation's ARN validation must raise ForbiddenException (403) with AWS's fixed sentence; both this and cause 2 should route through one shared invalid-ARN refusal that carries the per-operation status AWS uses and AWS's wording (`An invalid ARN was supplied for the input parameter.`), not the `app instance user` variant the crate composes.
Traces: chime-sdk-messaging-describe-membership-for-user-arn-leading-slash-rejected#task#7.

=== Cause 4 of 5: a DeleteChannelMessage AWS accepts is refused 403 ForbiddenException ===
AWS: Smithy: DeleteChannelMessage (DELETE /channels/{ChannelArn}/messages/{MessageId}, success code 204, output Unit) with MessageId -> MessageId (@length 1..128, pattern ^[-_a-zA-Z0-9]*$) and the required ChimeBearer header. Recorded: a delete the bearer is entitled to make answers HTTP 204 with an EMPTY body (`{}` in the fixture's terms) and no error members.
Emulator: HTTP 403 with body `{"__type": "ForbiddenException", "Code": "Forbidden", "Message": "You do not have sufficient access to perform this action."}` — it refuses the delete outright. The step runs after the fixture's over-length-MessageId rejection, so the refusal is reached on a well-formed follow-up delete that the recording shows succeeding. Hypothesis: the authorization gate on the delete path denies a bearer AWS permits (e.g. the message's own sender, or the channel owner) for this message.
Why: the operation does not happen at all. A client deleting its own message gets a permissions error and the message stays in the channel, so state diverges from AWS for every subsequent read (ListChannelMessages, GetChannelMessage) as well — and the 403 sends the caller looking for an IAM/bearer problem that does not exist.
Fix: DeleteChannelMessage's handler and the authorization check it consults — the permitted-caller set for a message delete; the success path must answer 204 with an empty body.
Traces: chime-sdk-messaging-delete-channel-message-id-over-length-rejected#task#7.

=== Cause 5 of 5: PutChannelMembershipPreferences accepts a FilterRule that is not a JSON object, answering 200 where AWS refuses 400 ===
AWS: Smithy: PutChannelMembershipPreferences (PUT /channels/{ChannelArn}/memberships/{MemberArn}/preferences) with Preferences -> ChannelMembershipPreferences, whose PushNotifications -> PushNotificationPreferences carries FilterRule -> FilterRule (string, @length min 1, pattern ^[\s\S]*$, @sensitive); modeled errors include BadRequestException(400). The model constrains the string's length only, so the content rule is recorded behavior only: AWS parses the FilterRule as a JSON filter document and refuses one that does not decode to a JSON object with HTTP 400, `Code` = `BadRequest`, message:
  `Filter rule is invalid: Filter is not an object.`
Fixed text, interpolating nothing.
Emulator: HTTP 200 with the preferences echoed back — no `Code`, no `Message`, no x-amzn-errortype. The invalid FilterRule is stored.
Why: the emulator accepts a configuration AWS rejects, so the divergence is silent: a client that ships a malformed filter rule passes against the emulator, is refused in production, and in the meantime its stored membership preferences hold a rule the service could never have accepted — every later read of those preferences diverges too.
Fix: PutChannelMembershipPreferences' validation of Preferences.PushNotifications.FilterRule — the handler must parse the rule and refuse a non-object document with BadRequestException (400) and AWS's sentence before writing the preferences to state.
Traces: chime-sdk-messaging-membership-preferences-filter-rule-min-length-bound#task#9.

## Evidence
Cause 1 — ChannelFlowCallback, expected 400 / actual 409 (2 steps):
  $.Code: expected 'BadRequest', got 'Conflict'
  $.Message: expected 'Unable to complete processing of non-pending message for callback id: <CallbackId>, message id: <MessageId>, and channel arn: <ChannelArn>' (the recording fills these with its own callback id, message id and channel ARN), got 'The specified channel message is not being processed by a channel flow.'
  $headers.x-amzn-errortype: got 'ConflictException'

Cause 2 — CreateChannelBan, expected 400 / actual 403:
  $.Code: expected 'BadRequest', got 'Forbidden'
  $.Message: expected 'An invalid ARN was supplied for the input parameter.', got 'An invalid app instance user ARN was supplied for the input parameter.'
  $headers.x-amzn-errortype: got 'ForbiddenException'

Cause 3 — DescribeChannelMembershipForAppInstanceUser, expected 403 / actual 400 (the mirror image of cause 2):
  $.Code: expected 'Forbidden', got 'BadRequest'
  $.Message: expected 'An invalid ARN was supplied for the input parameter.', got 'An invalid app instance user ARN was supplied for the input parameter.'
  $headers.x-amzn-errortype: got 'BadRequestException'

Cause 4 — DeleteChannelMessage, expected 204 / actual 403:
  $: expected {} (empty body, 204 No Content), got {'__type': 'ForbiddenException', 'Code': 'Forbidden', 'Message': 'You do not have sufficient access to perform this action.'}

Cause 5 — PutChannelMembershipPreferences, expected 400 / actual 200:
  status: expected 400, got 200
  $.Code: expected 'BadRequest', got None (absent)
  $.Message: expected 'Filter rule is invalid: Filter is not an object.', got None (absent)
  $headers.x-amzn-errortype: expected an error type header, got none

## Steps to Reproduce
Common setup: create an AppInstance and app-instance users via chime-sdk-identity, create a channel, and send each request with `x-amz-chime-bearer: <user ARN>`.

Cause 1: create a channel flow and associate it with the channel, then POST /channels/{ChannelArn}?operation=channel-flow-callback with a 32–64 character CallbackId and a ChannelMessage naming a message that is NOT awaiting channel-flow processing.
  Expected: 400, Code 'BadRequest', 'Unable to complete processing of non-pending message for callback id: <CallbackId>, message id: <MessageId>, and channel arn: <ChannelArn>'.
  Actual: 409, Code 'Conflict', 'The specified channel message is not being processed by a channel flow.'

Cause 2: POST /channels/{ChannelArn}/bans with a MemberArn that is not a parseable ARN.
  Expected: 400, Code 'BadRequest', 'An invalid ARN was supplied for the input parameter.'
  Actual: 403, Code 'Forbidden', 'An invalid app instance user ARN was supplied for the input parameter.'

Cause 3: GET /channels/{ChannelArn}?scope=app-instance-user-membership&app-instance-user-arn=<an ARN whose resource part starts with '/'>.
  Expected: 403, Code 'Forbidden', 'An invalid ARN was supplied for the input parameter.'
  Actual: 400, Code 'BadRequest', 'An invalid app instance user ARN was supplied for the input parameter.'

Cause 4: send a message to the channel, then DELETE /channels/{ChannelArn}/messages/{MessageId} as the bearer entitled to delete it (after first issuing a delete with an over-length MessageId, which is correctly rejected).
  Expected: 204 with an empty body; the message is gone from ListChannelMessages.
  Actual: 403 ForbiddenException 'You do not have sufficient access to perform this action.'; the message remains.

Cause 5: PUT /channels/{ChannelArn}/memberships/{MemberArn}/preferences with Preferences.PushNotifications = {AllowNotifications: FILTERED, FilterRule: "<a non-empty string that is not a JSON object, e.g. a bare scalar>"}.
  Expected: 400, Code 'BadRequest', 'Filter rule is invalid: Filter is not an object.'
  Actual: 200 with the preferences echoed and stored.
