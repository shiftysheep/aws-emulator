Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: chime-sdk-messaging.memberships-for-user-malformed-user-arn-rejected
Issue-Shape-Id: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Key: chime-sdk-messaging.memberships-for-user-malformed-user-arn-rejected|run#19|AssertionError|assert got == ("BadRequestException", _BAD_ARN, 400), (
Issue-Finder-Service: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Trace-Services: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Commit: 50259ecb41579669d9f749649fa38e23c2651277

# ListChannelMembershipsForAppInstanceUser classifies a malformed AppInstanceUserArn as 403 ForbiddenException instead of 400 BadRequestException

> _Note: this issue was identified against the code base at commit `50259ecb41579669d9f749649fa38e23c2651277`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListChannelMembershipsForAppInstanceUser

## Description
One net-new cause in the chime-sdk-messaging emulator, surfaced by one behavioral check.

=== Cause 1 of 1: an AppInstanceUserArn that satisfies the modelled ChimeArn pattern but names no Chime resource is refused as an AUTHORIZATION failure rather than as an input-validation failure ===
Failing check: chime-sdk-messaging.memberships-for-user-malformed-user-arn-rejected

AWS: Smithy (com.amazonaws.chimesdkmessaging#ChimeMessagingService) models ListChannelMembershipsForAppInstanceUser with input member AppInstanceUserArn -> ChimeArn (@httpQuery "app-instance-user-arn", @length 5..1600, pattern ^arn:[a-z0-9-\.]{1,63}:[a-z0-9-\.]{0,63}:[a-z0-9-\.]{0,63}:[a-z0-9-\.]{0,63}:[^/].{0,1023}$) and declares the errors BadRequestException(400), ForbiddenException(403), UnauthorizedClientException(401), ThrottledClientException(429), ServiceFailureException(500), ServiceUnavailableException(503). The model does not state which of those a semantically-invalid ARN takes, so: recorded behavior only for the classification. The recording shows an AppInstanceUserArn that MATCHES the modelled pattern (so it reaches the service) but names no Chime resource type — a five-field arn whose resource part is not `user/<id>` under an AppInstance — refused with HTTP 400, error code `BadRequestException`, message:
  `An invalid ARN was supplied for the input parameter.`
That message is entirely fixed text for this error class: it interpolates no ARN, parameter name, account or region. The surrounding assertions of the check pass in the emulator — reading the user's OWN ARN lists exactly the channel it joined, summarised (Name, Mode=RESTRICTED, Privacy=PUBLIC, membership Type=DEFAULT), and the channel drops out of the listing after DeleteChannelMembership — so the only divergence is how the malformed-ARN request is classified.

Emulator: answers the same request with HTTP 403 and error code `ForbiddenException`, carrying the message `An invalid ARN was supplied for the input parameter.` — the right sentence under the wrong error class and the wrong HTTP status class. Hypothesis: the handler resolves the AppInstanceUserArn through the same lookup that decides whether the bearer may read another user's memberships, so a value it cannot parse into an AppInstance/user pair falls through to that path's access refusal instead of being rejected up front as malformed input.

Why: 4xx sub-classes drive different client behavior. A 403/ForbiddenException tells a caller its credentials or its bearer lack permission — SDK users, retry wrappers and operators then chase an IAM/bearer problem, re-sign, or escalate, when the request simply carried an unparseable ARN that no permission change will fix. Conversely a client that catches BadRequestException to surface a field-level validation error to its user never sees it, and any code or test that branches on the status class (400 = fix the request, 403 = fix the caller) takes the wrong branch. The sentence itself ("An invalid ARN was supplied for the input parameter.") is a validation statement, so the emulator is self-contradictory: a validation message served under an authorization code.

Fix: ListChannelMembershipsForAppInstanceUser's handler and its input validation for chime-sdk-messaging — the ARN check on AppInstanceUserArn must run as input validation BEFORE the access decision and must raise the crate's BadRequestException (HTTP 400) refusal carrying `An invalid ARN was supplied for the input parameter.`, leaving ForbiddenException for a well-formed ARN the bearer may not read. Related but NOT covering this: open issue 20261229T161332Z-chime-sdk-messaging-3-net-new-causes-cross.md (cross-view NextToken code/message, the aws: tag-key message, CreateChannel moderator seeding) and 20261229T211250Z-chime-sdk-messaging-validation-refusals-carry-the-wrong.md (validation MESSAGE wording on other operations, where the status and code already match); neither concerns this operation's choice of error class for a malformed ARN, and closing either does not close this.

Traces: chime-sdk-messaging.memberships-for-user-malformed-user-arn-rejected.

## Evidence
Check chime-sdk-messaging.memberships-for-user-malformed-user-arn-rejected, assertion at line 135 of check_chime_sdk_messaging_memberships_for_user_malformed_user_arn_rejected.py:

  AssertionError: a malformed AppInstanceUserArn answered ('ForbiddenException', 'An invalid ARN was supplied for the input parameter.', 403), expected ('BadRequestException', 'An invalid ARN was supplied for the input parameter.', 400)

Expected (recorded AWS): HTTP 400, code `BadRequestException`, message `An invalid ARN was supplied for the input parameter.`
Actual (emulator):      HTTP 403, code `ForbiddenException`, message `An invalid ARN was supplied for the input parameter.`

The message text matches; only the error code and the HTTP status diverge. The request used an ARN that satisfies the modelled ChimeArn pattern but names no Chime resource (the check's `arn:aws:chime:x:y:z`); the shape of the input, not that literal value, is what matters.

Everything else in the check passes against the emulator: before the membership exists the user's listing is empty; after CreateChannelMembership(Type=DEFAULT) the listing names exactly the one channel with ChannelSummary.Name/Mode/Privacy = (the created name, RESTRICTED, PUBLIC) and AppInstanceUserMembershipSummary.Type = DEFAULT; after DeleteChannelMembership the listing is empty again.

## Steps to Reproduce
1. Via chime-sdk-identity in us-east-1, CreateAppInstance, then CreateAppInstanceUser twice to get a host and a member ARN.
2. CreateChannel (chime-sdk-messaging) with AppInstanceArn=<the app instance>, Mode=RESTRICTED, Privacy=PUBLIC, x-amz-chime-bearer: <host>.
3. CreateChannelMembership(ChannelArn=<channel>, MemberArn=<member>, Type=DEFAULT) with bearer <host>.
4. GET /channels?scope=app-instance-user-memberships&app-instance-user-arn=arn:aws:chime:x:y:z with header x-amz-chime-bearer: <member> — i.e. ListChannelMembershipsForAppInstanceUser with an AppInstanceUserArn that matches the modelled ChimeArn pattern but names no Chime resource type.
   Expected: HTTP 400, code BadRequestException, message "An invalid ARN was supplied for the input parameter."
   Actual:   HTTP 403, code ForbiddenException, same message.
5. Repeat step 4 with the member's own valid ARN to confirm the listing itself works (it does, in both AWS and the emulator).
