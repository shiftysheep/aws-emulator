Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: chime-sdk-messaging.list-channel-bans-token-of-another-channel-rejected chime-sdk-messaging.list-channels-token-of-another-app-instance-rejected chime-sdk-messaging.list-sub-channels-token-of-another-channel-rejected chime-sdk-messaging.search-channels-token-of-another-search-rejected chime-sdk-messaging.user-memberships-token-of-another-user-rejected chime-sdk-messaging.tag-channel-with-aws-prefixed-key-rejected chime-sdk-messaging.create-channel-moderator-arns-listed-as-moderators
Issue-Shape-Id: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Key: chime-sdk-messaging.list-channel-bans-token-of-another-channel-rejected|run#19|AssertionError|assert got == (
Issue-Key: chime-sdk-messaging.list-channels-token-of-another-app-instance-rejected|run#13|AssertionError|assert got == (
Issue-Key: chime-sdk-messaging.list-sub-channels-token-of-another-channel-rejected|run#19|AssertionError|assert got == (
Issue-Key: chime-sdk-messaging.search-channels-token-of-another-search-rejected|run#17|AssertionError|assert got == (
Issue-Key: chime-sdk-messaging.user-memberships-token-of-another-user-rejected|run#18|AssertionError|assert got == (
Issue-Key: chime-sdk-messaging.tag-channel-with-aws-prefixed-key-rejected|run#16|AssertionError|assert got == ("BadRequestException", "Tag keys cannot contain system tags starting with aws:"), (
Issue-Key: chime-sdk-messaging.create-channel-moderator-arns-listed-as-moderators|run#17|AssertionError|assert set(listed) == {keeper, warden}, (
Issue-Finder-Service: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Trace-Services: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Commit: 8b268fd3e6bb7f149e97a500f5878be1098455c6

# chime-sdk-messaging: 3 net-new causes — cross-view NextToken refused as BadRequestException instead of ValidationException on five listings, the reserved aws: tag-key refusal message, and CreateChannel seeding the bearer as a moderator alongside ModeratorArns

> _Note: this issue was identified against the code base at commit `8b268fd3e6bb7f149e97a500f5878be1098455c6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListChannels

## Description
Three independent defects in the chime-sdk-messaging emulator, surfaced by seven behavioral checks. Each cause below is a separate root cause and must be closed on its own; close all three before submitting.

=== Cause 1 of 3: a NextToken presented against a different view is refused with the wrong error code AND the wrong message, on all five paginated listings ===
Failing checks: chime-sdk-messaging.list-channel-bans-token-of-another-channel-rejected, chime-sdk-messaging.list-channels-token-of-another-app-instance-rejected, chime-sdk-messaging.list-sub-channels-token-of-another-channel-rejected, chime-sdk-messaging.search-channels-token-of-another-search-rejected, chime-sdk-messaging.user-memberships-token-of-another-user-rejected

AWS: recorded behavior only — the Smithy model binds NextToken on ListChannelBans, ListChannels, ListSubChannels, SearchChannels and ListChannelMembershipsForAppInstanceUser (member NextToken, @length 0..2048, @sensitive, with @paginated inputToken/outputToken=NextToken) and declares the operation's errors as BadRequestException(400), ForbiddenException(403), UnauthorizedClientException(401), ThrottledClientException(429), ServiceFailureException(500), ServiceUnavailableException(503) — it does NOT model the code AWS actually returns here. The recordings show AWS refusing a continuation token whose request parameters no longer match the view the token was issued for with HTTP 400 and error code `ValidationException`, message:
  `Pagination token exception in operation '<OperationName>': filter parameters changed in the request`
Fixed text: `Pagination token exception in operation '` + `': filter parameters changed in the request`. The one variable part is <OperationName>, the name of the operation the token is being presented to, taken from the request — the recordings show `ListChannelBans`, `ListChannels`, `ListSubChannels`, `SearchChannels` and `ListChannelMembershipsForAppInstanceUser` respectively. No ARN, user name, channel name or token value appears in the message. The view a token is bound to is the whole set of view-selecting parameters of that listing: ChannelArn for ListChannelBans and ListSubChannels, AppInstanceArn (plus Privacy) for ListChannels, the Fields filter (e.g. the MEMBERS values) for SearchChannels, and AppInstanceUserArn/bearer for ListChannelMembershipsForAppInstanceUser.

Emulator: all five refuse with error code `BadRequestException` and a message of its own invention — `NextToken does not resume this view: it was issued for a different ban view` (ListChannelBans), `... for a different channel view` (ListChannels and SearchChannels), `... for a different sub-channel view` (ListSubChannels), `... for a different membership view` (ListChannelMembershipsForAppInstanceUser). The detection is correct — the token IS refused, and the checks confirm the token still resumes its own view afterwards and the other view is unaffected — only the error code and the message diverge.

Why: a client distinguishes a stale/foreign pagination token from a malformed request by the error code. Code `BadRequestException` is the same code the service uses for ordinary input validation, so a paging loop that catches `ValidationException` to restart its walk from the first page never fires and the error escapes as a generic bad request; conversely, retry/alarm logic keyed on BadRequestException now trips on an ordinary token mismatch. The invented message also makes log-matching and error-message assertions fail.

Fix: the crate's one shared pagination-token refusal (the helper that decides a token does not belong to the requested view) must emit the `ValidationException` code with the `Pagination token exception in operation '<OperationName>': filter parameters changed in the request` message, parameterized by the operation name, and the five listing handlers (list_channel_bans, list_channels, list_sub_channels, search_channels, list_channel_memberships_for_app_instance_user) must route through it rather than mapping the mismatch onto their own BadRequestException sentence. Because the code is not in the model's error list for these operations, the error serializer also needs to be able to emit it (HTTP 400, `ValidationException`).

=== Cause 2 of 3: TagResource's reserved `aws:` tag-key refusal carries the wrong message ===
Failing check: chime-sdk-messaging.tag-channel-with-aws-prefixed-key-rejected

AWS: recorded behavior only for the wording — the model binds TagResource(ResourceARN, Tags: TagList @length 1..50) with BadRequestException(400) among its errors and says nothing about reserved key namespaces. The recording shows AWS refusing a TagResource whose Tags contains a key in the reserved `aws:` namespace with HTTP 400, error code `BadRequestException`, message:
  `Tag keys cannot contain system tags starting with aws:`
That message is entirely fixed text — it interpolates no key, ARN or value. The check also confirms the whole request is rejected atomically (the unreserved `colour` key in the same request is not applied) and that a key merely resembling the namespace, `awsx:reserved`, is accepted, so the rule is a prefix test on exactly `aws:`.

Emulator: refuses with the right code and status but the message `Caller is an end user and not allowed to mutate system tags`, which is a different error class (a caller-authorization statement) worded for a different rule.

Why: the error message is part of the contract a client reads and asserts on; a caller told it is "an end user and not allowed to mutate system tags" will look for a permissions/credential problem rather than correcting the tag key it sent, and message-matching code breaks. Note the already-open sibling issues 20261226T024348Z-chime-sdk-identity-createappinstance-validation.md, 20261226T024348Z-chime-sdk-identity-untagresource-validation.md and 20261226T033351Z-chime-sdk-messaging-createchannelflow-validation--r2.md concern which paths apply the reserved-key rule at all; none of them covers the WORDING of the refusal that TagResource does emit, which is this cause.

Fix: the chime-sdk-messaging TagResource validation (the crate's one reserved-tag-key refusal and the sentence it carries) must emit AWS's wording for this error class; the end-user/system-tag sentence belongs to the caller-authorization rule, not to the reserved-key-namespace rule.

=== Cause 3 of 3: CreateChannel makes the ChimeBearer a channel moderator even when ModeratorArns names the moderators ===
Failing check: chime-sdk-messaging.create-channel-moderator-arns-listed-as-moderators

AWS: recorded behavior only — the model binds CreateChannel's ModeratorArns (ChannelModeratorArns, @length 1..10) and MemberArns alongside the required ChimeBearer header, and ListChannelModerators returns ChannelModerators/NextToken; the model does not state who is seeded. The recording shows that the users named in ModeratorArns are EXACTLY the channel's moderators: a CreateChannel with ModeratorArns=[keeper, warden] and MemberArns=[plain], made by a creator named in neither list, yields a ListChannelModerators (paged with MaxResults=1 to the end) of exactly {keeper, warden}; each of keeper and warden sees the channel in ListChannelsModeratedByAppInstanceUser; the member-only user is not a moderator; and the creator, holding no moderator record, is refused ListChannelModerators with HTTP 403, error code `ForbiddenException`, message `You do not have sufficient access to perform this action.` (fixed text, no interpolation).

Emulator: ListChannelModerators names 3 users — keeper, warden and the creator — because CreateChannel unconditionally writes a ChannelModeratorRecord for input.chime_bearer in addition to every ModeratorArns entry. The creator therefore also passes every `moderates(..)` gate in the crate instead of being refused.

Why: the moderator set is an authorization surface. A caller that is not named in ModeratorArns silently gains moderator rights over the channel it created — it can read the moderator listing, moderate, ban, update and delete the channel — where AWS refuses it 403. Applications that mirror the moderator roster, or that rely on CreateChannel to hand moderation to a named set of operators only, see an extra privileged principal that does not exist on AWS; a count or a set comparison of the roster also diverges.

Fix: CreateChannel's handler and the channel-creation state write — the seeding of the participant sets. The bearer must not be written into the moderator set when the create names ModeratorArns; the moderator set the create mints is the ModeratorArns entries. (This is distinct from the already-open 20261219T153716Z-chime-sdk-messaging-createchannel-validation--r3.md, which is about the bearer bypassing the participant-REGISTRATION gate — that issue concerns whether an unregistered bearer may be written at all, not that a registered bearer is written as a moderator when ModeratorArns is supplied; neither issue closes the other.)

## Evidence
Cause 1 — five paginated listings, same shape. Expected (recorded AWS), e.g. for ListChannelBans:
  code `ValidationException`, message `Pagination token exception in operation 'ListChannelBans': filter parameters changed in the request` (HTTP 400)
Actual (emulator):
  ('BadRequestException', 'NextToken does not resume this view: it was issued for a different ban view')
The other four, expected vs actual:
  ListChannels: ('ValidationException', "Pagination token exception in operation 'ListChannels': filter parameters changed in the request") vs ('BadRequestException', 'NextToken does not resume this view: it was issued for a different channel view')
  ListSubChannels: ('ValidationException', "Pagination token exception in operation 'ListSubChannels': filter parameters changed in the request") vs ('BadRequestException', 'NextToken does not resume this view: it was issued for a different sub-channel view')
  SearchChannels: ('ValidationException', "Pagination token exception in operation 'SearchChannels': filter parameters changed in the request") vs ('BadRequestException', 'NextToken does not resume this view: it was issued for a different channel view')
  ListChannelMembershipsForAppInstanceUser: ('ValidationException', "Pagination token exception in operation 'ListChannelMembershipsForAppInstanceUser': filter parameters changed in the request") vs ('BadRequestException', 'NextToken does not resume this view: it was issued for a different membership view')
In every one of the five, the surrounding assertions pass: the first single-entry page carries a non-empty NextToken, the token still resumes its own view to completion with NextToken absent on the last page, and the other view's contents are unchanged after the refusal. Only the (code, message) pair diverges.

Cause 2 — TagResource on a channel with Tags=[{Key: 'aws:reserved', Value: ...}, {Key: 'colour', Value: ...}]:
  Expected: ('BadRequestException', 'Tag keys cannot contain system tags starting with aws:')
  Actual:   ('BadRequestException', 'Caller is an end user and not allowed to mutate system tags')
The follow-on assertions pass: no tag from the refused request is applied, and the same request with key 'awsx:reserved' is accepted and listed, so only the refusal's message text diverges.

Cause 3 — CreateChannel(Mode=RESTRICTED, Privacy=PRIVATE, ChimeBearer=creator, ModeratorArns=[keeper, warden], MemberArns=[plain]) then ListChannelModerators paged with MaxResults=1:
  Expected: the moderator set is exactly {keeper, warden}
  Actual:   AssertionError: "ListChannelModerators named 3 users; expected only the two named in ModeratorArns, and creator listed=True, member-only user listed=False"
The creator — named in neither MemberArns nor ModeratorArns — holds a moderator record, so it is also not refused the 403 ForbiddenException / 'You do not have sufficient access to perform this action.' that AWS gives it for ListChannelModerators. No moderator was listed twice and the member-only user is correctly not a moderator, so the single divergence is the extra bearer-seeded moderator record.

## Steps to Reproduce
Cause 1 (shown for ListChannelBans; the other four are the same pattern over their own view parameter):
1. Create an AppInstance and app-instance users via chime-sdk-identity; create two channels, 'east' and 'west', with the same bearer as owner.
2. Place two bans in 'east' and at least one in 'west' (CreateChannelBan).
3. GET /channels/{east}/bans?max-results=1 with x-amz-chime-bearer: owner — observe one entry and a non-empty NextToken.
4. GET /channels/{west}/bans?max-results=1&next-token=<that token> with the same bearer.
   Expected: HTTP 400, code ValidationException, message "Pagination token exception in operation 'ListChannelBans': filter parameters changed in the request".
   Actual: HTTP 400, code BadRequestException, message "NextToken does not resume this view: it was issued for a different ban view".
   Variants: ListChannels — token from AppInstance 'north' (Privacy=PUBLIC) presented with AppInstanceArn of 'south'; ListSubChannels — token from elastic channel 'left' presented for channel 'right'; SearchChannels — token from a MEMBERS=[willow] search presented with Fields MEMBERS=[aspen]; ListChannelMembershipsForAppInstanceUser — token issued for user 'maple' presented by user 'cedar' for its own list.
5. Re-present the token to its own view and confirm it resumes correctly (it does in both AWS and the emulator).

Cause 2:
1. Create an AppInstance, a user and a channel (Tags=[{Key:'sim2real',Value:...}]).
2. POST /tags?operation=tag-resource with {"ResourceARN":"<channel ARN>","Tags":[{"Key":"aws:reserved","Value":"one"},{"Key":"colour","Value":"teal"}]}.
   Expected: HTTP 400, BadRequestException, "Tag keys cannot contain system tags starting with aws:".
   Actual: HTTP 400, BadRequestException, "Caller is an end user and not allowed to mutate system tags".
3. ListTagsForResource — confirm neither tag was applied (holds in both).
4. Repeat step 2 with key "awsx:reserved" — accepted in both.

Cause 3:
1. Create an AppInstance and four app-instance users: creator, keeper, warden, plain.
2. POST /channels with x-amz-chime-bearer: creator and body {"AppInstanceArn":"<ai>","Name":"c1","Mode":"RESTRICTED","Privacy":"PRIVATE","ClientRequestToken":"tok-1","ModeratorArns":["<keeper>","<warden>"],"MemberArns":["<plain>"]}.
3. GET /channels/{ChannelArn}/moderators?max-results=1 as keeper, following NextToken to the end.
   Expected: exactly two moderators, keeper and warden.
   Actual: three — keeper, warden and creator.
4. GET /channels/{ChannelArn}/moderators as creator.
   Expected: HTTP 403, ForbiddenException, "You do not have sufficient access to perform this action."
   Actual: served, because the create wrote creator a moderator record.
