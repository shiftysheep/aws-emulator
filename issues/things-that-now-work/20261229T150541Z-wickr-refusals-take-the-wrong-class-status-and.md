Issue-Source: trace-sweep-divergence
Issue-Trace: wickr-delete-bot-unknown-and-created-ids
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wickr-delete-bot-unknown-and-created-ids wickr-new-network-user-and-integration-reads wickr-list-users-name-filter-validation wickr-network-name-twenty-character-bound wickr-network-tag-untag-round-trip wickr-security-group-rename-and-member-listing
Issue-Shape-Id: com.amazonaws.wickr#WickrAdminApi
Issue-Key: wickr|DeleteBot|4xx->4xx|$.message
Issue-Key: wickr|DeleteBot|4xx->4xx|status
Issue-Key: wickr|GetUser|4xx->4xx|$.message
Issue-Key: wickr|GetUser|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: wickr|ListUsers|4xx->2xx|$.reasons
Issue-Key: wickr|ListUsers|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: wickr|ListUsers|4xx->2xx|status
Issue-Key: wickr|CreateNetwork|2xx->4xx|$.message
Issue-Key: wickr|CreateNetwork|2xx->4xx|$.networkId
Issue-Key: wickr|CreateNetwork|2xx->4xx|$.networkName
Issue-Key: wickr|CreateNetwork|2xx->4xx|status
Issue-Key: wickr|ListTagsForResource|4xx->4xx|$.message
Issue-Key: wickr|ListTagsForResource|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: wickr|GetSecurityGroup|4xx->4xx|$
Issue-Key: wickr|GetSecurityGroup|4xx->4xx|$headers.content-type
Issue-Finder-Service: com.amazonaws.wickr#WickrAdminApi
Issue-Trace-Services: com.amazonaws.wickr#WickrAdminApi
Issue-Commit: 18be1bd45226ffc1234c0651c33b2683fba1ab31

# wickr refusals take the wrong class, status and message across five operations

> _Note: this issue was identified against the code base at commit `18be1bd45226ffc1234c0651c33b2683fba1ab31`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteBot

## Description
Six net-new root causes in the Wickr Admin API emulator, all from this wire corpus replay, all in how a request is REFUSED (or wrongly refused). They are independent and each must be closed on its own. Related but NOT covering any of them: the open issue 20261226T111146Z-wickr-getnetwork-refuses-an-unplaceable-networkid-in-the-authentication (GetNetwork 401-vs-403) and the open behavioral issue 20261229T135829Z-wickr-network-settings-and-security-group-projections-diverge (whose Cause 4 is a NON-NUMERIC DeleteBot botId refused as BadRequestError 400 'Invalid botId' — a different input class from Cause 1 here, which is an id that is simply not a bot of the network).

Cause 1 of 6: DeleteBot refuses an unknown botId at the generic constraint boundary (HTTP 400, aggregate message) instead of resolving it and answering the not-found class.
AWS: Smithy binds DeleteBot$botId as an @httpLabel BotId (@length 1..10, @pattern ^[0-9]+$) and models ResourceNotFoundError @httpError(404) for "a network, user, bot, security group, or other resource that doesn't exist or has been deleted". Recorded behavior: DELETE /networks/{networkId}/bots/{botId} for an id that names no bot of the network is answered 404 with the fixed sentence 'Bot not found' — entirely fixed text, naming neither the submitted botId nor the networkId — i.e. the service resolves the id against the network's bots rather than turning it down at the modeled shape boundary.
Emulator: the step answered HTTP 400 with message '1 validation error detected: botId' — the generic boundary constraint aggregator, whose message is a count plus the member name. Besides the wrong class, that response is self-inconsistent with the model: ValidationError is declared @httpError(422), not 400.
Why: a client branching on the error class treats a missing bot as a malformed request — delete-if-exists and idempotent teardown loops that swallow ResourceNotFoundError instead surface a hard 400, and the body carries a reasons/aggregate payload where callers read the single 'Bot not found' message.
Fix: DeleteBot's handler and the boundary check in front of it — the botId must reach the handler and be resolved against the network's bots, which already holds the right sentence (crate::state::BOT_GONE_MESSAGE = "Bot not found") and must answer ResourceNotFoundError 404 with it.
Traces: wickr-delete-bot-unknown-and-created-ids#task#4 (DeleteBot, expected 404 'Bot not found', got 400 '1 validation error detected: botId').

Cause 2 of 6: GetUser refuses an unacceptable userId with the generic constraint aggregator instead of the service's own refusal.
AWS: Smithy binds GetUser$userId as an @httpLabel UserId (@length 1..10, @pattern ^[0-9]+$) and models BadRequestError @httpError(400) for a request whose "parameters do not meet the API requirements, such as invalid field values". Recorded behavior: the refusal is HTTP 400 with message 'Invalid userId' — fixed text that names the member only and never echoes the submitted id.
Emulator: the same call answered HTTP 400 with message '2 validation errors detected: userId, userId' and x-amzn-errortype 'ValidationError' (the aggregator reporting the length and pattern constraints separately), where the recorded error type has a different shape and the message is the single sentence above.
Why: the message is part of the contract for this error class; a client that displays or matches on it gets an internal constraint tally instead, and a client branching on the error type takes the ValidationError arm (field-level reasons) rather than the bad-request arm.
Fix: GetUser's userId validation and refusal — the handler must own the refusal of an unacceptable userId and answer 400 with 'Invalid userId' instead of letting the generic label-constraint path answer. This is the same structural defect as Cause 1 and as Cause 4 of the open behavioral issue named above (handler-owned refusals vs the generic constraint boundary), but on a different operation and member, so it must be closed here too.
Traces: wickr-new-network-user-and-integration-reads#task#9 (GetUser, 400 message 'Invalid userId' vs '2 validation errors detected: userId, userId').

Cause 3 of 6: ListUsers does not validate its firstName/lastName filters at all — it answers 200 where AWS answers 422 with a field reason.
AWS: Smithy models ListUsers$firstName and $lastName as @httpQuery SensitiveString filters and declares ValidationError @httpError(422) with reasons: ErrorDetailList, each ErrorDetail carrying {field: "the name of the field that contains an error", reason: "a detailed description of the error"}. Recorded behavior: a name filter that is not a valid name is refused 422, with x-amzn-errortype set and a single reasons entry whose field is the WIRE form of the member ('last_name', snake_case, not the modeled 'lastName') and whose reason is the fixed sentence '<memberName> is not a valid name' with the member named in camelCase ('lastName is not a valid name'); only the member name varies between firstName and lastName.
Emulator: both steps answered HTTP 200 with a normal user listing — no reasons list and no x-amzn-errortype header — so the filter value is accepted and silently used.
Why: a client that submits an unusable filter gets a plausible-looking (and in general wrong/empty) result set instead of the refusal AWS returns, so bad input is never surfaced and search UIs silently display the wrong page.
Fix: ListUsers' input validation — apply the same name rule the network/user name members already use to the firstName and lastName query filters, and refuse with ValidationError 422 carrying one ErrorDetail (field = the member's wire name, reason = '<member> is not a valid name').
Traces: wickr-list-users-name-filter-validation#task#5 and #task#6 (2 affected steps; expected 422 with reasons [{field: 'last_name', reason: 'lastName is not a valid name'}], got 200).

Cause 4 of 6: CreateNetwork refuses a network name containing a period, which AWS accepts.
AWS: Smithy models CreateNetwork$networkName as a required GenericString whose @pattern ^[\S\s]*$ matches anything, so the model expresses no character rule; the member documentation states only the length window ("Must be between 1 and 20 characters"). Recorded behavior: a 20-character name that contains a '.' (a name of letters, digits, spaces and a period) is CREATED — HTTP 201 with networkId, the networkName echoed back, and the fixed message 'Network created successfully' — so the service's name rule admits punctuation such as '.'.
Emulator: the create was refused 422 with no body members at all where the recording carries networkId/networkName/message. crate::state::network_name_is_valid (services/service-com-amazonaws-wickr-wickradminapi/src/state.rs) accepts only `c.is_alphanumeric()` plus NETWORK_NAME_EXTRA_CHARS = [' ', '-', '_'], so every name carrying a '.' is turned down as NETWORK_NAME_INVALID_REASON. (The 1..=20 length window itself is inclusive and is NOT the defect: the 20-character bound passes.)
Why: a client cannot create a network whose name contains ordinary punctuation — the most common real naming convention — and every later step of such a setup collapses; the refusal is also unactionable because the reason sentence does not say which character was rejected.
Fix: the network-name rule in crate::state::network_name_is_valid / NETWORK_NAME_EXTRA_CHARS — widen the accepted character set so punctuation the recording shows accepted (at minimum '.') creates a network, leaving the length window and the leading/trailing-space rule as they are.
Traces: wickr-network-name-twenty-character-bound#task#1 (CreateNetwork, expected 201 + networkId/networkName/'Network created successfully', got 422).

Cause 5 of 6: a tag read for an ARN naming no network answers the network-specific sentence instead of the resource-not-found sentence, and the error type does not match.
AWS: Smithy models ListTagsForResource$arn as an @httpLabel NetworkResourceArn and declares ResourceNotFoundError @httpError(404) whose message "identifies which resource was not found". Recorded behavior: a tag read whose ARN resolves to no network of the account is refused 404 with the fixed sentence 'Resource was not found' — the resource-oriented wording of the /tags/{arn} surface, carrying no part of the submitted ARN — and with an x-amzn-errortype whose value differs in shape from the one the emulator sends.
Emulator: the step answered 404 with message 'Network not found' (crate::state::NETWORK_GONE_MESSAGE, selected by network_not_found() in services/service-com-amazonaws-wickr-wickradminapi/src/ops/list_tags_for_resource.rs) and x-amzn-errortype 'ResourceNotFoundError', which the replay reports as a shape mismatch against the recorded header.
Why: the message is a requirement of the error class; a client matching the documented 'Resource was not found' text, or an SDK mapping the error type header to a modeled shape, does not recognize the emulator's refusal for this surface.
Fix: the refusal wording for the tag surface — list_tags_for_resource.rs network_not_found() must state the resource sentence 'Resource was not found' (a constant of its own rather than NETWORK_GONE_MESSAGE, which stays correct for the /networks/{networkId} reads), and the error type header must carry the recorded shape.
Traces: wickr-network-tag-untag-round-trip#task#9 (ListTagsForResource, 404 message 'Resource was not found' vs 'Network not found'; errortype shape mismatch).

Cause 6 of 6: the security-group read refusal is serialized as a JSON error document where AWS answers the sentence as a plain body.
AWS: recorded behavior only (the model states no body form for it): a GetSecurityGroup the service will not resolve is answered 401 whose ENTIRE body is the bare sentence 'invalid security group request' — a string, not an object — with content-type 'text/html; charset=utf-8'. The sentence is wholly fixed text: it names neither the groupId nor the networkId.
Emulator: the status and the sentence are right, but the body is the JSON object {"message": "invalid security group request"} with content-type 'application/json; charset=utf-8' (the modeled UnauthorizedError serialization, using crate::state::SECURITY_GROUP_READ_REFUSED_MESSAGE).
Why: a client reading this refusal as AWS serves it parses the body as text; given a JSON document it either fails to parse or reports the whole envelope as the message, and content-type sniffing in SDK middleware routes the response down the wrong decoder.
Fix: the serialization of GetSecurityGroup's read refusal — this one refusal must be written as a text/html body carrying the sentence alone instead of being routed through the JSON error serializer.
Traces: wickr-security-group-rename-and-member-listing#task#6 (GetSecurityGroup 401, expected body 'invalid security group request' as text/html, got a JSON object).

## Evidence
All evidence is from the simparity-wire-aws-v1 replay of this checkout (125 steps, 81 passed, 42 mismatched, 11 divergence clusters — all wickr, none carrying stub_path or owned_by).

Cause 1 — wickr-delete-bot-unknown-and-created-ids#task#4, DeleteBot, verdict mismatch, divergence_key service=wickr|DeleteBot|status=404->400|keys=$.message,status:
  Expected: HTTP 404, $.message == 'Bot not found'.
  Actual:   HTTP 400, $.message == '1 validation error detected: botId'.

Cause 2 — wickr-new-network-user-and-integration-reads#task#9, GetUser, divergence_key service=wickr|GetUser|status=400->400|keys=$.message,$headers.x-amzn-errortype:
  Expected: HTTP 400, $.message == 'Invalid userId', x-amzn-errortype of the recorded shape.
  Actual:   HTTP 400, $.message == '2 validation errors detected: userId, userId', x-amzn-errortype 'ValidationError' (shape mismatch).

Cause 3 — wickr-list-users-name-filter-validation#task#5 (+ #task#6), ListUsers, divergence_key service=wickr|ListUsers|status=422->200|keys=$.reasons,$headers.x-amzn-errortype,status:
  Expected: HTTP 422, $.reasons == [{'field': 'last_name', 'reason': 'lastName is not a valid name'}], x-amzn-errortype present.
  Actual:   HTTP 200, no $.reasons, no x-amzn-errortype.

Cause 4 — wickr-network-name-twenty-character-bound#task#1, CreateNetwork, divergence_key service=wickr|CreateNetwork|status=201->422|keys=$.message,$.networkId,$.networkName,status:
  Expected: HTTP 201 with $.networkId (shaped), $.networkName echoing the submitted 20-character name containing a period, $.message == 'Network created successfully'.
  Actual:   HTTP 422, none of those members present. (The name shown in the recording is this run's value; the requirement is that a name of letters/digits/spaces and a period within the 1..20 window is created.)
  Source: services/service-com-amazonaws-wickr-wickradminapi/src/state.rs, network_name_is_valid (lines ~137-147) and NETWORK_NAME_EXTRA_CHARS (line ~61); refusal raised at src/ops/create_network.rs lines 199-207.

Cause 5 — wickr-network-tag-untag-round-trip#task#9, ListTagsForResource, divergence_key service=wickr|ListTagsForResource|status=404->404|keys=$.message,$headers.x-amzn-errortype:
  Expected: HTTP 404, $.message == 'Resource was not found'.
  Actual:   HTTP 404, $.message == 'Network not found', x-amzn-errortype 'ResourceNotFoundError' (shape mismatch).
  Source: src/ops/list_tags_for_resource.rs lines 186-195 (network_not_found -> crate::state::NETWORK_GONE_MESSAGE, state.rs line ~278).

Cause 6 — wickr-security-group-rename-and-member-listing#task#6, GetSecurityGroup, divergence_key service=wickr|GetSecurityGroup|status=401->401|keys=$,$headers.content-type:
  Expected: body == 'invalid security group request' (a bare string), content-type 'text/html; charset=utf-8'.
  Actual:   body == {'message': 'invalid security group request'}, content-type 'application/json; charset=utf-8' (type_mismatch on $).
  Source: crate::state::SECURITY_GROUP_READ_REFUSED_MESSAGE (state.rs line ~293) serialized through the modeled JSON error channel.

## Steps to Reproduce
Boot the emulator from this checkout and replay the simparity-wire-aws-v1 corpus (replay_wire_corpus); each cause is reproducible on its own as follows, against the Wickr Admin API endpoint.

Cause 1: replay fixture wickr-delete-bot-unknown-and-created-ids to step task#4 — CreateNetwork, then DELETE /networks/{networkId}/bots/{botId} with an id that names no bot of that network. Emulator: 400 '1 validation error detected: botId'. AWS: 404 'Bot not found'.
Cause 2: replay wickr-new-network-user-and-integration-reads to task#9 — GET /networks/{networkId}/users/{userId} with a userId the service will not accept. Emulator: 400 '2 validation errors detected: userId, userId'. AWS: 400 'Invalid userId'.
Cause 3: replay wickr-list-users-name-filter-validation to task#5/task#6 — GET /networks/{networkId}/users?lastName=<a value that is not a valid name>. Emulator: 200 with a listing. AWS: 422 with reasons [{field:'last_name', reason:'lastName is not a valid name'}].
Cause 4: POST /networks with accessLevel=STANDARD and networkName a 20-character name containing a '.' (e.g. letters, a space, a period and digits). Emulator: 422 ValidationError on networkName. AWS: 201 with networkId, the name echoed and message 'Network created successfully'. (Fixture wickr-network-name-twenty-character-bound, step task#1.)
Cause 5: replay wickr-network-tag-untag-round-trip to task#9 — GET /tags/{arn} for a well-formed network ARN that resolves to no network of the account. Emulator: 404 'Network not found'. AWS: 404 'Resource was not found'.
Cause 6: replay wickr-security-group-rename-and-member-listing to task#6 — GET /networks/{networkId}/security-groups/{groupId} for a read the service refuses. Emulator: 401 application/json {'message': 'invalid security group request'}. AWS: 401 text/html with the bare sentence as the whole body.
